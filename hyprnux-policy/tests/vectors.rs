//! Runs every vector of `tests/vectors/index.json` through the reader (the
//! README describes the format; the runner is `vector_runner`, shared with
//! the crates that use this one).
//!
//! Fixtures are built under `$HYPRNUX_POLICY_FIXTURES` (default
//! `tests/fixtures.tmp/`), one directory per vector standing in for `/`.

use std::path::{Path, PathBuf};

mod vector_runner;

#[test]
fn every_vector() {
    let fixtures = std::env::var_os("HYPRNUX_POLICY_FIXTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures.tmp"));
    vector_runner::run_all(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors"),
        &fixtures,
    );
}
