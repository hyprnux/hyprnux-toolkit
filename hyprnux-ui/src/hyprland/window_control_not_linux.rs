#![forbid(unsafe_code)]
//! Window control off Linux: there is no Hyprland to dispatch to and no event socket to read, so no window is ever
//! resolved, nothing is dispatched and no event comes. The same API as `window_control.rs`.

use iced::{Subscription, Task};

use crate::components::window_chrome::{ChromeAction, ChromeState};

/// Which `hyprctl` dispatch dialect a Hyprland session speaks; there is none off Linux, so only the classic one is
/// ever named.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispatchBackend {
    /// A Lua config provider.
    LuaRepl,
    /// The classic `hyprctl dispatch <name> <args>` line.
    Classic,
}

/// Always the classic dialect: nothing is probed.
pub fn backend() -> DispatchBackend {
    DispatchBackend::Classic
}

/// A handle to this process's own window on Hyprland; none is ever resolved off Linux.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowHandle {
    selector: String,
}

impl WindowHandle {
    /// The bare `0x…` address.
    pub(crate) fn bare(&self) -> &str {
        self.selector
            .strip_prefix("address:")
            .unwrap_or(&self.selector)
    }

    /// The full `"address:0x…"` selector.
    pub(crate) fn selector(&self) -> &str {
        &self.selector
    }
}

#[cfg(test)]
impl WindowHandle {
    /// Test-only constructor, as `window_control.rs` has.
    pub(crate) fn for_test(bare_address: &str) -> Self {
        Self {
            selector: format!("address:{bare_address}"),
        }
    }
}

/// No window to resolve off Linux.
pub fn resolve_handle() -> Option<WindowHandle> {
    None
}

/// No tags off Linux.
pub(crate) fn window_tags(handle: &WindowHandle) -> Option<Vec<String>> {
    let _ = handle;
    None
}

/// No window of ours is ever listed off Linux: resolves at once to `None`.
pub async fn own_window_mapped() -> Option<WindowHandle> {
    None
}

/// What Hyprland's event socket says of a window; none comes off Linux. The same as `window_control.rs`'s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChromeEvent {
    /// `changefloatingmode>>ADDRESS,FLOATING`.
    FloatingMode { address: String, floating: bool },
    /// `pin>>ADDRESS,PINSTATE`.
    Pin { address: String, pinned: bool },
    /// `fullscreen>>STATE`.
    Fullscreen { fullscreen: bool },
    /// `activewindowv2>>ADDRESS`; `None` when nothing is focused.
    ActiveWindow { address: Option<String> },
}

/// Whether `address` names `handle`'s window (the `0x` prefix is optional on either side).
pub(crate) fn event_matches_handle(handle: &WindowHandle, address: &str) -> bool {
    handle.bare().trim_start_matches("0x") == address.trim_start_matches("0x")
}

/// No event socket off Linux.
pub(crate) fn events() -> Subscription<ChromeEvent> {
    Subscription::none()
}

/// Nothing to dispatch to off Linux: resolves at once to `Ok(())`, as an action with no command does.
pub fn dispatch(action: ChromeAction, handle: WindowHandle) -> Task<Result<(), String>> {
    let _ = (action, handle);
    Task::done(Ok(()))
}

/// No state to read off Linux: resolves at once to `None`, as a failed read does.
pub fn fetch_state(handle: WindowHandle) -> Task<Option<ChromeState>> {
    let _ = handle;
    Task::done(None)
}
