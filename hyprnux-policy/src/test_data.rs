//! TEST ONLY (`test-data` feature, turned on in dev-dependencies only):
//! the shared vectors and their runner, for the tests of the crates that
//! use this one. Each path is this crate's folder, wherever Cargo put it.

/// The shared vectors' folder (`tests/vectors`), as the runner reads it.
pub const VECTORS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vectors");

/// The shared vectors' index (`tests/vectors/index.json`).
pub const VECTORS_INDEX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vectors/index.json");

// The runner checks each vector with `Trust::for_tests`: it needs the
// `test-trust` feature too.
#[cfg(feature = "test-trust")]
#[path = "../tests/vector_runner/mod.rs"]
pub mod vector_runner;
