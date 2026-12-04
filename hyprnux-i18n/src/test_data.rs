//! TEST ONLY (`test-data` feature, turned on in dev-dependencies only):
//! what other crates' tests read of this crate, as bytes read at this
//! crate's own build or as a path of this crate's folder, wherever Cargo
//! put it.

/// The shared resolution vectors (`tests/vectors/resolution.json`).
pub const RESOLUTION_VECTORS: &str = include_str!("../tests/vectors/resolution.json");

/// This crate's sources (`src`), for a scan of its code.
pub const SRC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
