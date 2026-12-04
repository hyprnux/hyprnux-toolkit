#![forbid(unsafe_code)]
//! `hyprctl` off Linux: there is no Hyprland, so nothing is run and no process is started. Every call says it is
//! not available, and `session_dir`/`request_socket` find no session. The same API as `hyprctl.rs`.

use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::Output;
use std::time::Duration;

/// Where Hyprland installs `hyprctl` on Linux; nothing is run from it here.
pub const HYPRCTL: &str = "/usr/bin/hyprctl";

/// How long one `hyprctl` call may take on Linux; no call is made here.
pub const TIMEOUT: Duration = Duration::from_secs(3);

/// Nothing to allow off Linux; kept so `main()` reads the same everywhere.
pub fn allow_compositor() {}

/// Never: there is no compositor to reach off Linux.
pub fn compositor_allowed() -> bool {
    false
}

/// No Hyprland session off Linux.
pub fn session_dir() -> Option<PathBuf> {
    None
}

/// No request socket off Linux.
pub fn request_socket() -> Option<PathBuf> {
    None
}

/// Always `Err`: `hyprctl` is not run off Linux.
pub fn run<I, S>(args: I) -> Result<Output, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    run_with_timeout(args, TIMEOUT)
}

/// Always `Err`: `hyprctl` is not run off Linux.
pub fn run_with_timeout<I, S>(args: I, timeout: Duration) -> Result<Output, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let _ = (args, timeout);
    Err("hyprctl is not available off Linux".into())
}
