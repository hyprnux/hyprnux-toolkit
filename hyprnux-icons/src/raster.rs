//! Icons rasterized: a resolved PNG or SVG file
//! ([`crate::ResolvedIcon`]) to a small straight-alpha RGBA bitmap of
//! exactly the asked size, so a UI only ever gets pixels, never a file to
//! parse. Untrusted icons go through [`render_bounded`] only; [`render`]
//! has no time budget and is for known test fixtures (the crate doc).
//! Both answer a [`Drawn`]: the bitmap, or why there is none.
//!
//! **SVG.** Parsed here, never by a UI toolkit: an SVG handed to iced is
//! parsed on the UI thread with usvg's default options, whose `<image>`
//! resolver reads any absolute path it names (`/dev/zero` grows until the
//! process dies, a FIFO blocks forever). Here:
//! - gzip-compressed SVG (`.svgz` bytes) is refused (no bomb to inflate);
//! - the XML is parsed here, once, with no DTD (a `DOCTYPE` is refused:
//!   roxmltree would expand its entities into gigabytes before any other
//!   check) and a node cap ([`MAX_SVG_NODES`]); usvg gets that parsed
//!   document (`Tree::from_xmltree`), never the bytes, so it never parses
//!   with its own, DTD-allowing options;
//! - the first barrier: the elements may nest at most [`MAX_SVG_DEPTH`]
//!   deep, and the document's size once every reference is expanded
//!   (`href="#id"`, `url(#id)`: `<use>`, patterns, markers, gradients…)
//!   is at most [`MAX_SVG_WEIGHT`]; a reference cycle is refused;
//! - every `<image>` href is refused, a `data:` one as well as a path;
//! - no `<pattern>` (resvg sizes a pattern's tile from its size times the
//!   transform, unbounded), and every filter's region, as drawn, at most
//!   [`MAX_LAYER_SCALE`] times the output a side (resvg clamps group
//!   layers, masks and clip paths to 5× the canvas itself, but not a
//!   filter's region);
//! - no font is loaded (an empty font database: text simply doesn't
//!   render);
//! - the drawing is scaled to fit the square, whatever the viewBox.
//!
//! **PNG.** Decoded with [`image::Limits`] ([`MAX_PNG_SIDE`] per side,
//! [`MAX_DECODE_ALLOC`] in all), then scaled to fit the square.
//!
//! **JPEG XL** (the `jxl` feature): decoded in `jxl.rs`, then scaled the
//! same way.
//!
//! **Time.** The second barrier: [`render_bounded`] runs one icon in a
//! worker and waits at most [`RENDER_TIMEOUT`]; past it the icon is
//! dropped (logged once, [`Drawn::Late`]) and the worker's late result
//! discarded. At most [`MAX_ABANDONED`] such workers may still run: past
//! that, no icon is drawn (no new thread) until one ends. A drawing that
//! panics is [`Drawn::Failed`] and never counts as one of them.

use std::io::Cursor;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use resvg::{tiny_skia, usvg};

#[cfg(feature = "jxl")]
use crate::JxlRefusal;
use crate::ResolvedIcon;

/// The most pixels a PNG icon may have per side.
pub const MAX_PNG_SIDE: u32 = 1024;
/// The most memory one PNG decode may allocate.
pub const MAX_DECODE_ALLOC: u64 = 16 << 20;
/// The most XML nodes one SVG may hold.
pub const MAX_SVG_NODES: u32 = 20_000;
/// How deep one SVG's elements may nest.
pub const MAX_SVG_DEPTH: usize = 64;
/// How many elements one SVG may amount to once its references are
/// expanded (a real icon: a few hundred).
pub const MAX_SVG_WEIGHT: u64 = 50_000;
/// How long one icon may take to rasterize.
pub const RENDER_TIMEOUT: Duration = Duration::from_millis(250);
/// How many timed-out workers may still be running at once.
pub const MAX_ABANDONED: usize = 2;
/// A filter's region, as drawn, may be at most this many times the
/// output a side (resvg's own bound for group layers).
pub const MAX_LAYER_SCALE: f32 = 5.0;
/// The worker's stack: usvg and resvg recurse along the tree, whose
/// nesting is capped at [`MAX_SVG_DEPTH`]. An SVG at the caps needs
/// between 512 KiB and 1 MiB in a debug build (the depth test overflows
/// at 512 KiB); 4 MiB leaves room, short of the 8 MiB default. One worker
/// runs at a time (each is waited for), plus at most [`MAX_ABANDONED`],
/// and only for an icon the catalog hasn't drawn yet.
const WORKER_STACK: usize = 4 << 20;

/// A straight-alpha RGBA bitmap, `width * height * 4` bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct Bitmap {
    /// Pixels a row.
    pub width: u32,
    /// Rows.
    pub height: u32,
    /// The pixels, row by row, four bytes each (R, G, B, A, not
    /// premultiplied).
    pub rgba: Vec<u8>,
}

