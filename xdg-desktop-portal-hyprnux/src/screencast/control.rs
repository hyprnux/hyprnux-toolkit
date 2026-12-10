//! The relay's own interface on the session bus, for a picker and a
//! settings page. It does four things and nothing else:
//!
//! - say which apps are being asked right now, with the preference the relay
//!   holds for each, so the picker can preselect it,
//! - list the apps a preference is kept for,
//! - forget one app's preference,
//! - forget them all.
//!
//! It is not open to the whole session. For each call the relay asks the bus
//! who the caller is and serves only the user's own shell, Settings app and
//! picker launcher ([`crate::caller`]); anyone else gets `AccessDenied`. That
//! reduces who can reach the interface, it does not make a boundary (a
//! process of the same user can run the shell with a configuration of its
//! own), so what the interface offers is kept small: it never hands out a
//! capture, a token or restore data (the relay does not keep any on disk), and
//! it can only list and forget. What a caller gets at worst is a preselection
//! shown to the user, who still has to validate it in the picker.

use std::sync::Arc;

use zbus::message::Header;
use zbus::{interface, Connection};

use crate::caller;
use crate::relay::{sender_of, PendingRow, RelayError, RememberedRow, Shared};

pub struct Control {
    shared: Arc<Shared>,
}

impl Control {
    pub fn new(shared: Arc<Shared>) -> Self {
        Self { shared }
    }
}

/// Lets the caller of this message in, or `AccessDenied`.
async fn allow(header: &Header<'_>, connection: &Connection) -> Result<(), RelayError> {
    let sender = sender_of(header)?;
    caller::check(connection, &sender).await
}

#[interface(name = "org.freedesktop.impl.portal.desktop.hyprnux.ScreenCastRelay")]
impl Control {
    #[zbus(property(emits_changed_signal = "const"), name = "version")]
    fn version(&self) -> u32 {
        1
    }

    /// The apps whose screen-cast request may be showing a picker right now:
    /// `(app_id, readable name, icon, remember_allowed, preference kind,
    /// preference output, preference window class, preference readable name,
    /// preference date)`.
    ///
    /// The name and icon come from the app's desktop file when it has one
    /// (the name falls back to the app id, the icon to empty).
    /// `remember_allowed` is false for an app id the relay will never keep a
    /// preference for (empty or malformed). The preference is what the user
    /// chose last time with "remember" on: kind 1 (a monitor, `output` is its
    /// name) or 2 (a window, `class` is its class); kind 0 and empty texts
    /// when there is none, and the date is in unix seconds. A picker may
    /// preselect it and must still let the user choose. The relay never skips
    /// the picker for it, and the app is not told anything about it.
    async fn pending_requests(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<Vec<PendingRow>, RelayError> {
        allow(&header, connection).await?;
        Ok(self.shared.pending_requests())
    }

    /// The apps a preference is kept for: `(app_id, readable name, icon,
    /// kind, output, window class, readable target name, saved at)`, the date
    /// in unix seconds.
    async fn remembered_apps(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<Vec<RememberedRow>, RelayError> {
        allow(&header, connection).await?;
        Ok(self.shared.remembered_apps())
    }

    /// Forget the preference of one app (and its same-gesture memory). True
    /// when there was something to forget. This does not touch the portal
    /// frontend's own permission store: see `docs/screencast-relay.md`.
    async fn revoke(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
        app_id: &str,
    ) -> Result<bool, RelayError> {
        allow(&header, connection).await?;
        self.shared.revoke(app_id)
    }

    /// Forget every preference. The number of apps there were.
    async fn revoke_all(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<u32, RelayError> {
        allow(&header, connection).await?;
        self.shared.revoke_all()
    }
}
