//! The relay: `org.freedesktop.impl.portal.ScreenCast` on our own bus name,
//! forwarding to the real backend (xdph) and deciding, from [`crate::decision`],
//! when the choice the user made a moment ago may be replayed to it, and what
//! to remember of the choice for a picker to preselect next time.
//!
//! What goes over the bus, and who is who:
//!
//! - The portal frontend (`org.freedesktop.portal.Desktop`) calls
//!   `CreateSession`, `SelectSources` and `Start` on us, with the app id it
//!   found for the calling app. Only that name's owner is served.
//! - Each call carries a `handle` (Request) and the sessions a
//!   `session_handle` (Session), both object paths the frontend chose. We
//!   export a Request at the handle for the duration of the call and a
//!   Session at the session handle for the session's life, and use the same
//!   paths towards the backend (a different peer, so no clash). `Close` on
//!   either is forwarded to the backend; the backend's `Closed` on a session
//!   is re-emitted from ours (see [`closed_upstream`]).
//! - The backend's answers come back untouched, errors included (name and
//!   message), except that a `Start` answer never promises the app more
//!   persistence than the app asked for: restore data the app did not ask
//!   for is not handed on.
//! - The video never passes through here: the backend's `Start` returns
//!   PipeWire node ids and the app opens them itself.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use zbus::message::{Header, Message};
use zbus::names::ErrorName;
use zbus::zvariant::{ObjectPath, OwnedValue};
use zbus::{interface, Connection, DBusError};

use crate::decision::{is_trusted_app_id, Asked, Kept, Origin, Outcome, Verdict, Why};
use crate::desktop::Lookup;
use crate::store::Store;
use crate::wire;

/// One row of `PendingRequests`: the app id, its readable name and icon,
/// whether a preference may be kept for it, and the preference it has (kind
/// 0 and empty texts when none): kind, output, window class, readable name,
/// date in unix seconds.
pub type PendingRow = (
    String,
    String,
    String,
    bool,
    u32,
    String,
    String,
    String,
    i64,
);
/// One row of `RememberedApps`: app id, readable name, icon, kind, output,
/// window class, readable target name, date in unix seconds.
pub type RememberedRow = (String, String, String, u32, String, String, String, i64);

/// Whether the debugging mode is on (`HYPRNUX_SCREENCAST_DEBUG` set to
/// something other than empty or `0`). Only then does the relay log an app id.
pub fn debug_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var_os("HYPRNUX_SCREENCAST_DEBUG").is_some_and(|v| !v.is_empty() && v != "0")
    })
}

pub const BUS_NAME: &str = "org.freedesktop.impl.portal.desktop.hyprnux.ScreenCast";
pub const OBJECT_PATH: &str = "/org/freedesktop/portal/desktop";
/// The real backend, called with the same paths and arguments.
pub const UPSTREAM: &str = "org.freedesktop.impl.portal.desktop.hyprland";
/// The only caller served.
pub const FRONTEND: &str = "org.freedesktop.portal.Desktop";
pub const SESSION_INTERFACE: &str = "org.freedesktop.impl.portal.Session";
const SCREENCAST_INTERFACE: &str = "org.freedesktop.impl.portal.ScreenCast";
const PROPERTIES_INTERFACE: &str = "org.freedesktop.DBus.Properties";
const REQUEST_PREFIX: &str = "/org/freedesktop/portal/desktop/request/";
const SESSION_PREFIX: &str = "/org/freedesktop/portal/desktop/session/";
/// The impl interface version the relay speaks; never advertised higher.
pub const IMPL_VERSION: u32 = 6;
const MAX_SESSIONS: usize = 256;
const MAX_PENDING: usize = 64;

type Reply = (u32, HashMap<String, OwnedValue>);

/// An error to hand back on the bus: the backend's own, name and message
/// untouched, or one of ours.
#[derive(Debug)]
pub struct RelayError {
    name: String,
    description: Option<String>,
    /// The backend did not answer at all (gone, too slow, a broken
    /// connection), as opposed to answering "no".
    no_answer: bool,
}

impl RelayError {
    fn local(name: &str, description: impl Into<String>) -> Self {
        Self {
            name: format!("org.freedesktop.DBus.Error.{name}"),
            description: Some(description.into()),
            no_answer: false,
        }
    }

    pub(crate) fn access_denied(description: impl Into<String>) -> Self {
        Self::local("AccessDenied", description)
    }

    fn invalid_args(description: impl Into<String>) -> Self {
        Self::local("InvalidArgs", description)
    }