impl std::fmt::Debug for Bitmap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Bitmap({}x{})", self.width, self.height)
    }
}

/// What drawing an icon gave. Non-exhaustive: a variant exists only with
/// some features (`jxl`), so a match outside needs a catch-all arm.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Drawn {
    /// The icon, exactly `size`×`size`.
    Bitmap(Bitmap),
    /// Not drawn in time: past [`RENDER_TIMEOUT`], [`MAX_ABANDONED`] late
    /// workers still ran, or no worker thread could start. No verdict on
    /// the icon: another try may draw it.
    Late,
    /// No bitmap: a PNG or an SVG turned down (a bound, or not a valid
    /// image), a size out of range, or a drawing that panicked.
    Failed,
    /// A JPEG XL icon refused, and why.
    #[cfg(feature = "jxl")]
    Refused(JxlRefusal),
}

impl Drawn {
    /// The bitmap, if one was drawn.
    pub fn bitmap(self) -> Option<Bitmap> {
        match self {
            Self::Bitmap(bitmap) => Some(bitmap),
            _ => None,
        }
    }
}

/// `icon` as a `size`×`size` bitmap ([`render`]) in a worker, waited for
/// at most [`RENDER_TIMEOUT`], within the process's [`Workers`]:
/// [`Drawn::Late`] when it takes too long or [`MAX_ABANDONED`] late
/// workers still run, else what `render` gave. The only way to draw an
/// untrusted icon.
pub fn render_bounded(icon: &ResolvedIcon, size: u32) -> Drawn {
    static WORKERS: Workers = Workers::new(MAX_ABANDONED);
    let icon = icon.clone();
    WORKERS.run(RENDER_TIMEOUT, move || render(&icon, size))
}

/// The rasterizing workers: how many timed out and still run, and how
/// many may. `'static`: a worker outlives the wait for it.
pub(crate) struct Workers {
    abandoned: AtomicUsize,
    max: usize,
    logged_timeout: AtomicBool,
    logged_full: AtomicBool,
}

/// A job's state, shared with its worker.
const RUNNING: u8 = 0;
const DONE: u8 = 1;
const ABANDONED: u8 = 2;

impl Workers {
    pub(crate) const fn new(max: usize) -> Self {
        Self {
            abandoned: AtomicUsize::new(0),
            max,
            logged_timeout: AtomicBool::new(false),
            logged_full: AtomicBool::new(false),
        }
    }

    /// How many timed-out workers still run.
    pub(crate) fn abandoned(&self) -> usize {
        self.abandoned.load(Ordering::SeqCst)
    }

    /// Runs `work` on its own thread and waits at most `timeout` for it.
    /// Past it: [`Drawn::Late`], logged once; the thread may finish later,
    /// its result goes nowhere, and it counts as abandoned until it ends.
    /// A `work` that panics is [`Drawn::Failed`] and frees its place at
    /// once. With [`Self::max`] abandoned already: [`Drawn::Late`] at
    /// once, no thread.
    pub(crate) fn run(
        &'static self,
        timeout: Duration,
        work: impl FnOnce() -> Drawn + Send + 'static,
    ) -> Drawn {
        if self.abandoned() >= self.max {
            if !self.logged_full.swap(true, Ordering::Relaxed) {
                eprintln!(
                    "hyprnux-icons: {} app icons are still drawing past their time; \
                     the next ones are skipped until they end",
                    self.max
                );
            }
            return Drawn::Late;
        }
        let state = Arc::new(AtomicU8::new(RUNNING));
        let job = state.clone();
        let (send, receive) = mpsc::sync_channel(1);
        let spawned = std::thread::Builder::new()
            .name("icon-raster".into())
            .stack_size(WORKER_STACK)
            .spawn(move || {
                // A panic is no icon, answered like one: the reply is sent
                // and the count released, so it never counts as abandoned.
                let drawn = catch_unwind(AssertUnwindSafe(work)).unwrap_or(Drawn::Failed);
                let _ = send.send(drawn);
                // Timed out meanwhile: it no longer counts once it ends.
                if job
                    .compare_exchange(RUNNING, DONE, Ordering::SeqCst, Ordering::SeqCst)
                    .is_err()
                {
                    self.abandoned.fetch_sub(1, Ordering::SeqCst);
                }
            });
        if spawned.is_err() {
            return Drawn::Late;
        }
        match receive.recv_timeout(timeout) {
            Ok(drawn) => drawn,
            Err(_) => {
                // Counted before it is marked, so the worker's own
                // decrement can never come first.
                self.abandoned.fetch_add(1, Ordering::SeqCst);
                if state
                    .compare_exchange(RUNNING, ABANDONED, Ordering::SeqCst, Ordering::SeqCst)
                    .is_err()
                {
                    // It ended right at the deadline.
                    self.abandoned.fetch_sub(1, Ordering::SeqCst);
                }
                if !self.logged_timeout.swap(true, Ordering::Relaxed) {
                    eprintln!(
                        "hyprnux-icons: an app icon took over {timeout:?} to draw and was dropped"
                    );
                }
                Drawn::Late
            }
        }
    }
}

