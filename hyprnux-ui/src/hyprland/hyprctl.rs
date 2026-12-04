//! The one way this crate runs `hyprctl`: through the bounded runner of
//! `hyprctl_runner` (the absolute `/usr/bin/hyprctl`, checked arguments,
//! never for longer than [`TIMEOUT`], output capped), and only when this session's
//! Hyprland socket exists. A frozen or vanished Hyprland must not freeze
//! the app asking it something: several of these calls run on the UI
//! thread at startup (the dispatch dialect, the window rounding, the blur
//! probe).
//!
//! Public so other Hyprnux apps run `hyprctl` the same way rather
//! than with a copy.
//!
//! Nothing here reaches Hyprland until the program has called
//! [`allow_compositor`] (re-exported as `hyprnux_ui::allow_compositor`),
//! once, at the top of its `main()`. A test never runs `main()`, so the
//! tests of every crate built on this one find no session: no `hyprctl`
//! call, no event socket. `cfg!(test)` alone only held for this crate's own
//! tests, not for those of an app depending on it.
//!
//! [`TIMEOUT`]: crate::hyprland::hyprctl::TIMEOUT

use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::Output;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Where Hyprland installs `hyprctl`, and how long one call may take
/// before it is killed, by default.
pub use super::hyprctl_runner::{HYPRCTL, TIMEOUT};

/// Set once by [`allow_compositor`]; never cleared.
static ALLOWED: AtomicBool = AtomicBool::new(false);

/// Lets this program reach Hyprland: `hyprctl` calls and its event socket.
/// Every Hyprnux app calls it once, first thing in `main()`; until then
/// [`session_dir`] finds no session, so nothing in this crate talks to the
/// compositor. Tests never call it.
pub fn allow_compositor() {
    ALLOWED.store(true, Ordering::Relaxed);
}

/// Whether [`allow_compositor`] has been called in this program.
pub fn compositor_allowed() -> bool {
    ALLOWED.load(Ordering::Relaxed)
}

/// This session's Hyprland runtime directory
/// (`$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE`), holding its
/// request (`.socket.sock`) and event (`.socket2.sock`) sockets.
/// `/run/user/<uid>` stands for an unset `XDG_RUNTIME_DIR`, as `hyprctl`
/// itself does (`sudo -E`, a stripped environment). `None` off-Hyprland
/// (no signature), and `None` until [`allow_compositor`] is called: every
/// way this crate reaches Hyprland starts here. This crate's own tests
/// never read the session they inherited, only the fake one a test sets
/// (`test_session::set`).
pub fn session_dir() -> Option<PathBuf> {
    let (runtime_dir, signature) = session_env()?;
    super::hyprctl_runner::session_dir_from(
        runtime_dir,
        signature,
        // SAFETY: getuid(2) is always safe to call and cannot fail.
        unsafe { libc::getuid() },
    )
}

/// `XDG_RUNTIME_DIR` and `HYPRLAND_INSTANCE_SIGNATURE` once the program
/// has allowed the compositor; `None` before.
#[cfg(not(test))]
fn session_env() -> Option<(Option<std::ffi::OsString>, Option<std::ffi::OsString>)> {
    compositor_allowed().then(|| {
        (
            std::env::var_os("XDG_RUNTIME_DIR"),
            std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE"),
        )
    })
}

/// In this crate's tests: the fake session a test set, never the
/// environment, which names the session the tests were started from.
#[cfg(test)]
fn session_env() -> Option<(Option<std::ffi::OsString>, Option<std::ffi::OsString>)> {
    test_session::get()
}

/// The session this crate's tests see in the place of the environment's:
/// none until a test sets one.
#[cfg(test)]
pub(crate) mod test_session {
    use std::ffi::OsString;
    use std::sync::Mutex;

    type Session = (Option<OsString>, Option<OsString>);
    static SESSION: Mutex<Option<Session>> = Mutex::new(None);

    /// Held by every test that sets the fake session or relies on none
    /// being set, so two of them never see each other's.
    pub(crate) static HELD: Mutex<()> = Mutex::new(());

    /// `XDG_RUNTIME_DIR` and `HYPRLAND_INSTANCE_SIGNATURE` as this test
    /// wants them seen; `None` for no session at all.
    pub(crate) fn set(session: Option<(Option<&str>, Option<&str>)>) {
        *SESSION.lock().unwrap_or_else(|e| e.into_inner()) = session.map(|(runtime, signature)| {
            (runtime.map(OsString::from), signature.map(OsString::from))
        });
    }

    pub(super) fn get() -> Option<Session> {
        SESSION.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// The socket `hyprctl` talks to, `<session_dir>/.socket.sock`.
pub fn request_socket() -> Option<PathBuf> {
    session_dir().map(|dir| dir.join(".socket.sock"))
}

/// Runs `hyprctl <args>` and returns its output, whatever its exit code.
/// `Err` without spawning anything before [`allow_compositor`], or when
/// this session's request socket doesn't exist (not Hyprland, or Hyprland
/// gone), and `Err` when its arguments are refused
/// (`hyprctl_runner::check_arguments`), when `hyprctl` can't start,
/// outlives [`TIMEOUT`] or writes more than `hyprctl_runner::MAX_OUTPUT`
/// bytes to one stream (it is killed then).
///
/// The arguments go through argv, never a shell, but Hyprland still parses
/// them: a string from an untrusted source never goes into `dispatch exec`
/// or any argument Hyprland interprets.
pub fn run<I, S>(args: I) -> Result<Output, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    run_with_timeout(args, TIMEOUT)
}

/// [`run`], killed after `timeout` instead of [`TIMEOUT`].
pub fn run_with_timeout<I, S>(args: I, timeout: Duration) -> Result<Output, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    if cfg!(test) {
        return Err("refused: no hyprctl call in a test build".into());
    }
    if !compositor_allowed() {
        return Err("refused: allow_compositor() was not called".into());
    }
    let socket = request_socket().ok_or("not a Hyprland session")?;
    if !socket.exists() {
        return Err(format!("no Hyprland socket at {}", socket.display()));
    }
    super::hyprctl_runner::run(args, timeout).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The session the tests were started from is never seen: only a fake
    /// one a test set (none here, whatever the environment says).
    #[test]
    fn a_test_never_sees_the_session_it_was_started_from() {
        let _held = test_session::HELD.lock().unwrap_or_else(|e| e.into_inner());
        test_session::set(None);
        assert_eq!(session_dir(), None);
        assert_eq!(request_socket(), None);
    }

    /// Inside or outside a Hyprland session, a test never reaches it.
    #[test]
    fn a_test_build_never_runs_hyprctl() {
        assert!(run(["version"]).unwrap_err().contains("test build"));
    }
}