    fn failed(description: impl Into<String>) -> Self {
        Self::local("Failed", description)
    }

    /// The error of a call to the backend, passed on as it is: the backend's
    /// own error name and message, or `Failed` for a transport problem.
    fn from_zbus(error: zbus::Error) -> Self {
        match error {
            zbus::Error::MethodError(name, description, _) => Self {
                no_answer: crate::decision::is_no_answer(name.as_str()),
                name: name.to_string(),
                description,
            },
            other => Self {
                no_answer: true,
                ..Self::failed(format!("the backend did not answer: {other}"))
            },
        }
    }

    pub fn is_no_answer(&self) -> bool {
        self.no_answer
    }
}

impl DBusError for RelayError {
    fn create_reply(&self, call: &Header<'_>) -> zbus::Result<Message> {
        let builder = Message::error(call, self.name())?;
        match &self.description {
            Some(description) => builder.build(&(description.as_str(),)),
            None => builder.build(&()),
        }
    }

    fn name(&self) -> ErrorName<'_> {
        ErrorName::try_from(self.name.as_str()).unwrap_or_else(|_| {
            ErrorName::from_static_str_unchecked("org.freedesktop.DBus.Error.Failed")
        })
    }

    fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }
}

#[derive(Clone, Debug)]
struct SessionRec {
    /// The frontend's connection that created it: the only one that may
    /// close it.
    owner: String,
    app_id: String,
    asked: Asked,
    persist_asked: u32,
    origin: Origin,
}

#[derive(Debug)]
struct Pending {
    app_id: String,
}

#[derive(Default)]
struct State {
    kept: Kept,
    sessions: HashMap<String, SessionRec>,
    pending: HashMap<String, Pending>,
}

/// Everything the interface objects and the signal thread share.
pub struct Shared {
    state: Mutex<State>,
    /// Held while the remembered list is snapshotted and written, so the
    /// last write is always the newest snapshot.
    save_lock: Mutex<()>,
    store: Option<Store>,
    desktop: Lookup,
    connection: OnceLock<Connection>,
}

/// One line per replay. The app id is in it only in debugging mode: the id of
/// a host app is whatever its caller made it, and the journal is not a place
/// to list what each app shared.
fn log_replay(app_id: &str) {
    if debug_enabled() {
        eprintln!(
            "xdg-desktop-portal-hyprnux-screencast: replaying the same gesture's choice of {app_id}"
        );
    } else {
        eprintln!("xdg-desktop-portal-hyprnux-screencast: replaying the same gesture's choice");
    }
}