/// `icon` as a `size`×`size` bitmap: see the module doc. Synchronous,
/// with no time budget: for trusted icons only (known test fixtures).
/// Exported only with the TEST ONLY `unbounded-render` feature; anything
/// read from the system goes through [`render_bounded`].
pub fn render(icon: &ResolvedIcon, size: u32) -> Drawn {
    if size == 0 || size > 1024 {
        return Drawn::Failed;
    }
    match icon {
        ResolvedIcon::Png(bytes) => render_png(bytes, size).map_or(Drawn::Failed, Drawn::Bitmap),
        ResolvedIcon::Svg(bytes) => render_svg(bytes, size).map_or(Drawn::Failed, Drawn::Bitmap),
        #[cfg(feature = "jxl")]
        ResolvedIcon::Jxl(icon) => crate::jxl::render(icon, size),
    }
}

fn render_png(bytes: &[u8], size: u32) -> Option<Bitmap> {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_PNG_SIDE);
    limits.max_image_height = Some(MAX_PNG_SIDE);
    limits.max_alloc = Some(MAX_DECODE_ALLOC);
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png);
    reader.limits(limits);
    let decoded = reader.decode().ok()?.into_rgba8();
    Some(square(&decoded, size))
}

/// `decoded` scaled to fit a `size` square, aspect kept, centred.
pub(crate) fn square(decoded: &image::RgbaImage, size: u32) -> Bitmap {
    let (width, height) = fit(decoded.width(), decoded.height(), size);
    let scaled = image::imageops::resize(
        decoded,
        width,
        height,
        image::imageops::FilterType::Triangle,
    );
    let mut square = image::RgbaImage::new(size, size);
    image::imageops::overlay(
        &mut square,
        &scaled,
        i64::from((size - width) / 2),
        i64::from((size - height) / 2),
    );
    Bitmap {
        width: size,
        height: size,
        rgba: square.into_raw(),
    }
}

/// `width`×`height` scaled to fit a `size` square, aspect kept, at least
/// one pixel each way.
fn fit(width: u32, height: u32, size: u32) -> (u32, u32) {
    let longest = width.max(height).max(1) as f64;
    let scale = f64::from(size) / longest;
    let side = |value: u32| ((f64::from(value) * scale).round() as u32).clamp(1, size);
    (side(width), side(height))
}

fn render_svg(bytes: &[u8], size: u32) -> Option<Bitmap> {
    checked_svg(bytes, size, draw_svg)
}

/// The pre-check, then `draw` on the document it accepted: the only way
/// to usvg (the tests count the calls).
fn checked_svg(
    bytes: &[u8],
    size: u32,
    draw: impl FnOnce(&usvg::roxmltree::Document, u32) -> Option<Bitmap>,
) -> Option<Bitmap> {
    // `.svgz`: usvg would inflate it with no bound.
    if bytes.starts_with(&[0x1f, 0x8b]) {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    // No DTD: a `DOCTYPE` is an error, so no entity is ever expanded.
    let xml = usvg::roxmltree::Document::parse_with_options(
        text,
        usvg::roxmltree::ParsingOptions {
            allow_dtd: false,
            nodes_limit: MAX_SVG_NODES,
        },
    )
    .ok()?;
    if !within_bounds(&xml) {
        return None;
    }
    draw(&xml, size)
}

/// The accepted document drawn into a `size` square. usvg converts the
/// document parsed above (`from_xmltree`) and is never handed the bytes:
/// its own parse would allow a DTD (a test pins this).
fn draw_svg(xml: &usvg::roxmltree::Document, size: u32) -> Option<Bitmap> {
    let options = usvg::Options {
        resources_dir: None,
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_xmltree(xml, &options).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(size, size)?;
    let view = tree.size();
    let scale = size as f32 / view.width().max(view.height());
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let offset = |side: f32| (size as f32 - side * scale) / 2.0;
    let transform = tiny_skia::Transform::from_scale(scale, scale)
        .post_translate(offset(view.width()), offset(view.height()));
    if !tree.patterns().is_empty() || !layers_within(tree.root(), transform, size, false) {
        return None;
    }
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let rgba = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let color = pixel.demultiply();
            [color.red(), color.green(), color.blue(), color.alpha()]
        })
        .collect();
    Some(Bitmap {
        width: size,
        height: size,
        rgba,
    })
}

