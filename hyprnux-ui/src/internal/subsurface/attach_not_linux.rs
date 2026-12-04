#![forbid(unsafe_code)]
//! Off Linux there is no Wayland window to attach to: `attach` reports "not ready" at once and the
//! compositor glass stays off, every item drawing its in-app fallback.

use iced::{window, Task};

/// Tells the caller at once that no compositor glass is available.
pub fn attach<Message: Send + 'static>(
    _id: window::Id,
    on_ready: impl Fn(bool) -> Message + Send + 'static,
) -> Task<Message> {
    Task::done(on_ready(false))
}
