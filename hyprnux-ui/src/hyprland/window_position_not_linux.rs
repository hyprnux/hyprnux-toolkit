#![forbid(unsafe_code)]
//! The window's position off Linux: there is no Hyprland to ask, so it is never known. The same API as
//! `window_position.rs`.

/// Never known off Linux.
pub fn window_position() -> Option<(i32, i32)> {
    None
}

/// Nothing is kept off Linux, so nothing goes stale.
pub fn invalidate() {}