/// Every filter's region under `group`, as drawn with `root`, at most
/// [`MAX_LAYER_SCALE`] × `size` a side. A filter in a mask or clip path
/// (drawn under a transform this walk doesn't follow) is refused.
fn layers_within(group: &usvg::Group, root: tiny_skia::Transform, size: u32, sub: bool) -> bool {
    let limit = MAX_LAYER_SCALE * size as f32;
    if !group.filters().is_empty() {
        if sub {
            return false;
        }
        let drawn = root.pre_concat(group.abs_transform());
        for filter in group.filters() {
            match filter.rect().transform(drawn) {
                Some(rect) if rect.width() <= limit && rect.height() <= limit => {}
                _ => return false,
            }
        }
    }
    let subroots = group
        .clip_path()
        .map(|clip| clip.root())
        .into_iter()
        .chain(group.mask().map(|mask| mask.root()));
    for subroot in subroots {
        if !layers_within(subroot, root, size, true) {
            return false;
        }
    }
    group.children().iter().all(|node| match node {
        usvg::Node::Group(child) => layers_within(child, root, size, sub),
        _ => true,
    })
}

/// The first barrier: nesting depth, and the expanded size with every
/// reference followed (each cycle refused). Conservative: a reference
/// counts in full wherever it is named.
fn within_bounds(xml: &usvg::roxmltree::Document) -> bool {
    use std::collections::HashMap;
    let mut depth: HashMap<usvg::roxmltree::NodeId, usize> = HashMap::new();
    let mut ids = HashMap::new();
    for node in xml.descendants().filter(|node| node.is_element()) {
        let level = node
            .parent()
            .and_then(|parent| depth.get(&parent.id()))
            .map_or(0, |level| level + 1);
        if level > MAX_SVG_DEPTH {
            return false;
        }
        depth.insert(node.id(), level);
        // resvg sizes a pattern's tile from the transform, unbounded.
        if node.tag_name().name() == "pattern" {
            return false;
        }
        if let Some(id) = node.attribute("id") {
            ids.entry(id).or_insert(node.id());
        }
    }
    let mut weights = Weights {
        xml,
        ids: &ids,
        memo: HashMap::new(),
    };
    matches!(weights.of(xml.root_element().id(), 0), Some(weight) if weight <= MAX_SVG_WEIGHT)
}

/// [`within_bounds`]' expanded sizes, memoized; `None` once over the cap
/// or on a cycle.
struct Weights<'a, 'input> {
    xml: &'a usvg::roxmltree::Document<'input>,
    ids: &'a std::collections::HashMap<&'a str, usvg::roxmltree::NodeId>,
    /// `None` while being computed: met again, it is a cycle.
    memo: std::collections::HashMap<usvg::roxmltree::NodeId, Option<u64>>,
}

impl Weights<'_, '_> {
    fn of(&mut self, id: usvg::roxmltree::NodeId, calls: usize) -> Option<u64> {
        // Element depth is capped already; this caps reference chains.
        if calls > 2 * MAX_SVG_DEPTH {
            return None;
        }
        match self.memo.get(&id) {
            Some(Some(weight)) => return Some(*weight),
            Some(None) => return None,
            None => {}
        }
        self.memo.insert(id, None);
        let node = self.xml.get_node(id)?;
        let mut weight: u64 = 1;
        let references: Vec<usvg::roxmltree::NodeId> = node
            .attributes()
            .flat_map(|attribute| references(attribute.name(), attribute.value()))
            .filter_map(|target| self.ids.get(target).copied())
            .collect();
        let children: Vec<usvg::roxmltree::NodeId> = node
            .children()
            .filter(|child| child.is_element())
            .map(|child| child.id())
            .collect();
        for next in references.into_iter().chain(children) {
            weight = weight.checked_add(self.of(next, calls + 1)?)?;
            if weight > MAX_SVG_WEIGHT {
                return None;
            }
        }
        self.memo.insert(id, Some(weight));
        Some(weight)
    }
}

