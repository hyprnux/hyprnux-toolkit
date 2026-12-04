use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

use libwayshot::reexport::WlOutput;
use libwayshot::region::{EmbeddedRegion, LogicalRegion, Position, Region, Size};
use libwayshot::{WayshotConnection, WayshotFrame};
use wayland_client::protocol::wl_shm::Format;

/// Captured screen region data — RGBA pixels ready for GPU upload.
pub(crate) struct ScreenCapture {
    pub pixels: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Capture a region of the screen via wlr-screencopy.
/// Coordinates are in logical (compositor) pixels.
/// Returns pixel data converted to RGBA for the iced GPU texture format.
pub(crate) fn capture_region(x: i32, y: i32, width: i32, height: i32) -> Option<ScreenCapture> {
    let wayshot = WayshotConnection::new().ok()?;
    let outputs = wayshot.get_all_outputs();

    let viewport = LogicalRegion {
        inner: Region {
            position: Position { x, y },
            size: Size {
                width: width as u32,
                height: height as u32,
            },
        },
    };

    // Find the output that contains the requested region
    for output_info in outputs {
        let relative_to = LogicalRegion::from(output_info);
        let region = match EmbeddedRegion::new(viewport, relative_to) {
            Some(r) => r,
            None => continue,
        };

        let output: &WlOutput = &output_info.wl_output;
        // The compositor maps the buffer at the size of the frame it
        // announces (stride × height), never at a size computed here: a
        // smaller memfd makes its mmap fail and kills the connection with a
        // `wl_shm_pool` protocol error. libwayshot's ext-image-copy path
        // ignores the region and returns the whole output, so ask
        // for the frame first and size the memfd to its largest format;
        // captures are rare (on a move), the extra round trip is cheap.
        let (state, _, probe) = wayshot
            .capture_output_frame_get_state(output, 0, Some(region))
            .ok()?;
        // libwayshot never destroys the frame it hands back: without this,
        // every capture would leave one more frame alive in the compositor
        // until the connection closes.
        match probe {
            WayshotFrame::WlrScreenshot(frame) => frame.destroy(),
            WayshotFrame::ExtImageCopy(frame) => frame.destroy(),
        }
        let buf_size = state.formats.iter().map(|f| f.byte_size()).max()? as usize;
        let fd = create_memfd(buf_size)?;

        let (format, _guard) = wayshot
            .capture_output_frame_shm_fd(output, 0, &fd, Some(region))
            .ok()?;
        // The frame rendered is announced again by this second round trip:
        // one larger than the memfd would fault (SIGBUS) on read, a stride
        // shorter than a row would panic the pixel loop. Either way: no
        // capture, never a crash.
        if !frame_fits(
            format.byte_size(),
            format.stride,
            format.size.width,
            buf_size,
        ) {
            return None;
        }
        let [r, g, b] = rgb_offsets(format.format)?;
        let stride = format.stride as usize;
        let raw = read_memfd(&fd, format.byte_size() as usize)?;

        let crop = crop_in_frame(
            (format.size.width, format.size.height),
            (
                output_info.physical_size.width,
                output_info.physical_size.height,
            ),
            output_info.logical_region.inner.size.width,
            region.inner,
        );

        // Reorder to RGBA [R,G,B,A], row by row (rows are `stride` apart)
        let mut pixels = Vec::with_capacity((crop.width * crop.height * 4) as usize);
        for row in crop.y..crop.y + crop.height {
            let row_start = row as usize * stride;
            for col in crop.x..crop.x + crop.width {
                let px = row_start + col as usize * 4;
                pixels.push(raw[px + r]);
                pixels.push(raw[px + g]);
                pixels.push(raw[px + b]);
                pixels.push(0xFF); // opaque
            }
        }

        return Some(ScreenCapture {
            pixels,
            width: crop.width,
            height: crop.height,
        });
    }

    None
}

/// Where red, green and blue sit in a 4-byte pixel of `format` (wl_shm
/// formats name the channels from the high byte of a little-endian word):
/// `Xrgb8888`/`Argb8888` are stored B,G,R,X, `Xbgr8888`/`Abgr8888` R,G,B,X.
/// Any other format (10-bit, 3-byte) is refused rather than read wrong.
fn rgb_offsets(format: Format) -> Option<[usize; 3]> {
    match format {
        Format::Xrgb8888 | Format::Argb8888 => Some([2, 1, 0]),
        Format::Xbgr8888 | Format::Abgr8888 => Some([0, 1, 2]),
        _ => None,
    }
}

/// Whether a rendered frame of `byte_size` bytes and `stride`-byte rows of
/// `width` 4-byte pixels can be read from a `buf_size`-byte memfd.
fn frame_fits(byte_size: u64, stride: u32, width: u32, buf_size: usize) -> bool {
    byte_size <= buf_size as u64 && u64::from(stride) >= u64::from(width) * 4
}

/// A rectangle in a captured frame's own pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FrameRect {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

/// Where the requested `region` (logical, relative to its output) lies in a
/// `frame` the compositor returned. A frame the size of the whole output
/// (`physical`) means the region was ignored: cut it out, at the output's
/// physical/logical scale, clamped to the frame. Any other frame is
/// already the region.
fn crop_in_frame(
    frame: (u32, u32),
    physical: (u32, u32),
    logical_width: u32,
    region: Region,
) -> FrameRect {
    let whole = FrameRect {
        x: 0,
        y: 0,
        width: frame.0,
        height: frame.1,
    };
    if frame != physical {
        return whole;
    }
    let scale = f64::from(physical.0) / f64::from(logical_width.max(1));
    let to_px = |v: f64| (v * scale).round().max(0.0) as u32;
    let x = to_px(f64::from(region.position.x)).min(frame.0);
    let y = to_px(f64::from(region.position.y)).min(frame.1);
    FrameRect {
        x,
        y,
        width: to_px(f64::from(region.size.width)).min(frame.0 - x),
        height: to_px(f64::from(region.size.height)).min(frame.1 - y),
    }
}

fn create_memfd(size: usize) -> Option<OwnedFd> {
    let name = std::ffi::CString::new("hyprnux-screencopy").ok()?;
    let raw_fd = unsafe { libc::memfd_create(name.as_ptr(), libc::MFD_CLOEXEC) };
    if raw_fd < 0 {
        return None;
    }
    let fd = unsafe { OwnedFd::from_raw_fd(raw_fd) };
    if unsafe { libc::ftruncate(fd.as_raw_fd(), size as libc::off_t) } < 0 {
        return None;
    }
    Some(fd)
}

fn read_memfd(fd: &OwnedFd, size: usize) -> Option<Vec<u8>> {
    let ptr = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            size,
            libc::PROT_READ,
            libc::MAP_SHARED,
            fd.as_raw_fd(),
            0,
        )
    };
    if ptr == libc::MAP_FAILED {
        return None;
    }
    let mut pixels = vec![0u8; size];
    unsafe { std::ptr::copy_nonoverlapping(ptr as *const u8, pixels.as_mut_ptr(), size) };
    unsafe { libc::munmap(ptr, size) };
    Some(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn region(x: i32, y: i32, width: u32, height: u32) -> Region {
        Region {
            position: Position { x, y },
            size: Size { width, height },
        }
    }

    #[test]
    fn only_known_8_bit_channel_orders_are_read() {
        assert_eq!(rgb_offsets(Format::Xrgb8888), Some([2, 1, 0]));
        assert_eq!(rgb_offsets(Format::Argb8888), Some([2, 1, 0]));
        assert_eq!(rgb_offsets(Format::Xbgr8888), Some([0, 1, 2]));
        assert_eq!(rgb_offsets(Format::Xbgr2101010), None);
        assert_eq!(rgb_offsets(Format::Bgr888), None);
    }

    #[test]
    fn a_frame_that_does_not_fit_the_memfd_is_refused() {
        assert!(frame_fits(7680 * 1200, 7680, 1920, 7680 * 1200));
        // Larger than the memfd sized from the first answer: SIGBUS on read.
        assert!(!frame_fits(7680 * 1201, 7680, 1920, 7680 * 1200));
        // A row shorter than its pixels: the loop would index past it.
        assert!(!frame_fits(7000 * 1200, 7000, 1920, 7680 * 1200));
    }

    #[test]
    fn a_whole_output_frame_is_cropped_to_the_region() {
        // Scale 1: the region as is.
        assert_eq!(
            crop_in_frame((1920, 1200), (1920, 1200), 1920, region(328, 616, 200, 64)),
            FrameRect {
                x: 328,
                y: 616,
                width: 200,
                height: 64
            }
        );
        // Scale 1.6 (3840 physical over 2400 logical).
        assert_eq!(
            crop_in_frame((3840, 2400), (3840, 2400), 2400, region(100, 50, 200, 64)),
            FrameRect {
                x: 160,
                y: 80,
                width: 320,
                height: 102
            }
        );
    }

    #[test]
    fn a_region_past_the_edge_is_clamped() {
        assert_eq!(
            crop_in_frame(
                (1920, 1200),
                (1920, 1200),
                1920,
                region(1800, 1150, 200, 64)
            ),
            FrameRect {
                x: 1800,
                y: 1150,
                width: 120,
                height: 50
            }
        );
    }

    #[test]
    fn a_frame_that_is_already_the_region_is_kept_whole() {
        assert_eq!(
            crop_in_frame((320, 102), (3840, 2400), 2400, region(100, 50, 200, 64)),
            FrameRect {
                x: 0,
                y: 0,
                width: 320,
                height: 102
            }
        );
    }
}
