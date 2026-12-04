//! An app's `Icon=` value to a small RGBA bitmap, with no UI toolkit: the
//! caller turns the [`Bitmap`] into its own image type.
//!
//! - [`IconSource`] and [`IconResolver`]: the freedesktop icon theme
//!   lookup, an `Icon=` value to the checked bytes of one PNG or SVG file
//!   ([`ResolvedIcon`]). See the `lookup` bounds below.
//! - [`render_bounded`]: a [`ResolvedIcon`] to an exact-size [`Bitmap`],
//!   in a worker, within a time budget and a process-wide pool; its
//!   [`Drawn`] says why when there is none.
//! - With the `jxl` feature, `JxlIcon`: a JPEG XL file a caller read and
//!   checked itself, drawn by [`render_bounded`] too (`jxl.rs` has its
//!   bounds).
//!
//! **Bounded only.** Every icon read from the system (a `.desktop` file,
//! an icon theme, a package) is untrusted and goes through
//! [`render_bounded`]. The unbounded rasterizer behind it, `render`, has
//! no time budget and no pool: it is exported only with the TEST ONLY
//! `unbounded-render` feature, for tests whose icons are known fixtures.
//! A test that reads a hostile icon never uses it.
//!
//! **Limits.** Lookup: [`MAX_PNG_BYTES`], [`MAX_SVG_BYTES`],
//! [`MAX_INDEX_THEME_BYTES`], [`MAX_INHERIT_DEPTH`], [`MAX_THEMES`],
//! [`MAX_DIRECTORIES`]. Rasterizing: [`MAX_PNG_SIDE`],
//! [`MAX_DECODE_ALLOC`], [`MAX_SVG_NODES`], [`MAX_SVG_DEPTH`],
//! [`MAX_SVG_WEIGHT`], [`MAX_LAYER_SCALE`], [`RENDER_TIMEOUT`],
//! [`MAX_ABANDONED`]. The module docs of `lookup.rs` and `raster.rs` give
//! each rule.

#[cfg(feature = "jxl")]
mod jxl;
mod lookup;
mod raster;
#[cfg(feature = "test-data")]
pub mod test_data;

#[cfg(feature = "jxl")]
pub use jxl::{JxlIcon, JxlRefusal, MAX_JXL_SIDE};

pub use lookup::{
    IconResolver, IconSource, ResolvedIcon, MAX_DIRECTORIES, MAX_INDEX_THEME_BYTES,
    MAX_INHERIT_DEPTH, MAX_PNG_BYTES, MAX_SVG_BYTES, MAX_THEMES, PIXMAPS,
};
#[cfg(feature = "unbounded-render")]
pub use raster::render;
pub use raster::{
    render_bounded, Bitmap, Drawn, MAX_ABANDONED, MAX_DECODE_ALLOC, MAX_LAYER_SCALE, MAX_PNG_SIDE,
    MAX_SVG_DEPTH, MAX_SVG_NODES, MAX_SVG_WEIGHT, RENDER_TIMEOUT,
};

/// Test fixtures, and each test's own folder, removed when dropped.
#[cfg(test)]
pub(crate) mod testing {
    use std::path::{Path, PathBuf};

    use hyprnux_appearance::testing::ScratchDir;

    /// The fixture icon themes and loose folder (`icons/`, `pixmaps/`).
    pub fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
    }

    pub fn test_dir(label: &str) -> ScratchDir {
        ScratchDir::new(label)
    }
}