/// The ids an attribute names: `href="#id"`, and every `url(#id)` in any
/// value (`fill`, `clip-path`, `mask`, `marker-*`, `filter`, `style`).
fn references<'v>(name: &str, value: &'v str) -> Vec<&'v str> {
    let mut out = Vec::new();
    if name == "href" {
        if let Some(id) = value.trim().strip_prefix('#') {
            out.push(id);
        }
    }
    let mut rest = value;
    while let Some(start) = rest.find("url(") {
        rest = &rest[start + 4..];
        let end = rest.find(')').unwrap_or(rest.len());
        let inner = rest[..end].trim().trim_matches(['"', '\'']);
        if let Some(id) = inner.strip_prefix('#') {
            out.push(id);
        }
        rest = &rest[end..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Instant;

    fn svg(text: &str) -> ResolvedIcon {
        ResolvedIcon::Svg(Arc::from(text.as_bytes()))
    }

    fn png(image: &image::DynamicImage) -> ResolvedIcon {
        let mut bytes = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        ResolvedIcon::Png(bytes.into())
    }

    /// Runs `render` on `icon` with a guard: the test fails, instead of
    /// hanging, if it takes over a minute. Generous on purpose: a test
    /// never needs a drawing within a deadline, only to not hang.
    fn guarded(icon: ResolvedIcon, size: u32) -> Drawn {
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = send.send(render(&icon, size));
        });
        receive
            .recv_timeout(GENEROUS)
            .expect("the render did not return: it read the target")
    }

    fn opaque_pixels(bitmap: &Bitmap) -> usize {
        bitmap.rgba.chunks(4).filter(|pixel| pixel[3] > 0).count()
    }

    /// The wait for something that must happen, on any machine.
    const GENEROUS: Duration = Duration::from_secs(60);

    /// Whether the pre-check refused `text` before usvg ever saw it: the
    /// drawing step is counted, so this needs no clock.
    fn never_drawn(text: &str) -> bool {
        let calls = std::cell::Cell::new(0);
        let result = checked_svg(text.as_bytes(), 40, |_, _| {
            calls.set(calls.get() + 1);
            None
        });
        result.is_none() && calls.get() == 0
    }

    const RECT: &str = r#"<rect width="16" height="16" fill="red"/>"#;

    fn with_image(href: &str) -> String {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 16 16">{RECT}<image xlink:href="{href}" width="16" height="16"/></svg>"#
        )
    }

    /// Read, `/dev/zero` grows until memory runs out (the default
    /// resolver's `std::fs::read`): the process's peak stays small.
    #[test]
    fn an_image_href_to_dev_zero_is_never_read() {
        let bitmap = guarded(svg(&with_image("/dev/zero")), 40)
            .bitmap()
            .expect("drawn without it");
        assert_eq!((bitmap.width, bitmap.height), (40, 40));
        // SAFETY: `rusage` is plain integers and timevals: all-zero is valid.
        let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
        // SAFETY: getrusage(2) fills the zeroed struct it is handed.
        unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) };
        assert!(usage.ru_maxrss < 1 << 20, "{} KiB at peak", usage.ru_maxrss);
    }

    /// A FIFO nobody writes to: opening it to read would block forever.
    #[test]
    fn an_image_href_to_a_fifo_is_never_opened() {
        let dir = crate::testing::test_dir("raster-fifo");
        let fifo = dir.path().join("blocks.png");
        let c_path = std::ffi::CString::new(fifo.as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: mkfifo(3) on a NUL-terminated path in a test folder.
        assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);
        let drawn = guarded(svg(&with_image(fifo.to_str().unwrap())), 20);
        assert!(drawn.bitmap().is_some());
    }

    /// A `data:` image is refused like a path: only the rectangle shows,
    /// the blue pixel never does.
    #[test]
    fn a_data_href_is_refused() {
        let mut blue = Vec::new();
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            1,
            1,
            image::Rgba([0, 0, 255, 255]),
        ))
        .write_to(&mut Cursor::new(&mut blue), image::ImageFormat::Png)
        .unwrap();
        let base64 = base64_encode(&blue);
        let text = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 16 16"><image xlink:href="data:image/png;base64,{base64}" width="16" height="16"/></svg>"#
        );
        let bitmap = guarded(svg(&text), 20).bitmap().unwrap();
        assert_eq!(opaque_pixels(&bitmap), 0, "nothing drawn");
    }

    fn base64_encode(bytes: &[u8]) -> String {
        const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let n = chunk
                .iter()
                .enumerate()
                .fold(0u32, |n, (i, byte)| n | (u32::from(*byte) << (16 - 8 * i)));
            for i in 0..4 {
                if i <= chunk.len() {
                    out.push(TABLE[((n >> (18 - 6 * i)) & 63) as usize] as char);
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    #[test]
    fn a_huge_view_box_renders_at_the_size() {
        let text = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10000000 10000000"><rect width="10000000" height="10000000" fill="red"/></svg>"#;
        let bitmap = guarded(svg(text), 40).bitmap().unwrap();
        assert_eq!(
            (bitmap.width, bitmap.height, bitmap.rgba.len()),
            (40, 40, 6400)
        );
        assert_eq!(opaque_pixels(&bitmap), 1600, "filled edge to edge");
    }

    #[test]
    fn the_output_is_exactly_the_size() {
        let wide = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 8"><rect width="32" height="8"/></svg>"#;
        for size in [20, 40] {
            let bitmap = render(&svg(wide), size).bitmap().unwrap();
            assert_eq!((bitmap.width, bitmap.height), (size, size));
            assert_eq!(bitmap.rgba.len() as u32, size * size * 4);
            let tall = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
                3,
                60,
                image::Rgba([1, 2, 3, 255]),
            ));
            let bitmap = render(&png(&tall), size).bitmap().unwrap();
            assert_eq!((bitmap.width, bitmap.height), (size, size));
            assert_eq!(bitmap.rgba.len() as u32, size * size * 4);
        }
    }

    /// Small on disk, too many pixels: refused before any big allocation.
    #[test]
    fn a_png_over_the_side_limit_is_refused() {
        let giant = png(&image::DynamicImage::ImageLuma8(image::GrayImage::new(
            MAX_PNG_SIDE + 1,
            8,
        )));
        assert_eq!(render(&giant, 40), Drawn::Failed);
        let huge = png(&image::DynamicImage::ImageLuma8(image::GrayImage::new(
            6000, 6000,
        )));
        assert!(huge.bytes().len() < 1 << 20, "a small file");
        assert_eq!(render(&huge, 40), Drawn::Failed);
        let fine = png(&image::DynamicImage::ImageLuma8(image::GrayImage::new(
            MAX_PNG_SIDE,
            MAX_PNG_SIDE,
        )));
        assert!(render(&fine, 40).bitmap().is_some());
    }

    /// Under usvg's own million-element cap, but endless to draw: three
    /// `<use>` levels of forty copies, 64 000 blurred squares (usvg and
    /// resvg take well over five seconds). Refused by the weight bound,
    /// never handed to usvg.
    #[test]
    fn an_endless_svg_is_refused_at_once() {
        let mut text = String::from(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 100 100"><defs><filter id="f"><feGaussianBlur stdDeviation="20"/></filter><rect id="l0" width="100" height="100" filter="url(#f)"/>"#,
        );
        for level in 1..=3 {
            text.push_str(&format!(r#"<g id="l{level}">"#));
            for _ in 0..40 {
                text.push_str(&format!(r##"<use xlink:href="#l{}"/>"##, level - 1));
            }
            text.push_str("</g>");
        }
        text.push_str(r##"</defs><use xlink:href="#l3"/></svg>"##);
        assert!(never_drawn(&text));
        assert_eq!(guarded(svg(&text), 40), Drawn::Failed);
    }

    /// Ten `<use>` levels of ten copies each: 10¹⁰ elements once expanded.
    #[test]
    fn an_exponential_use_tree_is_refused_at_once() {
        let mut text = String::from(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"><defs><rect id="l0" width="1" height="1"/>"#,
        );
        for level in 1..=10 {
            text.push_str(&format!(r#"<g id="l{level}">"#));
            for _ in 0..10 {
                text.push_str(&format!(r##"<use xlink:href="#l{}"/>"##, level - 1));
            }
            text.push_str("</g>");
        }
        text.push_str(r##"</defs><use xlink:href="#l10"/></svg>"##);
        assert!(never_drawn(&text));
        assert_eq!(guarded(svg(&text), 40), Drawn::Failed);
    }

    #[test]
    fn deep_nesting_cycles_svgz_and_node_floods_are_refused() {
        let deep = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg">{}{}</svg>"#,
            "<g>".repeat(MAX_SVG_DEPTH + 1),
            "</g>".repeat(MAX_SVG_DEPTH + 1)
        );
        assert_eq!(guarded(svg(&deep), 20), Drawn::Failed, "too deep");
        let cycle = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"><g id="a"><use xlink:href="#b"/></g><g id="b"><use xlink:href="#a"/></g></svg>"##;
        assert_eq!(guarded(svg(cycle), 20), Drawn::Failed, "a cycle");
        let pattern = r##"<svg xmlns="http://www.w3.org/2000/svg"><pattern id="p" width="1" height="1"><rect width="1" height="1" fill="url(#p)"/></pattern><rect width="4" height="4" fill="url(#p)"/></svg>"##;
        assert_eq!(
            guarded(svg(pattern), 20),
            Drawn::Failed,
            "a pattern filling itself"
        );
        let flood = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg">{}</svg>"#,
            RECT.repeat(MAX_SVG_NODES as usize)
        );
        assert_eq!(guarded(svg(&flood), 20), Drawn::Failed, "over the node cap");
        let gzip = ResolvedIcon::Svg(Arc::from(&[0x1f, 0x8b, 8, 0][..]));
        assert_eq!(render(&gzip, 20), Drawn::Failed, "svgz");
        let fine = format!(r#"<svg xmlns="http://www.w3.org/2000/svg">{RECT}</svg>"#);
        assert!(guarded(svg(&fine), 20).bitmap().is_some());
    }

    fn tiny() -> Drawn {
        Drawn::Bitmap(Bitmap {
            width: 1,
            height: 1,
            rgba: vec![0; 4],
        })
    }

    fn workers(max: usize) -> &'static Workers {
        Box::leak(Box::new(Workers::new(max)))
    }

    /// A bounded wait for the abandoned workers to end, not a sleep.
    fn wait_idle(workers: &Workers) {
        let deadline = Instant::now() + GENEROUS;
        while workers.abandoned() > 0 {
            assert!(Instant::now() < deadline, "the abandoned workers ended");
            std::thread::yield_now();
        }
    }

    /// The second barrier, with a rasterizer that never answers (no sleep):
    /// the wait ends at the timeout, with no icon.
    #[test]
    fn a_rasterizer_past_the_timeout_gives_no_icon() {
        let workers = workers(MAX_ABANDONED);
        let (hold, never) = mpsc::channel::<()>();
        let result = workers.run(Duration::from_millis(50), move || {
            let _ = never.recv();
            tiny()
        });
        assert_eq!(result, Drawn::Late);
        assert!(workers.run(GENEROUS, tiny).bitmap().is_some());
        drop(hold);
    }

    /// At most two timed-out workers run at once: past that nothing is
    /// drawn and no thread is started, until one ends.
    #[test]
    fn at_most_two_abandoned_workers_run() {
        let workers = workers(2);
        let mut holds = Vec::new();
        for _ in 0..2 {
            let (hold, never) = mpsc::channel::<()>();
            holds.push(hold);
            let stuck = workers.run(Duration::from_millis(20), move || {
                let _ = never.recv();
                tiny()
            });
            assert_eq!(stuck, Drawn::Late);
        }
        assert_eq!(workers.abandoned(), 2);
        let started = Arc::new(AtomicBool::new(false));
        let ran = started.clone();
        let skipped = workers.run(GENEROUS, move || {
            ran.store(true, Ordering::SeqCst);
            tiny()
        });
        assert_eq!(skipped, Drawn::Late);
        assert!(!started.load(Ordering::SeqCst), "no thread was started");
        drop(holds);
        wait_idle(workers);
        assert!(workers.run(GENEROUS, tiny).bitmap().is_some());
    }

    /// A drawing that panics is no icon and frees its place at once: two in
    /// a row, with room for two abandoned workers, leave the pool open.
    #[test]
    fn a_drawing_that_panics_frees_its_place_in_the_pool() {
        let workers = workers(2);
        for _ in 0..2 {
            let panicked = workers.run(GENEROUS, || -> Drawn {
                panic!("a test's drawing panics on purpose")
            });
            assert_eq!(panicked, Drawn::Failed);
            assert_eq!(workers.abandoned(), 0, "not counted as abandoned");
        }
        assert!(workers.run(GENEROUS, tiny).bitmap().is_some());
        assert_eq!(workers.abandoned(), 0);
    }

    /// A drawing past its deadline counts as abandoned for as long as it
    /// runs, and only stops counting when it ends; one that panics late
    /// stops counting the same way.
    #[test]
    fn a_drawing_past_its_deadline_counts_until_it_ends() {
        let workers = workers(2);
        let (release, held) = mpsc::channel::<bool>();
        let late = workers.run(Duration::from_millis(20), move || {
            let panics = held.recv().unwrap_or(false);
            assert!(!panics, "a test's late drawing panics on purpose");
            tiny()
        });
        assert_eq!(late, Drawn::Late);
        assert_eq!(workers.abandoned(), 1, "still running: still counted");
        // Another draw meanwhile neither waits for it nor frees it.
        assert!(workers.run(GENEROUS, tiny).bitmap().is_some());
        assert_eq!(workers.abandoned(), 1);
        release.send(false).unwrap();
        wait_idle(workers);

        let (release, held) = mpsc::channel::<bool>();
        let late = workers.run(Duration::from_millis(20), move || {
            let panics = held.recv().unwrap_or(false);
            assert!(!panics, "a test's late drawing panics on purpose");
            tiny()
        });
        assert_eq!(late, Drawn::Late);
        assert_eq!(workers.abandoned(), 1);
        release.send(true).unwrap();
        wait_idle(workers);
        assert!(workers.run(GENEROUS, tiny).bitmap().is_some());
    }

    /// Security's entity bomb: `a`, 1 000 characters; `b`, 255 `&a;`;
    /// then `&b;` 6 000 times at the top level, which roxmltree's loop
    /// detector doesn't bound. With a DTD that is 1.5 GB of text inside
    /// the XML parse, from an 18 KiB file. Refused before any expansion.
    #[test]
    fn a_dtd_entity_bomb_is_refused_before_expanding() {
        let a = "x".repeat(1000);
        let b = "&a;".repeat(255);
        let text = format!(
            r#"<?xml version="1.0"?><!DOCTYPE svg [<!ENTITY a "{a}"><!ENTITY b "{b}">]><svg xmlns="http://www.w3.org/2000/svg"><text>{}</text></svg>"#,
            "&b;".repeat(6000)
        );
        assert!(text.len() < 32 * 1024);
        assert!(never_drawn(&text), "refused by the parse, before usvg");
        assert_eq!(guarded(svg(&text), 40), Drawn::Failed);
        // SAFETY: `rusage` is plain integers and timevals: all-zero is valid.
        let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
        // SAFETY: getrusage(2) fills the zeroed struct it is handed.
        unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) };
        assert!(usage.ru_maxrss < 1 << 20, "{} KiB at peak", usage.ru_maxrss);
    }

    /// A `DOCTYPE`d SVG never reaches the drawing (usvg): the pre-check
    /// refuses it. The same SVG without it does.
    #[test]
    fn a_doctype_never_reaches_usvg() {
        let body = format!(r#"<svg xmlns="http://www.w3.org/2000/svg">{RECT}</svg>"#);
        let calls = std::cell::Cell::new(0);
        let count = |_: &usvg::roxmltree::Document, _: u32| {
            calls.set(calls.get() + 1);
            None
        };
        let doctype = format!(r#"<!DOCTYPE svg>{body}"#);
        assert_eq!(checked_svg(doctype.as_bytes(), 20, count), None);
        assert_eq!(calls.get(), 0, "refused before usvg");
        let _ = checked_svg(body.as_bytes(), 20, count);
        assert_eq!(calls.get(), 1);
    }

    /// usvg only ever gets the document parsed here: this module never
    /// calls a usvg entry point that parses bytes itself.
    #[test]
    fn usvg_never_parses_the_bytes_itself() {
        let source = include_str!("raster.rs");
        for call in [["Tree::", "from_data"], ["Tree::", "from_str"]] {
            assert!(!source.contains(&call.concat()), "{}", call.concat());
        }
        assert!(source.contains(&["Tree::", "from_xmltree"].concat()));
    }

    /// A filter or a pattern blown up ×10 000 by a transform on a 40 px
    /// canvas: refused, nothing allocated for it. A shadow-sized blur is
    /// drawn.
    #[test]
    fn a_huge_filter_region_or_any_pattern_is_refused() {
        let filter = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 40"><filter id="f"><feFlood flood-color="red"/></filter><g transform="scale(10000)"><rect width="1" height="1" filter="url(#f)"/></g></svg>"#;
        assert_eq!(guarded(svg(filter), 40), Drawn::Failed);
        // Refused by the region check itself (the canvas is 40 units: the
        // drawing's scale is 1), before resvg allocates anything.
        let xml = usvg::roxmltree::Document::parse(filter).unwrap();
        let tree = usvg::Tree::from_xmltree(&xml, &usvg::Options::default()).unwrap();
        assert!(!layers_within(
            tree.root(),
            tiny_skia::Transform::identity(),
            40,
            false
        ));
        let pattern = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 40"><pattern id="p" width="1" height="1" patternUnits="userSpaceOnUse"><rect width="1" height="1"/></pattern><g transform="scale(10000)"><rect width="1" height="1" fill="url(#p)"/></g></svg>"#;
        assert_eq!(guarded(svg(pattern), 40), Drawn::Failed);
        let shadow = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 40"><filter id="s"><feGaussianBlur stdDeviation="1"/></filter><rect x="4" y="4" width="32" height="32" filter="url(#s)"/></svg>"#;
        let drawn = guarded(svg(shadow), 40)
            .bitmap()
            .expect("a shadow-sized blur");
        assert!(opaque_pixels(&drawn) > 0);
    }

    /// The worker's reduced stack holds an SVG at the caps: nesting at
    /// [`MAX_SVG_DEPTH`], each level its own layer, and a `<use>` chain
    /// at the bottom. A stack overflow would abort the whole test run.
    #[test]
    fn the_worker_stack_holds_an_svg_at_the_depth_cap() {
        let chain = 40;
        let mut defs = String::new();
        for link in 0..chain {
            defs.push_str(&format!(
                r##"<g id="c{link}" opacity="0.99"><use xlink:href="#c{}"/></g>"##,
                link + 1
            ));
        }
        defs.push_str(&format!(r#"<rect id="c{chain}" width="16" height="16"/>"#));
        let levels = MAX_SVG_DEPTH - 1;
        let text = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 16 16"><defs>{defs}</defs>{}<use xlink:href="#c0"/>{}</svg>"##,
            r#"<g opacity="0.99" transform="translate(0.01)">"#.repeat(levels),
            "</g>".repeat(levels)
        );
        // A real worker, with its reduced stack, but its own generous
        // wait: an unoptimized build under load takes far over the
        // production 250 ms, and the stack is what is under test.
        let icon = svg(&text);
        let bitmap = workers(MAX_ABANDONED)
            .run(GENEROUS, move || render(&icon, 40))
            .bitmap()
            .expect("drawn at the caps");
        assert!(opaque_pixels(&bitmap) > 0);
    }
}
