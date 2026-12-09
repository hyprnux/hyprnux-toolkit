//! What the test files share: where the standard's published examples are.

use std::path::{Path, PathBuf};

/// A published example of the standard, given by its path below the
/// standard's `docs/standard` folder. That folder is not part of this crate:
/// it is found two or three folders up when the crate sits in a Hyprnux
/// checkout. Without it, `None` comes back after a line on stderr, and the
/// calling test compares nothing.
pub fn standard_file(relative: &str) -> Option<PathBuf> {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    // hyprnux-inputs: docs/standard
    let found = ["../../docs/standard", "../../../docs/standard"]
        .iter()
        .map(|candidate| manifest.join(candidate).join(relative))
        .find(|path| path.exists());
    if found.is_none() {
        eprintln!("skipped: docs/standard/{relative} is not in this repository");
    }
    found
}
