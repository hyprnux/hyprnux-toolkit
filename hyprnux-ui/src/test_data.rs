//! TEST ONLY (`test-data` feature, turned on in dev-dependencies only):
//! what other crates' tests read of this crate, as bytes read at this
//! crate's own build or as a path of this crate's folder, wherever Cargo
//! put it.

/// The appearance cascade's executable spec
/// (`docs/appearance-merge-vectors.json`).
pub const APPEARANCE_MERGE_VECTORS: &str = include_str!("../docs/appearance-merge-vectors.json");

/// This crate's sources (`src`), for a scan of its code.
pub const SRC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
