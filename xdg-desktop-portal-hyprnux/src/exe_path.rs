//! How a process's program is read from `/proc/<pid>/exe`, for the two
//! programs that check who is on the other end of a connection: the relay
//! (who calls its control interface, `screencast/caller.rs`) and the picker
//! launcher (who answers on the shell's socket, `picker/shell.rs`). Each of
//! them includes this file as a module of its own; it is not part of the
//! Settings backend.

use std::path::Path;

/// What the kernel appends to `/proc/<pid>/exe` when the file a process runs
/// has been replaced or removed since it started. A system update does that
/// to every running program (the shell, the Settings app) until it restarts.
const DELETED_SUFFIX: &str = " (deleted)";

/// The path a program runs from: `exe` as the kernel reports it, with ONE
/// " (deleted)" suffix (and its space) taken off when there is one. Only one:
/// a path that still ends in the suffix afterwards is not on any list, and
/// neither is one that has the suffix anywhere but at its end.
///
/// What this costs: a file really named "... (deleted)" in the same folder
/// would pass for the program it is named after. Nothing of the kind can
/// exist in `/usr/bin` or `/usr/lib/hyprnux` (only root writes there), which
/// is why the suffix is accepted at all: without it the shell and the
/// Settings app would be refused after every update until they restart. A
/// process in a mount namespace of its own could fake the plain path just as
/// well, so the suffix adds nothing to what such a process wins.
pub fn running_path(exe: &Path) -> &Path {
    match exe.to_str().and_then(|s| s.strip_suffix(DELETED_SUFFIX)) {
        Some(path) => Path::new(path),
        None => exe,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_suffix_comes_off_once_and_only_at_the_end() {
        for (exe, path) in [
            ("/usr/bin/quickshell (deleted)", "/usr/bin/quickshell"),
            (
                "/usr/bin/quickshell (deleted) (deleted)",
                "/usr/bin/quickshell (deleted)",
            ),
            ("/usr/bin/quickshell", "/usr/bin/quickshell"),
            ("/a (deleted)/b", "/a (deleted)/b"),
            ("(deleted)", "(deleted)"),
            (" (deleted)", ""),
        ] {
            assert_eq!(running_path(Path::new(exe)), Path::new(path), "{exe:?}");
        }
    }
}
