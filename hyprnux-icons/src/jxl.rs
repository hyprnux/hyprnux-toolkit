//! JPEG XL icons (the `jxl` feature): AppStream's cached icons, which Arch
//! ships as `.jxl` only. A [`JxlIcon`] is a file its caller opened, read
//! and checked itself (the theme lookup never makes one); it is drawn by
//! [`crate::render_bounded`] like any icon, so the decoder only ever runs
//! on its worker, with its stack and its time budget.
//!
//! **Bounds.** `jxl-oxide` with no thread pool (`JxlThreadPool::none()`)
//! and an `AllocTracker` of [`MAX_DECODE_ALLOC`] for its pixel buffers.
//! The header is read first (`try_init`), before any frame: the image is
//! refused unless its width and height are the side its folder promises
//! (at most [`MAX_JXL_SIDE`]), it has no animation, no embedded ICC profile
//! (no colour management is built in) and no black channel. Then keyframe
//! 0 alone is rendered, to 8-bit RGBA, and scaled to the asked square.
//!
//! **Refusals.** `render_bounded` answers a refused icon with its reason
//! ([`Drawn::Refused`]) and one that was only too slow with
//! [`Drawn::Late`], so a caller that counts refusals, or that tries a slow
//! icon again, tells the two apart. A decoder panic is caught here and is
//! a [`JxlRefusal::Decode`]: the worker ends normally.

use std::fmt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

use jxl_oxide::{AllocTracker, InitializeResult, JxlImage, JxlThreadPool};

use crate::{Drawn, MAX_DECODE_ALLOC};

/// The largest side a JPEG XL icon may have (AppStream's largest cached
/// folder is `128x128@2`).
pub const MAX_JXL_SIDE: u32 = 256;

/// A bare JPEG XL codestream starts with these bytes.
const CODESTREAM: [u8; 2] = [0xff, 0x0a];
/// A JPEG XL container starts with this box.
const CONTAINER: [u8; 12] = [
    0, 0, 0, 0x0c, b'J', b'X', b'L', b' ', 0x0d, 0x0a, 0x87, 0x0a,
];

/// Why a JPEG XL icon was not drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JxlRefusal {
    /// The header could not be read, or it is not a still image of the
    /// promised side without an ICC profile or a black channel.
    BadHeader,
    /// The header was fine and the image did not decode (or the decoder
    /// panicked).
    Decode,
}

/// A JPEG XL file's bytes and the side its folder promises.
#[derive(Clone, PartialEq, Eq)]
pub struct JxlIcon {
    bytes: Arc<[u8]>,
    side: u32,
}

impl JxlIcon {
    /// `bytes`, which must be `side` pixels a side; `None` unless they
    /// start with a JPEG XL signature (a bare codestream or a container).
    pub fn new(bytes: Arc<[u8]>, side: u32) -> Option<Self> {
        (bytes.starts_with(&CODESTREAM) || bytes.starts_with(&CONTAINER))
            .then_some(Self { bytes, side })
    }

    /// The file's bytes.
    pub fn bytes(&self) -> &Arc<[u8]> {
        &self.bytes
    }

    /// The side the image must have, in pixels.
    pub fn side(&self) -> u32 {
        self.side
    }
}

impl fmt::Debug for JxlIcon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "JxlIcon({} bytes, {} px)", self.bytes.len(), self.side)
    }
}

/// `icon` as a `size`×`size` bitmap, or why it was refused.
pub(crate) fn render(icon: &JxlIcon, size: u32) -> Drawn {
    render_with(icon, size, decode)
}

/// [`render`] with the decoding step given, so a test can make it panic.
fn render_with(
    icon: &JxlIcon,
    size: u32,
    decode: fn(&[u8], u32) -> Result<image::RgbaImage, JxlRefusal>,
) -> Drawn {
    let decoded = catch_unwind(AssertUnwindSafe(|| decode(&icon.bytes, icon.side)))
        .unwrap_or(Err(JxlRefusal::Decode));
    match decoded {
        Ok(image) => Drawn::Bitmap(crate::raster::square(&image, size)),
        Err(refusal) => Drawn::Refused(refusal),
    }
}