fn wall_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl Shared {
    pub fn new(store: Option<Store>, desktop: Lookup) -> Arc<Self> {
        let preferences = store.as_ref().map(Store::load).unwrap_or_default();
        Arc::new(Self {
            state: Mutex::new(State {
                kept: Kept::from_preferences(preferences),
                ..State::default()
            }),
            save_lock: Mutex::new(()),
            store,
            desktop,
            connection: OnceLock::new(),
        })
    }

    pub fn set_connection(&self, connection: Connection) {
        let _ = self.connection.set(connection);
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn persist(&self) -> std::io::Result<()> {
        let Some(store) = &self.store else {
            return Ok(());
        };
        let _write = self.save_lock.lock().unwrap_or_else(|p| p.into_inner());
        let entries = self.state().kept.preferences().to_vec();
        store.save(&entries)
    }

    fn persist_logged(&self) {
        if let Err(e) = self.persist() {
            eprintln!("xdg-desktop-portal-hyprnux-screencast: cannot write the preferences: {e}");
        }
    }

    // -- sessions --

    fn open_session(&self, path: &str, rec: SessionRec) -> Result<(), RelayError> {
        let mut state = self.state();
        if state.sessions.len() >= MAX_SESSIONS {
            return Err(RelayError::local(
                "LimitsExceeded",
                "too many open sessions",
            ));
        }
        if state.sessions.contains_key(path) {
            return Err(RelayError::invalid_args("the session already exists"));
        }
        state.sessions.insert(path.to_string(), rec);
        Ok(())
    }

    /// The record of an open session, for a caller that must be its owner.
    fn session_of(&self, path: &str, sender: &str) -> Result<SessionRec, RelayError> {
        match self.state().sessions.get(path) {
            Some(rec) if rec.owner == sender => Ok(rec.clone()),
            Some(_) => Err(RelayError::access_denied("not your session")),
            None => Err(RelayError::invalid_args("no such session")),
        }
    }

    fn drop_session(&self, path: &str) -> Option<SessionRec> {
        self.state().sessions.remove(path)
    }

    // -- the decision --

    /// What to send the backend for a `SelectSources`: the options as they
    /// are, or with the same gesture's choice replayed in them. Notes what
    /// was decided on the session, for the `Start` that follows, and says how
    /// the request is served.
    fn plan_select(
        &self,
        session_path: &str,
        app_id: &str,
        mut options: HashMap<String, OwnedValue>,
    ) -> (HashMap<String, OwnedValue>, Origin) {
        let asked = wire::asked_from(&options);
        let persist_asked = wire::persist_mode_from(&options);
        let brings = options.contains_key("restore_data");
        let verdict = self
            .state()
            .kept
            .decide(app_id, asked, brings, Instant::now());
        let origin = match verdict {
            Verdict::Ask(Why::AppBringsRestore) => Origin::AppRestore,
            Verdict::Ask(_) => Origin::Fresh,
            Verdict::Replay { restore } => match wire::restore_to_value(&restore) {
                Some(value) => {
                    log_replay(app_id);
                    options.insert("restore_data".to_string(), value);
                    options.insert("persist_mode".to_string(), OwnedValue::from(2u32));
                    Origin::Replay
                }
                None => {
                    // The held data does not read back: forget it, ask.
                    eprintln!(
                        "xdg-desktop-portal-hyprnux-screencast: unreadable held choice, forgetting it"
                    );
                    if self.state().kept.revoke(app_id) {
                        self.persist_logged();
                    }
                    Origin::Fresh
                }
            },
        };
        if let Some(rec) = self.state().sessions.get_mut(session_path) {
            rec.asked = asked;
            rec.persist_asked = persist_asked;
            rec.origin = origin;
        }
        (options, origin)
    }

    /// Learn from a `Start`'s end, and shape the answer the frontend gets: it
    /// never promises the app more persistence than the app asked for, so
    /// restore data (or a higher mode) the app did not ask for is not handed
    /// on.
    fn finish_start(
        &self,
        session_path: &str,
        result: Result<Reply, RelayError>,
    ) -> Result<Reply, RelayError> {
        let Some(rec) = self.state().sessions.get(session_path).cloned() else {
            return result;
        };
        let outcome = match &result {
            Ok((response, results)) => wire::outcome(*response, results, rec.asked),
            Err(e) if e.is_no_answer() => Outcome::NoAnswer,
            Err(_) => Outcome::Refused,
        };
        let changed = self.state().kept.record(
            &rec.app_id,
            rec.origin,
            outcome,
            Instant::now(),
            wall_seconds(),
        );
        if changed {
            self.persist_logged();
        }
        result.map(|(response, mut results)| {
            cap_persistence(&mut results, rec.persist_asked);
            (response, results)
        })
    }

    // -- requests waiting for the user --

    /// Note that the call at `handle` may be showing a picker for `app_id`.
    /// A replayed request shows none: callers do not register it.
    fn add_pending(&self, handle: &str, app_id: &str) -> Result<(), RelayError> {
        let mut state = self.state();
        if state.pending.len() >= MAX_PENDING {
            return Err(RelayError::local("LimitsExceeded", "too many requests"));
        }
        state.pending.insert(
            handle.to_string(),
            Pending {
                app_id: app_id.to_string(),
            },
        );
        Ok(())
    }

    fn remove_pending(&self, handle: &str) {
        self.state().pending.remove(handle);
    }

    // -- the control interface --

    /// The readable name and icon of an app: its desktop file's, else the id
    /// itself and no icon.
    fn describe(&self, app_id: &str) -> (String, String) {
        let found = self.desktop.find(app_id).unwrap_or_default();
        let name = if found.name.is_empty() {
            app_id.to_string()
        } else {
            found.name
        };
        (name, found.icon)
    }

    pub fn pending_requests(&self) -> Vec<PendingRow> {
        let state = self.state();
        let mut apps: Vec<String> = state.pending.values().map(|p| p.app_id.clone()).collect();
        apps.sort();
        apps.dedup();
        let rows: Vec<_> = apps
            .into_iter()
            .map(|app_id| {
                let preference = state.kept.preference(&app_id).cloned();
                (app_id, preference)
            })
            .collect();
        drop(state);
        rows.into_iter()
            .map(|(app_id, preference)| {
                let (name, icon) = self.describe(&app_id);
                let remember_allowed = is_trusted_app_id(&app_id);
                let (kind, output, class, target_name, saved_at) = match preference {
                    Some(p) => (
                        p.target.kind,
                        p.target.output,
                        p.target.class,
                        p.target.name,
                        i64::try_from(p.saved_at).unwrap_or(i64::MAX),
                    ),
                    None => (0, String::new(), String::new(), String::new(), 0),
                };
                (
                    app_id,
                    name,
                    icon,
                    remember_allowed,
                    kind,
                    output,
                    class,
                    target_name,
                    saved_at,
                )
            })
            .collect()
    }

    pub fn remembered_apps(&self) -> Vec<RememberedRow> {
        let mut entries = self.state().kept.preferences().to_vec();
        entries.sort_by(|a, b| a.app_id.cmp(&b.app_id));
        entries
            .into_iter()
            .map(|e| {
                let (name, icon) = self.describe(&e.app_id);
                (
                    e.app_id,
                    name,
                    icon,
                    e.target.kind,
                    e.target.output,
                    e.target.class,
                    e.target.name,
                    i64::try_from(e.saved_at).unwrap_or(i64::MAX),
                )
            })
            .collect()
    }

    pub fn revoke(&self, app_id: &str) -> Result<bool, RelayError> {
        let removed = self.state().kept.revoke(app_id);
        if removed {
            self.persist().map_err(|e| {
                RelayError::failed(format!("revoked, but the file was not updated: {e}"))
            })?;
        }
        Ok(removed)
    }

    pub fn revoke_all(&self) -> Result<u32, RelayError> {
        let count = self.state().kept.revoke_all();
        if count > 0 {
            self.persist().map_err(|e| {
                RelayError::failed(format!("revoked, but the file was not updated: {e}"))
            })?;
        }
        Ok(u32::try_from(count).unwrap_or(u32::MAX))
    }

    // -- the backend --

    async fn upstream_property(&self, name: &str) -> zbus::fdo::Result<u32> {
        let connection = self
            .connection
            .get()
            .ok_or_else(|| zbus::fdo::Error::Failed("the relay is not ready".to_string()))?;
        let reply = connection
            .call_method(
                Some(UPSTREAM),
                OBJECT_PATH,
                Some(PROPERTIES_INTERFACE),
                "Get",
                &(SCREENCAST_INTERFACE, name),
            )
            .await
            .map_err(|e| zbus::fdo::Error::Failed(format!("the backend did not answer: {e}")))?;
        let value: OwnedValue = reply
            .body()
            .deserialize()
            .map_err(|e| zbus::fdo::Error::Failed(format!("unreadable property: {e}")))?;
        u32::try_from(value)
            .map_err(|e| zbus::fdo::Error::Failed(format!("unexpected property type: {e}")))
    }
}

/// A `Start` answer must not promise the app more than it asked. The backend
/// hands back restore data whenever the user ticked "remember" (xdph ignores
/// the `persist_mode` it is sent), and a replay raises `persist_mode` to 2
/// towards the backend: the answer is brought back down to what the app
/// asked, and without any persistence asked the restore data is not handed
/// on at all. The relay itself has read it from the raw answer by then.
fn cap_persistence(results: &mut HashMap<String, OwnedValue>, asked_mode: u32) {
    if asked_mode == 0 {
        results.remove("restore_data");
        results.remove("persist_mode");
        return;
    }
    if let Some(mode) = results.get("persist_mode").and_then(|v| wire::as_u32(v)) {
        if mode > asked_mode {
            results.insert("persist_mode".to_string(), OwnedValue::from(asked_mode));
        }
    }
}

pub(crate) fn sender_of(header: &Header<'_>) -> Result<String, RelayError> {
    header
        .sender()
        .map(|s| s.to_string())
        .ok_or_else(|| RelayError::access_denied("no sender"))
}

/// Only the portal frontend's connection is served. (Any process of the
/// session could otherwise call us with an app id of its choosing.)
async fn check_frontend(connection: &Connection, sender: &str) -> Result<(), RelayError> {
    let owner = connection
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "GetNameOwner",
            &(FRONTEND,),
        )
        .await
        .ok()
        .and_then(|reply| reply.body().deserialize::<String>().ok());
    if owner.as_deref() == Some(sender) {
        Ok(())
    } else {
        Err(RelayError::access_denied(
            "only the portal frontend may call this",
        ))
    }
}

