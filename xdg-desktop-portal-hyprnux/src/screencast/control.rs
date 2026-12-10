//! The relay's own interface on the session bus, for a picker and a
//! settings page. It does four things and nothing else:
//!
//! - say which apps are being asked right now,
//! - list the apps a choice is remembered for,
//! - revoke one app's remembered choice,
//! - revoke them all.
//!
//! Any process of the user's session can call it, like any session D-Bus
//! service: it is not a boundary. It never hands out a capture, a token or
//! restore data, and it can only forget.

use std::sync::Arc;

use zbus::interface;

use crate::relay::{RelayError, Shared};

pub struct Control {
    shared: Arc<Shared>,
}

impl Control {
    pub fn new(shared: Arc<Shared>) -> Self {
        Self { shared }
    }
}

#[interface(name = "org.freedesktop.impl.portal.desktop.hyprnux.ScreenCastRelay")]
impl Control {
    #[zbus(property(emits_changed_signal = "const"), name = "version")]
    fn version(&self) -> u32 {
        1
    }

    /// The apps whose screen-cast request is waiting for an answer:
    /// `(app_id, readable name, icon, remember_allowed)`. The name and icon
    /// come from the app's desktop file when it has one (the name falls back
    /// to the app id, the icon to empty). `remember_allowed` is false for an
    /// app id the relay will never keep a choice for (empty or malformed).
    fn pending_requests(&self) -> Vec<(String, String, String, bool)> {
        self.shared.pending_requests()
    }

    /// The apps a choice is remembered for:
    /// `(app_id, readable name, icon, source type, target name, saved at)`,
    /// the date in unix seconds.
    fn remembered_apps(&self) -> Vec<(String, String, String, u32, String, i64)> {
        self.shared.remembered_apps()
    }

    /// Forget the remembered choice of one app (and its same-gesture memory).
    /// True when there was one.
    fn revoke(&self, app_id: &str) -> Result<bool, RelayError> {
        self.shared.revoke(app_id)
    }

    /// Forget every remembered choice. The number that were.
    fn revoke_all(&self) -> Result<u32, RelayError> {
        self.shared.revoke_all()
    }
}
