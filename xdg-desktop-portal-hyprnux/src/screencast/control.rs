//! The relay's own interface on the session bus, for a picker and a
//! settings page. It does five things and nothing else:
//!
//! - say which requests are being asked right now, each with a name of the
//!   relay's own and the preference the relay holds for its app, so the picker
//!   can preselect it,
//! - take what the user chose for "remember" in that picker, for one such
//!   request,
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
//! it can only list, forget, and say "remember or not" for a request that is
//! being asked. What a caller gets at worst is a preselection shown to the
//! user, who still has to validate it in the picker, and a false "remember:
//! yes", which writes a preference for the picker to preselect (the source the
//! user had picked, for an app id) and nothing else: the relay hands no app a
//! restore token whatever it is told. It never skips a picker and never
//! grants a capture by itself.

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
    /// 4: a preference can be a region of a screen or a workspace (kinds 3
    /// and 4 of the rows of `PendingRequests` and `RememberedApps`); the
    /// columns are the same. (3: `PendingRequests` rows also say the source
    /// types the app asked for and the phase of the request, after the
    /// request's id. 2: rows carry the request's id and `Answer` exists;
    /// version 1 had neither.)
    #[zbus(property(emits_changed_signal = "const"), name = "version")]
    fn version(&self) -> u32 {
        4
    }

    /// The requests that may be showing a picker right now, the oldest first:
    /// `(app_id, readable name, icon, remember_allowed, preference kind,
    /// preference output, preference window class, preference readable name,
    /// preference date, request, types, phase)`, signature
    /// `a(sssbusssxsuu)`.
    ///
    /// The name and icon come from the app's desktop file when it has one
    /// (the name falls back to the app id, the icon to empty).
    /// `remember_allowed` is false for an app id the relay will never keep a
    /// preference for (empty or malformed). The preference is what the user
    /// chose last time with "remember" on: kind 1 (a monitor, `output` is its
    /// name), 2 (a window, `class` is its class), 3 (a region of a screen,
    /// `output` is the screen and `class` holds its rectangle as
    /// `x,y,width,height`, four plain decimal numbers) or 4 (a workspace,
    /// whose name is the readable name; its id lasts for one picker request
    /// and is never kept); kind 0 and empty texts when there is none, and the
    /// date is in unix seconds. A picker may
    /// preselect it and must still let the user choose. The relay never skips
    /// the picker for it, and the app is not told anything about it.
    /// `request` is the relay's own opaque name for the request (never the
    /// path of its bus handle), unique over the life of the relay, to give to
    /// `Answer`. `types` is the mask of the portal's source types the app
    /// asked for (1 monitor, 2 window, 4 virtual; 1 too for an app that gave
    /// no `types`, the portal's default), 0 for a request whose `types` was
    /// not a mask (a 0, or unknown bits). `phase` is 0 for the request that is waiting for the user's
    /// choice (the backend's `SelectSources`, where xdph shows its picker), 1
    /// for a `Start` in progress and 2 for a `SelectSources` held back until
    /// the one before it has ended; no picker is for the last two. The relay
    /// hands the backend one `SelectSources` at a time, so at most one row has
    /// phase 0, and that row is the one a picker is for. A client that meets
    /// two rows of phase 0 (an older relay) cannot tell which one the backend
    /// serves and takes none.
    async fn pending_requests(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<Vec<PendingRow>, RelayError> {
        allow(&header, connection).await?;
        Ok(self.shared.pending_requests())
    }

    /// Say what the user chose for "remember" in the picker that answers the
    /// request `request` (an id from `PendingRequests`). Then it is this
    /// answer that decides: `true` keeps the chosen source as the app's
    /// preference when the `Start` succeeds, `false` erases the preference;
    /// the restore data the backend gives back serves the same gesture (a few
    /// seconds, in memory, towards the backend only) and says nothing about
    /// "remember". A request nobody answered keeps xdph's own rule (restore
    /// data with persistence means "remember"). Either way no app is handed a
    /// restore token: the answer only decides the preference.
    ///
    /// Taken for a request still in progress, once: an unknown or finished
    /// request gets `InvalidArgs`, a request (or another call of its session)
    /// already answered gets `Failed`, and nothing changes in either case.
    /// A cancelled or failed `Start` drops the answer.
    async fn answer(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
        request: &str,
        remember: bool,
    ) -> Result<(), RelayError> {
        allow(&header, connection).await?;
        self.shared.answer(request, remember)
    }

    /// The apps a preference is kept for: `(app_id, readable name, icon,
    /// kind, output, window class, readable target name, saved at)`, the date
    /// in unix seconds. The kinds and what the columns hold are those of the
    /// preference of `PendingRequests` (1 a monitor, 2 a window, 3 a region
    /// of a screen, 4 a workspace).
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