fn check_path(path: &ObjectPath<'_>, prefix: &str) -> Result<(), RelayError> {
    if path.as_str().starts_with(prefix) && path.as_str().len() > prefix.len() {
        Ok(())
    } else {
        Err(RelayError::invalid_args(format!(
            "the object path must be under {prefix}"
        )))
    }
}

fn reply_of(result: zbus::Result<Message>) -> Result<Reply, RelayError> {
    let message = result.map_err(RelayError::from_zbus)?;
    message.body().deserialize::<Reply>().map_err(|e| {
        RelayError::failed(format!(
            "the backend did not answer: unreadable reply ({e})"
        ))
    })
}

async fn export_request(
    connection: &Connection,
    handle: &str,
    owner: &str,
) -> Result<(), RelayError> {
    let fresh = connection
        .object_server()
        .at(
            handle,
            RequestObj {
                owner: owner.to_string(),
                handle: handle.to_string(),
            },
        )
        .await
        .map_err(RelayError::from_zbus)?;
    if fresh {
        Ok(())
    } else {
        Err(RelayError::invalid_args("the request path is in use"))
    }
}

async fn unexport_request(connection: &Connection, handle: &str) {
    let _ = connection
        .object_server()
        .remove::<RequestObj, _>(handle)
        .await;
}

