//! What the launcher says on its standard error, which xdph sends to its own
//! journal. Its standard output is the selection line and nothing else, so
//! nothing here ever prints there.
//!
//! A line that names an app or a window (an app's readable name, a chosen
//! target) is written only in debugging mode, `HYPRNUX_SCREENCAST_DEBUG` set
//! to something other than empty or `0`, like the relay: what a person shares
//! is not a thing for a journal. Everything else (why it fell back to the
//! original picker, say) is always written.

use std::io::Write;
use std::sync::OnceLock;

const PREFIX: &str = "hyprnux-screencast-picker";

/// Whether the debugging mode is on.
pub fn debug_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var_os("HYPRNUX_SCREENCAST_DEBUG").is_some_and(|v| !v.is_empty() && v != "0")
    })
}

/// A line that names no app and no window. A standard error that is closed or
/// full loses it; the launcher goes on.
pub fn note(message: &str) {
    let _ = writeln!(std::io::stderr(), "{PREFIX}: {message}");
}

/// A line that may name an app or a window: written in debugging mode only,
/// and not even built otherwise.
pub fn debug_note(message: impl FnOnce() -> String) {
    if debug_enabled() {
        note(&message());
    }
}
