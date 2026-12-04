//! TEST ONLY (`test-data` feature, turned on in dev-dependencies only):
//! what other crates' tests read of this crate, as a path of this crate's
//! folder, wherever Cargo put it.

/// The fixture icon themes, loose folder and JPEG XL files
/// (`tests/fixtures`: `icons/`, `pixmaps/`, `jxl/`).
pub const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