/// The ScreenCast impl interface.
pub struct ScreenCastRelay {
    shared: Arc<Shared>,
}

impl ScreenCastRelay {
    pub fn new(shared: Arc<Shared>) -> Self {
        Self { shared }
    }
}

#[interface(name = "org.freedesktop.impl.portal.ScreenCast")]
impl ScreenCastRelay {
    #[zbus(
        property(emits_changed_signal = "const"),
        name = "AvailableSourceTypes"
    )]
    async fn available_source_types(&self) -> zbus::fdo::Result<u32> {
        self.shared.upstream_property("AvailableSourceTypes").await
    }

    #[zbus(
        property(emits_changed_signal = "const"),
        name = "AvailableCursorModes"
    )]
    async fn available_cursor_modes(&self) -> zbus::fdo::Result<u32> {
        self.shared.upstream_property("AvailableCursorModes").await
    }

    #[zbus(property(emits_changed_signal = "const"), name = "version")]
    async fn version(&self) -> zbus::fdo::Result<u32> {
        Ok(self
            .shared
            .upstream_property("version")
            .await?
            .min(IMPL_VERSION))
    }

    async fn create_session(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
        handle: ObjectPath<'_>,
        session_handle: ObjectPath<'_>,
        app_id: &str,
        options: HashMap<String, OwnedValue>,
    ) -> Result<Reply, RelayError> {
        let sender = sender_of(&header)?;
        check_frontend(connection, &sender).await?;
        check_path(&handle, REQUEST_PREFIX)?;
        check_path(&session_handle, SESSION_PREFIX)?;
        let session_path = session_handle.as_str();
        self.shared.open_session(
            session_path,
            SessionRec {
                owner: sender.clone(),
                app_id: app_id.to_string(),
                asked: Asked::INVALID,
                persist_asked: 0,
                origin: Origin::Fresh,
            },
        )?;
        if let Err(e) = export_request(connection, handle.as_str(), &sender).await {
            self.shared.drop_session(session_path);
            return Err(e);
        }
        let result = reply_of(
            connection
                .call_method(
                    Some(UPSTREAM),
                    OBJECT_PATH,
                    Some(SCREENCAST_INTERFACE),
                    "CreateSession",
                    &(&handle, &session_handle, app_id, &options),
                )
                .await,
        );
        unexport_request(connection, handle.as_str()).await;
        match &result {
            Ok((0, _)) => {
                let exported = connection
                    .object_server()
                    .at(
                        session_path,
                        SessionObj {
                            owner: sender,
                            shared: self.shared.clone(),
                            path: session_path.to_string(),
                        },
                    )
                    .await;
                if !matches!(exported, Ok(true)) {
                    self.shared.drop_session(session_path);
                    close_upstream_session(connection, session_path).await;
                    return Err(RelayError::failed("cannot export the session"));
                }
            }
            _ => {
                self.shared.drop_session(session_path);
            }
        }
        result
    }

    async fn select_sources(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
        handle: ObjectPath<'_>,
        session_handle: ObjectPath<'_>,
        app_id: &str,
        options: HashMap<String, OwnedValue>,
    ) -> Result<Reply, RelayError> {
        let sender = sender_of(&header)?;
        check_frontend(connection, &sender).await?;
        check_path(&handle, REQUEST_PREFIX)?;
        check_path(&session_handle, SESSION_PREFIX)?;
        let rec = self.shared.session_of(session_handle.as_str(), &sender)?;
        if rec.app_id != app_id {
            return Err(RelayError::invalid_args(
                "the app id differs from the session's",
            ));
        }
        let (options, origin) = self
            .shared
            .plan_select(session_handle.as_str(), app_id, options);
        // A picker may show while the backend answers this call (xdph asks
        // here, at `SelectSources`), unless the choice is replayed.
        let waiting = origin != Origin::Replay;
        if waiting {
            self.shared.add_pending(handle.as_str(), app_id)?;
        }
        let result = match export_request(connection, handle.as_str(), &sender).await {
            Err(e) => Err(e),
            Ok(()) => {
                let answer = reply_of(
                    connection
                        .call_method(
                            Some(UPSTREAM),
                            OBJECT_PATH,
                            Some(SCREENCAST_INTERFACE),
                            "SelectSources",
                            &(&handle, &session_handle, app_id, &options),
                        )
                        .await,
                );
                unexport_request(connection, handle.as_str()).await;
                answer
            }
        };
        if waiting {
            self.shared.remove_pending(handle.as_str());
        }
        result
    }

    async fn start(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
        handle: ObjectPath<'_>,
        session_handle: ObjectPath<'_>,
        app_id: &str,
        parent_window: &str,
        options: HashMap<String, OwnedValue>,
    ) -> Result<Reply, RelayError> {
        let sender = sender_of(&header)?;
        check_frontend(connection, &sender).await?;
        check_path(&handle, REQUEST_PREFIX)?;
        check_path(&session_handle, SESSION_PREFIX)?;
        let rec = self.shared.session_of(session_handle.as_str(), &sender)?;
        if rec.app_id != app_id {
            return Err(RelayError::invalid_args(
                "the app id differs from the session's",
            ));
        }
        let waiting = rec.origin != Origin::Replay;
        if waiting {
            self.shared.add_pending(handle.as_str(), app_id)?;
        }
        let result = match export_request(connection, handle.as_str(), &sender).await {
            Err(e) => Err(e),
            Ok(()) => {
                let answer = reply_of(
                    connection
                        .call_method(
                            Some(UPSTREAM),
                            OBJECT_PATH,
                            Some(SCREENCAST_INTERFACE),
                            "Start",
                            &(&handle, &session_handle, app_id, parent_window, &options),
                        )
                        .await,
                );
                unexport_request(connection, handle.as_str()).await;
                answer
            }
        };
        if waiting {
            self.shared.remove_pending(handle.as_str());
        }
        self.shared.finish_start(session_handle.as_str(), result)
    }
}