/// The image of `bytes`, `side` pixels a side, as 8-bit RGBA: see the
/// module doc.
fn decode(bytes: &[u8], side: u32) -> Result<image::RgbaImage, JxlRefusal> {
    use JxlRefusal::{BadHeader, Decode};
    if side == 0 || side > MAX_JXL_SIDE {
        return Err(BadHeader);
    }
    let mut uninit = JxlImage::builder()
        .pool(JxlThreadPool::none())
        .alloc_tracker(AllocTracker::with_limit(MAX_DECODE_ALLOC as usize))
        .build_uninit();
    uninit.feed_bytes(bytes).map_err(|_| BadHeader)?;
    let mut image = match uninit.try_init().map_err(|_| BadHeader)? {
        InitializeResult::Initialized(image) => image,
        InitializeResult::NeedMoreData(_) => return Err(BadHeader),
    };
    let metadata = &image.image_header().metadata;
    if image.width() != side
        || image.height() != side
        || metadata.animation.is_some()
        || metadata.colour_encoding.want_icc()
        || image.original_icc().is_some()
        || image.pixel_format().has_black()
    {
        return Err(BadHeader);
    }
    image.finalize().map_err(|_| Decode)?;
    if image.num_loaded_keyframes() == 0 {
        return Err(Decode);
    }
    let render = image.render_frame(0).map_err(|_| Decode)?;
    let mut stream = render.stream();
    if stream.width() != side || stream.height() != side {
        return Err(Decode);
    }
    let channels = stream.channels() as usize;
    let pixels = side as usize * side as usize;
    let mut samples = vec![0u8; pixels * channels];
    if stream.write_to_buffer(&mut samples) != samples.len() {
        return Err(Decode);
    }
    let rgba: Vec<u8> = match channels {
        1 => samples.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        2 => samples
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|&[g, a]| [g, g, g, a])
            .collect(),
        3 => samples
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect(),
        4 => samples,
        _ => return Err(Decode),
    };
    image::RgbaImage::from_raw(side, side, rgba).ok_or(Decode)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raster::Workers;
    use crate::testing::fixtures;
    use crate::{Bitmap, ResolvedIcon};
    use std::path::Path;
    use std::time::{Duration, Instant};

    /// The wait for something that must happen, on any machine.
    const GENEROUS: Duration = Duration::from_secs(60);

    fn fixture(name: &str) -> Arc<[u8]> {
        std::fs::read(fixtures().join("jxl").join(name))
            .unwrap()
            .into()
    }

    fn icon(name: &str, side: u32) -> JxlIcon {
        JxlIcon::new(fixture(name), side).expect("a JPEG XL signature")
    }

    fn workers() -> &'static Workers {
        Box::leak(Box::new(Workers::new(crate::MAX_ABANDONED)))
    }

    fn opaque_pixels(bitmap: &Bitmap) -> usize {
        bitmap.rgba.chunks(4).filter(|pixel| pixel[3] > 0).count()
    }

    /// A synthetic 64 px icon (lossless, with an alpha channel) at its side,
    /// drawn at a smaller and a larger square, through `render_bounded`
    /// itself.
    #[test]
    fn an_icon_at_its_side_is_drawn_at_the_asked_size() {
        for size in [40, 64, 128] {
            let icon64 = ResolvedIcon::Jxl(icon("synthetic-64.jxl", 64));
            let bitmap = crate::render_bounded(&icon64, size)
                .bitmap()
                .expect("drawn");
            assert_eq!((bitmap.width, bitmap.height), (size, size));
            assert_eq!(bitmap.rgba.len() as u32, size * size * 4);
            assert!(opaque_pixels(&bitmap) > 0);
        }
    }

    /// The side its folder promises is checked against the header, before
    /// any frame: a 64 px image in a 48 or a 128 folder is refused.
    #[test]
    fn an_image_of_another_side_than_its_folder_s_is_refused() {
        for side in [48, 63, 65, 128] {
            let icon64 = icon("synthetic-64.jxl", side);
            assert_eq!(
                render(&icon64, 40),
                Drawn::Refused(JxlRefusal::BadHeader),
                "{side}"
            );
        }
        for side in [0, MAX_JXL_SIDE + 1] {
            assert_eq!(
                decode(&fixture("synthetic-64.jxl"), side),
                Err(JxlRefusal::BadHeader)
            );
        }
    }

    /// Made with `cjxl -d 0`: two 64 px frames, and a 64 px image carrying
    /// Adobe RGB (1998) as its ICC profile. Both refused by their header.
    #[test]
    fn an_animation_or_an_icc_profile_is_refused() {
        for name in ["animated-64.jxl", "icc-64.jxl"] {
            let refused = icon(name, 64);
            assert_eq!(
                render(&refused, 40),
                Drawn::Refused(JxlRefusal::BadHeader),
                "{name}"
            );
        }
    }

    /// Cut inside the header, it never initializes; cut in the image data,
    /// it does not decode. Either way: refused, with a reason.
    #[test]
    fn a_truncated_file_is_refused() {
        let whole = fixture("synthetic-64.jxl");
        for (cut, expected) in [
            (4, JxlRefusal::BadHeader),
            (whole.len() / 2, JxlRefusal::Decode),
            (whole.len() - 1, JxlRefusal::Decode),
        ] {
            let truncated = JxlIcon::new(Arc::from(&whole[..cut]), 64).unwrap();
            assert_eq!(render(&truncated, 40), Drawn::Refused(expected), "{cut}");
        }
    }

    #[test]
    fn only_a_jpeg_xl_signature_makes_an_icon() {
        assert!(JxlIcon::new(Arc::from(&b"\x89PNG\r\n\x1a\n"[..]), 64).is_none());
        assert!(JxlIcon::new(Arc::from(&[0xff][..]), 64).is_none());
        assert!(JxlIcon::new(Arc::from(&[][..]), 64).is_none());
        // A container with nothing behind its signature: an icon, which
        // its header then refuses.
        let container = JxlIcon::new(Arc::from(&CONTAINER[..]), 64).unwrap();
        assert!(matches!(render(&container, 40), Drawn::Refused(_)));
    }

    /// A decoder that panics, on a real worker (its reduced stack): a
    /// `Decode` refusal, the worker ends normally (it is not left counted
    /// as a late one) and the next icon is drawn.
    #[test]
    fn a_decoder_panic_is_a_decode_refusal() {
        fn panics(_: &[u8], _: u32) -> Result<image::RgbaImage, JxlRefusal> {
            panic!("a decoder bug");
        }
        let workers = workers();
        let icon64 = icon("synthetic-64.jxl", 64);
        assert_eq!(
            workers.run(GENEROUS, move || render_with(&icon64, 40, panics)),
            Drawn::Refused(JxlRefusal::Decode)
        );
        assert_eq!(workers.abandoned(), 0);
        let next = icon("synthetic-64.jxl", 64);
        assert!(workers
            .run(GENEROUS, move || render(&next, 40))
            .bitmap()
            .is_some());
    }

    /// Security's check of the worker's stack: every cached icon of this
    /// machine decodes on a worker (4 MiB, `render_bounded`'s), since an
    /// overflow would end the process. Ignored: it reads the real
    /// `/usr/share/swcatalog/icons`. Run by hand, in debug and release:
    /// `cargo test --features jxl -- --ignored every_real_catalog_icon`.
    #[test]
    #[ignore = "reads the real /usr/share/swcatalog/icons; run by hand"]
    fn every_real_catalog_icon_decodes_on_the_worker_stack() {
        let root = Path::new("/usr/share/swcatalog/icons");
        let workers = workers();
        let mut drawn = 0;
        let mut slowest = Duration::ZERO;
        let mut failed = Vec::new();
        for origin in std::fs::read_dir(root).unwrap() {
            for folder in std::fs::read_dir(origin.unwrap().path()).unwrap() {
                let folder = folder.unwrap().path();
                let name = folder.file_name().unwrap().to_str().unwrap().to_string();
                let (size, scale) = name.split_once('@').unwrap_or((&name, "1"));
                let width: u32 = size.split_once('x').unwrap().0.parse().unwrap();
                let side = width * scale.parse::<u32>().unwrap();
                for file in std::fs::read_dir(&folder).unwrap() {
                    let path = file.unwrap().path();
                    let bytes: Arc<[u8]> = std::fs::read(&path).unwrap().into();
                    let icon = JxlIcon::new(bytes, side).expect("a JPEG XL signature");
                    let start = Instant::now();
                    let answer = workers.run(GENEROUS, move || render(&icon, 112));
                    slowest = slowest.max(start.elapsed());
                    match answer {
                        Drawn::Bitmap(_) => drawn += 1,
                        other => failed.push((path, other)),
                    }
                }
            }
        }
        eprintln!("{drawn} icons drawn, the slowest in {slowest:?}");
        assert!(failed.is_empty(), "{failed:?}");
        assert!(drawn > 0);
    }
}
