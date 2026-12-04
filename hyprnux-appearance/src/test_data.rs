//! TEST ONLY (`test-data` feature, turned on in dev-dependencies only):
//! what other crates' tests read of this crate, as a path of this crate's
//! folder, wherever Cargo put it. Not `test-support`'s `testing`, whose
//! helpers write files.

/// This crate's sources (`src`), for a scan of its code.
pub const SRC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
