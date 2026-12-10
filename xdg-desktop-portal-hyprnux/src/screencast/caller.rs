//! Who may call the relay's own interface (see [`crate::control`]).
//!
//! For every call the relay asks the bus for the credentials of the caller's
//! connection (`GetConnectionCredentials`: user id and process id) and
//! accepts it only when the user id is the relay's own AND the program the
//! process runs (`/proc/<pid>/exe`) is one of a short closed list written
//! down here. Anyone else is refused with `AccessDenied`.
//!
//! What this is worth: a reduction of surface, not a security boundary. A
//! process of the same user can run any program in the list with a
//! configuration of its own (the shell is `quickshell`, which runs whatever
//! QML it is given), or inject code into one that is running, and then it
//! passes. It keeps out the ordinary case: a script, a browser extension's
//! native helper or a compromised app that merely finds the bus name and
//! calls it. What the interface can do (list, forget, say who is asking) is
//! deliberately small, so that what such a process wins is little.

use std::path::{Path, PathBuf};

use zbus::names::BusName;
use zbus::Connection;

use crate::relay::RelayError;

/// The programs that may call the control interface, as the kernel reports
/// them in `/proc/<pid>/exe` (symbolic links resolved), once the one suffix
/// [`running_path`] knows about is taken off.
pub const ALLOWED_EXES: &[&str] = &[
    // The shell: `hyprnux-shell.service` runs `/usr/bin/quickshell -p
    // /usr/share/hyprnux/shell/shell.qml`.
    "/usr/bin/quickshell",
    // The Settings app, installed by the `hyprnux-settings` package.
    "/usr/bin/hyprnux-settings",
    // The launcher of our own screen-cast picker. Nothing installs it yet;
    // this is where it will live.
    "/usr/lib/hyprnux/hyprnux-screencast-picker",
];

/// Debug builds only, for the tests: the path of one more program that may
/// call. Release builds do not read it (the function below is compiled to
/// `None`), so the closed list above is the whole list there.
#[cfg(debug_assertions)]
pub const TEST_EXE_ENV: &str = "HYPRNUX_SCREENCAST_TEST_CALLER_EXE";