/// `org.freedesktop.impl.portal.Request`, exported at the handle of a call in
/// flight. `Close` cancels it: forwarded to the backend, which answers the
/// pending call with "cancelled".
pub struct RequestObj {
    owner: String,
    handle: String,
}

#[interface(name = "org.freedesktop.impl.portal.Request")]
impl RequestObj {
    async fn close(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<(), RelayError> {
        if sender_of(&header)? != self.owner {
            return Err(RelayError::access_denied("not your request"));
        }
        let _ = connection
            .call_method(
                Some(UPSTREAM),
                self.handle.as_str(),
                Some("org.freedesktop.impl.portal.Request"),
                "Close",
                &(),
            )
            .await;
        Ok(())
    }
}

async fn close_upstream_session(connection: &Connection, path: &str) {
    let _ = connection
        .call_method(Some(UPSTREAM), path, Some(SESSION_INTERFACE), "Close", &())
        .await;
}

/// `org.freedesktop.impl.portal.Session`, exported at the session handle.
pub struct SessionObj {
    owner: String,
    shared: Arc<Shared>,
    path: String,
}

#[interface(name = "org.freedesktop.impl.portal.Session")]
impl SessionObj {
    #[zbus(property(emits_changed_signal = "const"), name = "version")]
    fn version(&self) -> u32 {
        1
    }

