#![forbid(unsafe_code)]
//! Off Linux there is no keyboard-shortcuts inhibitor to ask a compositor for: `attach` reports "not
//! ready" at once and `sync`/`forget` do nothing, so a recording shortcut field simply records.

use std::sync::atomic::{AtomicU64, Ordering};

use iced::window;
use iced::Task;

/// Reports "not ready" at once: no inhibitor is ever connected.
pub fn attach<Message: Send + 'static>(
    _id: window::Id,
    on_ready: impl Fn(bool) -> Message + Send + 'static,
) -> Task<Message> {
    Task::done(on_ready(false))
}

/// One shortcut field's identity, as on Linux.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct FieldId(u64);

impl FieldId {
    /// A fresh id, distinct from every other `FieldId` this process has handed out so far.
    pub(crate) fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// Nothing to inhibit.
pub(crate) fn sync(_field_id: FieldId, _recording: bool) {}

/// Nothing to stop.
pub(crate) fn forget(_field_id: FieldId) {}
