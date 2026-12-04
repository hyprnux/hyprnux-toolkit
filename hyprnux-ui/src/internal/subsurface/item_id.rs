//! [`ItemId`]: stable identity for one compositor "glass item" across
//! frames — see `registry.rs` for why the registry needs one at all (it
//! diffs "was this id drawn this frame?" the same way `iced`'s own
//! `widget::Tree` diffs by position, except a subsurface can't be identified
//! by tree position alone: it must survive being recreated at a new
//! `Element` position in the same `view()` call, e.g. a reordered list).

use std::borrow::Cow;

/// A glass item's key, unique among every glass item simultaneously mounted
/// on the window (see `registry.rs`'s single-window assumption).
/// `components::glass_item` builds one per widget instance (its label and
/// an `internal::glass_key::next` number); a `&'static str` still converts
/// for tests.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ItemId(Cow<'static, str>);

impl From<&'static str> for ItemId {
    fn from(key: &'static str) -> Self {
        Self(Cow::Borrowed(key))
    }
}

impl From<String> for ItemId {
    fn from(key: String) -> Self {
        Self(Cow::Owned(key))
    }
}

impl std::fmt::Display for ItemId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}