    async fn close(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<(), RelayError> {
        if sender_of(&header)? != self.owner {
            return Err(RelayError::access_denied("not your session"));
        }
        self.shared.drop_session(&self.path);
        close_upstream_session(connection, &self.path).await;
        let _ = connection
            .object_server()
            .remove::<SessionObj, _>(self.path.as_str())
            .await;
        Ok(())
    }

    /// Declared so the introspection data lists it; emitted by
    /// [`closed_upstream`], from the blocking side, when the backend closes
    /// the session by itself.
    #[allow(dead_code)]
    #[zbus(signal)]
    async fn closed(emitter: &zbus::object_server::SignalEmitter<'_>) -> zbus::Result<()>;
}

/// The backend closed a session by itself (a monitor went away, say): tell
/// the frontend from our own session object, and drop it. `true` when the
/// session was one of ours.
pub fn closed_upstream(
    shared: &Shared,
    connection: &zbus::blocking::Connection,
    path: &str,
) -> bool {
    if shared.drop_session(path).is_none() {
        return false;
    }
    let _ = connection.emit_signal(None::<&str>, path, SESSION_INTERFACE, "Closed", &());
    let _ = connection.object_server().remove::<SessionObj, _>(path);
    true
}

/// The unique name that currently owns the backend's well-known name.
pub fn upstream_owner(connection: &zbus::blocking::Connection) -> Option<String> {
    connection
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "GetNameOwner",
            &(UPSTREAM,),
        )
        .ok()?
        .body()
        .deserialize::<String>()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decision::{Grant, Persist, Restore, Target, SOURCE_MONITOR, SOURCE_WINDOW};

    fn results_with(mode: Option<u32>, restore: bool) -> HashMap<String, OwnedValue> {
        let mut map = HashMap::new();
        if let Some(mode) = mode {
            map.insert("persist_mode".to_string(), OwnedValue::from(mode));
        }
        if restore {
            map.insert("restore_data".to_string(), OwnedValue::from(1u32));
        }
        map
    }

    fn granted(kind: u32, output: &str, class: &str, persist: Persist) -> Outcome {
        let name = if output.is_empty() { class } else { output };
        Outcome::Granted(Some((
            Grant {
                asked: Asked {
                    types: SOURCE_MONITOR | SOURCE_WINDOW,
                    multiple: false,
                },
                target: Target {
                    kind,
                    output: output.to_string(),
                    class: class.to_string(),
                    name: name.to_string(),
                },
                restore: Restore {
                    provider: "hyprland".to_string(),
                    version: 3,
                    data: vec![1, 2, 3],
                },
            },
            persist,
        )))
    }

    fn shared() -> Arc<Shared> {
        Shared::new(None, Lookup::with_dirs(vec![]))
    }

    #[test]
    fn a_pending_request_carries_the_preference_of_its_app() {
        let shared = shared();
        shared.add_pending("/r/1", "org.example.Rec").unwrap();
        shared.add_pending("/r/2", "org.example.Other").unwrap();
        shared.add_pending("/r/3", "").unwrap();
        // Nothing kept yet: kind 0, empty texts, no date.
        let rows = shared.pending_requests();
        assert_eq!(rows.len(), 3);
        for row in &rows {
            assert_eq!(
                (row.4, row.5.as_str(), row.6.as_str(), row.8),
                (0, "", "", 0)
            );
        }
        // An id the relay never keeps anything for says so.
        assert!(!rows.iter().find(|r| r.0.is_empty()).unwrap().3);
        assert!(rows.iter().find(|r| r.0 == "org.example.Rec").unwrap().3);
        // The user shares a window with "remember" on: the next request of
        // that app, and only that app, shows the preference.
        shared.state().kept.record(
            "org.example.Rec",
            Origin::Fresh,
            granted(SOURCE_WINDOW, "", "firefox", Persist::Always),
            Instant::now(),
            1_700_000_000,
        );
        let rows = shared.pending_requests();
        let rec = rows.iter().find(|r| r.0 == "org.example.Rec").unwrap();
        assert_eq!(
            (rec.4, rec.5.as_str(), rec.6.as_str(), rec.7.as_str(), rec.8),
            (SOURCE_WINDOW, "", "firefox", "firefox", 1_700_000_000)
        );
        let other = rows.iter().find(|r| r.0 == "org.example.Other").unwrap();
        assert_eq!(other.4, 0);
        // Answered requests leave the list.
        shared.remove_pending("/r/1");
        shared.remove_pending("/r/2");
        shared.remove_pending("/r/3");
        assert!(shared.pending_requests().is_empty());
    }

    #[test]
    fn the_list_of_pending_requests_is_bounded() {
        let shared = shared();
        for i in 0..MAX_PENDING {
            shared.add_pending(&format!("/r/{i}"), "a.b").unwrap();
        }
        let error = shared.add_pending("/r/more", "a.b").unwrap_err();
        assert_eq!(error.name, "org.freedesktop.DBus.Error.LimitsExceeded");
        shared.remove_pending("/r/0");
        assert!(shared.add_pending("/r/more", "a.b").is_ok());
    }

    #[test]
    fn a_host_app_is_asked_again_outside_the_gesture_and_keeps_only_a_preference() {
        let shared = shared();
        let app = "org.example.Rec";
        // The user picked a monitor and ticked "remember".
        shared.state().kept.record(
            app,
            Origin::Fresh,
            granted(SOURCE_MONITOR, "DP-2", "", Persist::Always),
            Instant::now(),
            10,
        );
        let rows = shared.remembered_apps();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            (rows[0].0.as_str(), rows[0].3, rows[0].4.as_str(), rows[0].7),
            (app, SOURCE_MONITOR, "DP-2", 10)
        );
        // A request well after the window: the picker shows, nothing replays.
        let later = Instant::now() + std::time::Duration::from_secs(60);
        let asked = Asked {
            types: SOURCE_MONITOR | SOURCE_WINDOW,
            multiple: false,
        };
        assert_eq!(
            shared.state().kept.decide(app, asked, false, later),
            Verdict::Ask(Why::TooOld)
        );
        // Revoking forgets it.
        assert!(shared.revoke(app).unwrap());
        assert!(shared.remembered_apps().is_empty());
        assert!(!shared.revoke(app).unwrap());
    }