#[cfg(debug_assertions)]
fn extra_exe() -> Option<PathBuf> {
    std::env::var_os(TEST_EXE_ENV)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

#[cfg(not(debug_assertions))]
fn extra_exe() -> Option<PathBuf> {
    None
}

fn own_uid() -> u32 {
    // SAFETY: geteuid has no preconditions and cannot fail.
    unsafe { libc::geteuid() }
}

/// What the kernel appends to `/proc/<pid>/exe` when the file a process runs
/// has been replaced or removed since it started. A system update does that
/// to every running program (the shell, the Settings app) until it restarts.
const DELETED_SUFFIX: &str = " (deleted)";

/// The path a program runs from: `exe` as the kernel reports it, with ONE
/// " (deleted)" suffix (and its space) taken off when there is one. Only one:
/// a path that still ends in the suffix afterwards is not on the list, and
/// neither is one that has the suffix anywhere but at its end.
///
/// What this costs: a file really named "... (deleted)" in the same folder
/// would pass for the program it is named after. Nothing of the kind can
/// exist in `/usr/bin` or `/usr/lib/hyprnux` (only root writes there), which
/// is why the suffix is accepted at all: without it the shell and the
/// Settings app would be refused after every update until they restart. A
/// process in a mount namespace of its own could fake the plain path just as
/// well, so the suffix adds nothing to what such a process wins.
fn running_path(exe: &Path) -> &Path {
    match exe.to_str().and_then(|s| s.strip_suffix(DELETED_SUFFIX)) {
        Some(path) => Path::new(path),
        None => exe,
    }
}

/// Whether a caller with this user id running this program is let in.
/// `extra` is the debug-build test program, `None` in a release build.
pub fn is_allowed(caller_uid: u32, own_uid: u32, exe: &Path, extra: Option<&Path>) -> bool {
    let exe = running_path(exe);
    caller_uid == own_uid
        && (ALLOWED_EXES.iter().any(|allowed| exe == Path::new(allowed)) || extra == Some(exe))
}

fn denied() -> RelayError {
    RelayError::access_denied("this program may not use this interface")
}

/// Lets the caller `sender` (a unique bus name) in, or says why not. A bus
/// that cannot say who the caller is, or a process that is gone already, is a
/// refusal too.
pub async fn check(connection: &Connection, sender: &str) -> Result<(), RelayError> {
    let name = BusName::try_from(sender).map_err(|_| denied())?;
    let proxy = zbus::fdo::DBusProxy::new(connection)
        .await
        .map_err(|_| denied())?;
    let credentials = proxy
        .get_connection_credentials(name)
        .await
        .map_err(|_| denied())?;
    let (Some(uid), Some(pid)) = (credentials.unix_user_id(), credentials.process_id()) else {
        return Err(denied());
    };
    let exe = std::fs::read_link(format!("/proc/{pid}/exe")).map_err(|_| denied())?;
    let extra = extra_exe();
    if is_allowed(uid, own_uid(), &exe, extra.as_deref()) {
        Ok(())
    } else {
        if crate::relay::debug_enabled() {
            eprintln!(
                "xdg-desktop-portal-hyprnux-screencast: refused a call of the control interface from {}",
                exe.display()
            );
        }
        Err(denied())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: u32 = 1000;

    #[test]
    fn only_the_listed_programs_of_the_same_user_are_let_in() {
        for exe in ALLOWED_EXES {
            assert!(is_allowed(ME, ME, Path::new(exe), None), "{exe}");
            // Another user: never, whatever the program.
            assert!(!is_allowed(ME + 1, ME, Path::new(exe), None), "{exe}");
            assert!(!is_allowed(0, ME, Path::new(exe), None), "{exe}");
        }
    }

    #[test]
    fn any_other_program_is_refused() {
        for exe in [
            "/usr/bin/python3",
            "/usr/bin/bash",
            "/usr/bin/quickshell-evil",
            "/usr/bin/quickshell ",
            "/tmp/quickshell",
            "/home/u/bin/hyprnux-settings",
            "quickshell",
            "",
            "/usr/bin/../bin/quickshell",
            "/usr/lib/hyprnux/hyprnux-screencast-picker/x",
        ] {
            assert!(!is_allowed(ME, ME, Path::new(exe), None), "{exe:?}");
        }
    }

    #[test]
    fn a_program_updated_while_it_runs_is_let_in_with_exactly_one_suffix() {
        for exe in ALLOWED_EXES {
            // The shell after a system update: the kernel says "(deleted)".
            let updated = format!("{exe} (deleted)");
            assert!(is_allowed(ME, ME, Path::new(&updated), None), "{updated}");
            // Still only for the same user.
            assert!(!is_allowed(ME + 1, ME, Path::new(&updated), None));
            // Only one suffix comes off: two are a file of that name.
            let twice = format!("{exe} (deleted) (deleted)");
            assert!(!is_allowed(ME, ME, Path::new(&twice), None), "{twice}");
            // The suffix at the end and nowhere else, with its space and
            // exactly as the kernel writes it.
            for odd in [
                format!("{exe} (deleted)/x"),
                format!("{exe}(deleted)"),
                format!("{exe}  (deleted)"),
                format!("{exe} (DELETED)"),
                format!("{exe} (deleted) "),
                format!("{exe} (deleted"),
            ] {
                assert!(!is_allowed(ME, ME, Path::new(&odd), None), "{odd:?}");
            }
        }
        // A path that is not on the list stays out with the suffix too.
        for exe in [
            "/tmp/quickshell (deleted)",
            "/usr/bin/python3 (deleted)",
            "/usr/bin/quickshell-evil (deleted)",
            "/home/u/bin/hyprnux-settings (deleted)",
            "/usr/bin/../bin/quickshell (deleted)",
            " (deleted)",
            "(deleted)",
        ] {
            assert!(!is_allowed(ME, ME, Path::new(exe), None), "{exe:?}");
        }
        // The debug-build test program gets the same treatment.
        let test = Path::new("/target/debug/deps/test-1234");
        assert!(is_allowed(
            ME,
            ME,
            Path::new("/target/debug/deps/test-1234 (deleted)"),
            Some(test)
        ));
        assert!(!is_allowed(
            ME,
            ME,
            Path::new("/target/debug/deps/test-1234 (deleted) (deleted)"),
            Some(test)
        ));
    }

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

    #[test]
    fn the_test_program_only_counts_when_given_and_for_the_same_user() {
        let test = Path::new("/target/debug/deps/test-1234");
        assert!(!is_allowed(ME, ME, test, None));
        assert!(is_allowed(ME, ME, test, Some(test)));
        assert!(!is_allowed(ME + 1, ME, test, Some(test)));
        assert!(!is_allowed(ME, ME, Path::new("/usr/bin/bash"), Some(test)));
    }

    #[test]
    fn the_list_is_short_closed_and_made_of_absolute_paths() {
        assert!(ALLOWED_EXES.len() <= 4);
        for exe in ALLOWED_EXES {
            assert!(Path::new(exe).is_absolute(), "{exe}");
            assert!(!exe.contains(".."), "{exe}");
            assert!(
                exe.starts_with("/usr/bin/") || exe.starts_with("/usr/lib/hyprnux/"),
                "{exe}: only system-installed programs"
            );
        }
    }
}
