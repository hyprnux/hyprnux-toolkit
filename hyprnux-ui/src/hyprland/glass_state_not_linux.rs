#![forbid(unsafe_code)]
//! Whether hyprglass draws glass behind the window, off Linux: there is no hyprglass, so never, and nothing is
//! subscribed to. The same API as `glass_state.rs`.

use iced::Subscription;

use super::window_control::WindowHandle;

/// No hyprglass off Linux.
pub(super) fn current(window: Option<&WindowHandle>) -> bool {
    let _ = window;
    false
}

/// Never says anything off Linux: the glass stays off.
pub fn compositor_glass() -> Subscription<bool> {
    Subscription::none()
}