    #[test]
    fn a_start_answer_never_promises_more_persistence_than_the_app_asked() {
        // The app asked nothing: no persistence and no restore data at all.
        let mut r = results_with(Some(2), true);
        cap_persistence(&mut r, 0);
        assert!(!r.contains_key("restore_data") && !r.contains_key("persist_mode"));
        // Transient asked, permanent given: brought down to transient.
        let mut r = results_with(Some(2), true);
        cap_persistence(&mut r, 1);
        assert_eq!(wire::as_u32(&r["persist_mode"]), Some(1));
        assert!(r.contains_key("restore_data"));
        // Permanent asked, permanent given: untouched.
        let mut r = results_with(Some(2), true);
        cap_persistence(&mut r, 2);
        assert_eq!(wire::as_u32(&r["persist_mode"]), Some(2));
        // Nothing said by the backend: nothing invented.
        let mut r = results_with(None, true);
        cap_persistence(&mut r, 1);
        assert!(!r.contains_key("persist_mode"));
    }

    #[test]
    fn errors_keep_the_backends_name_and_tell_no_answer_apart() {
        let method_error = |name: &str, description: Option<&str>| {
            let call = Message::method_call("/", "Ping")
                .unwrap()
                .build(&())
                .unwrap();
            RelayError::from_zbus(zbus::Error::MethodError(
                zbus::names::OwnedErrorName::try_from(name).unwrap(),
                description.map(str::to_string),
                call,
            ))
        };
        let refused = method_error("org.freedesktop.DBus.Error.AccessDenied", Some("no"));
        assert!(!refused.is_no_answer());
        // The backend's own error name and message go back untouched.
        assert_eq!(refused.name, "org.freedesktop.DBus.Error.AccessDenied");
        assert_eq!(refused.description.as_deref(), Some("no"));
        let custom = method_error("org.freedesktop.portal.Error.Failed", None);
        assert_eq!(custom.name, "org.freedesktop.portal.Error.Failed");
        assert!(!custom.is_no_answer());
        let gone = method_error("org.freedesktop.DBus.Error.ServiceUnknown", None);
        assert!(gone.is_no_answer());
        let transport = RelayError::from_zbus(zbus::Error::InputOutput(
            std::io::Error::from(std::io::ErrorKind::BrokenPipe).into(),
        ));
        assert!(transport.is_no_answer());
        assert!(!RelayError::access_denied("x").is_no_answer());
        assert!(!RelayError::failed("x").is_no_answer());
    }

    #[test]
    fn only_the_portal_object_paths_are_taken() {
        let ok = ObjectPath::try_from("/org/freedesktop/portal/desktop/request/1_2/abc").unwrap();
        assert!(check_path(&ok, REQUEST_PREFIX).is_ok());
        assert!(check_path(&ok, SESSION_PREFIX).is_err());
        for bad in [
            "/org/freedesktop/portal/desktop",
            "/org/freedesktop/portal/desktop/request",
            "/org/freedesktop/portal/desktop/session",
            "/org/freedesktop/portal/desktopx/request/a",
            "/",
        ] {
            let path = ObjectPath::try_from(bad).unwrap();
            assert!(check_path(&path, REQUEST_PREFIX).is_err(), "{bad}");
            assert!(check_path(&path, SESSION_PREFIX).is_err(), "{bad}");
        }
    }
}
