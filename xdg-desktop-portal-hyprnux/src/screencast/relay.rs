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
//!   message), with two exceptions that are one rule: the relay never hands
//!   an app a restore token, since the app id is forgeable. A `Start` answer
//!   carries no restore data and `persist_mode` 0 ([`withhold_token`]), the
//!   answers to `CreateSession` and `SelectSources` carry neither
//!   ([`without_token`]), and restore data the app brings in `SelectSources`
//!   is dropped before the backend sees it, so the picker shows.
//! - A session belongs to the frontend connection that created it. When that
//!   connection goes (or the frontend's name leaves it), the relay forgets its
//!   sessions, the requests in progress and the same-gesture memory of their
//!   apps, and tells the backend ([`drop_frontend`]).
//! - The video never passes through here: the backend's `Start` returns
//!   PipeWire node ids and the app opens them itself.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::task::{Context, Poll, Waker};
use std::thread;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use zbus::message::{Header, Message};
use zbus::names::ErrorName;
use zbus::zvariant::{ObjectPath, OwnedValue};
use zbus::{interface, Connection, DBusError};

use crate::decision::{
    is_trusted_app_id, Asked, Kept, Origin, Outcome, Verdict, GESTURE_WINDOW, MAX_APP_ID_LEN,
};
use crate::desktop::Lookup;
use crate::store::Store;
use crate::wire;

/// One row of `PendingRequests`: the app id, its readable name and icon,
/// whether a preference may be kept for it, the preference it has (kind 0 and
/// empty texts when none: kind, output, window class, readable name, date in
/// unix seconds; kind 1 a monitor, 2 a window, 3 a region, whose rectangle
/// `x,y,width,height` is in the window class column, 4 a workspace, whose
/// name is the readable name), the request's id (the relay's own opaque name for it, to
/// give back to `Answer`), the source types the app asked for (a mask of the
/// portal's source types: 1 monitor, 2 window, 4 virtual; 1 when the app gave
/// none; 0 when its `types` is not a mask) and the phase the request is in ([`Phase::code`]).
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
    String,
    u32,
    u32,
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
    origin: Origin,
    /// What a picker of ours said the user chose for "remember", through
    /// `Answer`, for the `Start` that ends this exchange. Taken once, dropped
    /// when the call it was given for fails, is cancelled or ends.
    answer: Option<bool>,
    /// When the backend granted the last `SelectSources`: the moment the user
    /// chose. The same-gesture window counts from here, not from the end of
    /// `Start`, which may come long after (a slow `Start` must not give the
    /// choice more time). `None` until a `SelectSources` was granted, and
    /// again after one that was not.
    chosen_at: Option<Instant>,
}

impl SessionRec {
    fn new(owner: String, app_id: String) -> Self {
        Self {
            owner,
            app_id,
            asked: Asked::INVALID,
            origin: Origin::Fresh,
            answer: None,
            chosen_at: None,
        }
    }
}

/// Which call of a request in progress the relay is forwarding, so that a
/// picker can tell the one that is waiting for the user's choice from the
/// others.
///
/// The relay hands the backend one `SelectSources` at a time, whatever the
/// request (a picker is bound to the request in its [`Phase::Choice`], and a
/// launcher has no way to tell which request the backend is serving but that
/// one): a request whose turn has not come is [`Phase::Queued`]. So at most
/// one request is ever in `Choice`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// `SelectSources`: where xdph shows its picker, so the request that is
    /// waiting for the choice. A replayed request is in it too while it is
    /// with the backend, though it is not listed.
    Choice,
    /// `Start`: the choice is made, the backend is starting the capture.
    Start,
    /// `SelectSources` held back until the one before it has ended.
    Queued,
}

impl Phase {
    /// The number `PendingRequests` says: 0 for the choice, 1 for `Start`, 2
    /// for a request that waits for its turn.
    pub fn code(self) -> u32 {
        match self {
            Phase::Choice => 0,
            Phase::Start => 1,
            Phase::Queued => 2,
        }
    }
}

#[derive(Debug)]
struct Pending {
    app_id: String,
    /// The session the call belongs to: where an answer is kept.
    session: String,
    /// Counts the relay's requests from 1 over the life of the process; the
    /// request's id is made from it, never from the bus path of its handle.
    seq: u64,
    /// The source types the app asked for: monitors when it gave none, 0 when
    /// its `types` is not a mask.
    types: u32,
    phase: Phase,
    /// Whether `PendingRequests` shows it. A replayed request shows no
    /// picker, so it has no row for one to take; it is in the queue all the
    /// same, since the turn is what keeps a second `SelectSources` from
    /// reaching the backend while another is there.
    listed: bool,
    /// The `SelectSources` was handed to the backend (see
    /// [`Shared::mark_sent`]): from then on the backend knows the request,
    /// and a `Close` is for it. Never set for a `Start`.
    sent: bool,
    /// The app (or the frontend for it) closed the request before its
    /// `SelectSources` was handed to the backend, while it waited for its
    /// turn or had it and had not called yet: it is never handed to the
    /// backend.
    cancelled: bool,
}

impl Pending {
    fn id(&self) -> String {
        format!("req-{}", self.seq)
    }
}

/// What [`Shared::drop_owner`] forgot: the paths of the sessions and the
/// handles of the requests in progress, for the backend to be told too.
#[derive(Debug, Default, PartialEq, Eq)]
struct Dropped {
    sessions: Vec<String>,
    requests: Vec<String>,
}

#[derive(Default)]
struct State {
    kept: Kept,
    sessions: HashMap<String, SessionRec>,
    pending: HashMap<String, Pending>,
    /// The number of requests registered so far.
    requests: u64,
    /// The handle of the `SelectSources` that is with the backend, the only
    /// one at a time. Taken when a request is registered with nobody ahead of
    /// it or when the one before it ends, given up when that request leaves
    /// `pending`, however it leaves.
    turn: Option<String>,
    /// What wakes each request that waits for its turn, by handle. Used when
    /// the turn comes, or the request is cancelled: nothing polls, nothing is
    /// timed.
    wakers: HashMap<String, Waker>,
}

/// Hands the turn to the oldest queued request that is not cancelled, when
/// nobody has it. Returns what wakes that request, if it was already waiting.
/// The caller wakes it once it has let go of the state.
fn advance_turn(state: &mut State) -> Option<Waker> {
    if state.turn.is_some() {
        return None;
    }
    let next = state
        .pending
        .iter()
        .filter(|(_, p)| p.phase == Phase::Queued && !p.cancelled)
        .min_by_key(|(_, p)| p.seq)
        .map(|(handle, _)| handle.clone())?;
    if let Some(p) = state.pending.get_mut(&next) {
        p.phase = Phase::Choice;
    }
    state.turn = Some(next.clone());
    state.wakers.remove(&next)
}

/// Waits for the turn of one request (see [`Shared::add_pending`]): `true`
/// once it has it, `false` when the request was cancelled or forgotten while
/// it waited.
struct Turn<'a> {
    shared: &'a Shared,
    handle: &'a str,
}

impl Future for Turn<'_> {
    type Output = bool;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<bool> {
        let mut guard = self.shared.state();
        let state: &mut State = &mut guard;
        let done = match state.pending.get(self.handle) {
            None => Some(false),
            Some(p) if p.cancelled => Some(false),
            Some(p) if p.phase != Phase::Queued => Some(true),
            Some(_) => None,
        };
        match done {
            Some(has_it) => Poll::Ready(has_it),
            None => {
                state
                    .wakers
                    .insert(self.handle.to_string(), cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

/// A request registered with [`Shared::add_pending`], taken off the list (and
/// its turn handed on) when this goes: at the end of the call, on an error, or
/// when the call is dropped before it ends.
struct PendingGuard<'a> {
    shared: &'a Shared,
    handle: String,
}

impl Drop for PendingGuard<'_> {
    fn drop(&mut self) {
        self.shared.remove_pending(&self.handle);
    }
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

    /// The frontend connection `owner` is gone: nobody can close, answer or
    /// start what it opened any more (only the connection that created a
    /// session may use it). Forgets, in one step, its sessions, the requests
    /// in progress for them and the same-gesture memory of their apps, and
    /// says which sessions and requests went. A gesture has no owner of its
    /// own, but whoever it belongs to has just gone, and a few seconds of
    /// memory are not worth keeping for a frontend that is not there.
    ///
    /// A request of its own that waits for its turn is woken to find itself
    /// forgotten, and the turn it or a request in progress held goes to the
    /// next one in line.
    fn drop_owner(&self, owner: &str) -> Dropped {
        let mut woken = Vec::new();
        let dropped = {
            let mut state = self.state();
            let mut sessions = Vec::new();
            let mut apps = Vec::new();
            state.sessions.retain(|path, rec| {
                let mine = rec.owner == owner;
                if mine {
                    sessions.push(path.clone());
                    apps.push(rec.app_id.clone());
                }
                !mine
            });
            let mut requests = Vec::new();
            state.pending.retain(|handle, pending| {
                let mine = sessions.contains(&pending.session);
                if mine {
                    requests.push(handle.clone());
                }
                !mine
            });
            for handle in &requests {
                woken.extend(state.wakers.remove(handle));
                if state.turn.as_deref() == Some(handle.as_str()) {
                    state.turn = None;
                }
            }
            woken.extend(advance_turn(&mut state));
            for app in &apps {
                state.kept.forget_gesture(app);
            }
            sessions.sort();
            requests.sort();
            Dropped { sessions, requests }
        };
        for waker in woken {
            waker.wake();
        }
        dropped
    }

    // -- the decision --

    /// What to send the backend for a `SelectSources`: the options without
    /// any restore data the app brought (an old token from the frontend's
    /// permission store: the app id is forgeable, so a token never skips the
    /// picker), or with the same gesture's choice replayed in them. Notes what
    /// was decided on the session, for the `Start` that follows, and says how
    /// the request is served.
    fn plan_select(
        &self,
        session_path: &str,
        app_id: &str,
        mut options: HashMap<String, OwnedValue>,
    ) -> (HashMap<String, OwnedValue>, Origin) {
        let asked = wire::asked_from(&options);
        options.remove("restore_data");
        let verdict = self.state().kept.decide(app_id, asked, Instant::now());
        let origin = match verdict {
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
            rec.origin = origin;
            // A new question: neither an answer to an earlier one nor the
            // moment of an earlier choice carries over.
            rec.answer = None;
            rec.chosen_at = None;
        }
        (options, origin)
    }

    /// A `SelectSources` ended: an answer given for it stays for the `Start`
    /// only when the backend granted it (a cancelled or failed call drops it),
    /// and a grant is the moment the user chose.
    fn finish_select(&self, session_path: &str, result: &Result<Reply, RelayError>) {
        self.finish_select_at(session_path, result, Instant::now());
    }

    /// [`Self::finish_select`] with the moment the backend's answer came
    /// back, handed in.
    fn finish_select_at(
        &self,
        session_path: &str,
        result: &Result<Reply, RelayError>,
        now: Instant,
    ) {
        let granted = matches!(result, Ok((0, _)));
        if let Some(rec) = self.state().sessions.get_mut(session_path) {
            if granted {
                rec.chosen_at = Some(now);
            } else {
                rec.answer = None;
                rec.chosen_at = None;
            }
        }
    }

    /// Learn from a `Start`'s end, and shape the answer the frontend gets: it
    /// never carries a restore token, whatever the app asked for and whatever
    /// the backend gave (see [`withhold_token`]), and that holds even for a
    /// session the relay no longer knows.
    ///
    /// The same-gesture window of what is learned starts at the user's choice
    /// (the granted `SelectSources`), not here.
    fn finish_start(
        &self,
        session_path: &str,
        result: Result<Reply, RelayError>,
    ) -> Result<Reply, RelayError> {
        self.finish_start_at(session_path, result, Instant::now())
    }

    /// [`Self::finish_start`] with the moment the `Start` ended, handed in.
    /// It only matters for a session whose choice has no time (no granted
    /// `SelectSources` came before): its choice counts as already a whole
    /// window old, so that no gesture is kept from it.
    fn finish_start_at(
        &self,
        session_path: &str,
        result: Result<Reply, RelayError>,
        now: Instant,
    ) -> Result<Reply, RelayError> {
        // The answer is used by this `Start` and no other.
        let rec = self
            .state()
            .sessions
            .get_mut(session_path)
            .map(|rec| SessionRec {
                answer: rec.answer.take(),
                ..rec.clone()
            });
        if let Some(rec) = rec {
            let origin = learning_origin(rec.origin, rec.answer);
            let outcome = match &result {
                Ok((response, results)) => wire::outcome(*response, results, rec.asked),
                Err(e) if e.is_no_answer() => Outcome::NoAnswer,
                Err(_) => Outcome::Refused,
            };
            let chosen = rec
                .chosen_at
                .unwrap_or_else(|| now.checked_sub(GESTURE_WINDOW).unwrap_or(now));
            let changed =
                self.state()
                    .kept
                    .record(&rec.app_id, origin, outcome, chosen, wall_seconds());
            if changed {
                self.persist_logged();
            }
        }
        result.map(|(response, mut results)| {
            withhold_token(response, &mut results);
            (response, results)
        })
    }

    // -- requests waiting for the user --

    /// Note that the `SelectSources` at `handle`, of the session at
    /// `session_path`, may be showing a picker for `app_id`: the request is
    /// waiting for the user's choice, and it is listed. A replayed request
    /// shows none and goes through [`Shared::add_replay`] instead.
    ///
    /// The backend is handed one such request at a time. This one is in
    /// [`Phase::Choice`] at once when nobody is ahead of it, and
    /// [`Phase::Queued`] otherwise, until the requests ahead have left the
    /// list (see [`Shared::remove_pending`]). The caller waits for its turn
    /// with [`Turn`] before it calls the backend.
    fn add_pending(
        &self,
        handle: &str,
        app_id: &str,
        session_path: &str,
    ) -> Result<(), RelayError> {
        self.enqueue(handle, app_id, session_path, true)
    }

    /// Like [`Shared::add_pending`], for a replayed `SelectSources`: it shows
    /// no picker as a rule, so `PendingRequests` does not list it and nothing
    /// can be answered for it. It queues like any other request and holds the
    /// turn while it is with the backend: the backend must never have two
    /// `SelectSources` at once, whatever they are, or a picker xdph opens for
    /// either could be taken for the other's.
    fn add_replay(&self, handle: &str, app_id: &str, session_path: &str) -> Result<(), RelayError> {
        self.enqueue(handle, app_id, session_path, false)
    }

    fn enqueue(
        &self,
        handle: &str,
        app_id: &str,
        session_path: &str,
        listed: bool,
    ) -> Result<(), RelayError> {
        self.register(handle, app_id, session_path, Phase::Queued, listed)?;
        let woken = advance_turn(&mut self.state());
        if let Some(waker) = woken {
            waker.wake();
        }
        Ok(())
    }

    /// The request at `handle` was closed before its `SelectSources` was
    /// handed to the backend: while it waits for its turn, or after it has
    /// been given the turn and before it calls. The backend does not know
    /// such a request, so a `Close` sent to it would be lost, and the call
    /// would still go out. It is never handed to the backend: it is woken (if
    /// it waits) to say so, and the turn it may hold goes on when it leaves
    /// the list. Returns whether it was cancelled here; nothing happens for a
    /// request that was handed to the backend (the backend is told to close
    /// it), for a `Start` or for one that is not listed.
    fn cancel_unsent(&self, handle: &str) -> bool {
        let woken = {
            let mut state = self.state();
            match state.pending.get_mut(handle) {
                Some(p) if p.phase != Phase::Start && !p.sent => p.cancelled = true,
                _ => return false,
            }
            state.wakers.remove(handle)
        };
        if let Some(waker) = woken {
            waker.wake();
        }
        true
    }

    /// The request at `handle` has the turn and is about to call the backend:
    /// reads it again, since a `Close` may have come between the moment it
    /// got the turn and now. Returns whether the call may go out; when it
    /// does, the request counts as handed to the backend from this moment, so
    /// that a `Close` after it is forwarded and one before it is not lost. The
    /// caller makes the call with nothing awaited in between.
    fn mark_sent(&self, handle: &str) -> bool {
        match self.state().pending.get_mut(handle) {
            Some(p) if !p.cancelled => {
                p.sent = true;
                true
            }
            _ => false,
        }
    }

    /// Note that the `Start` at `handle`, of the session at `session_path`, is
    /// in progress: the choice is made, so a picker must not take this
    /// request for the one it answers.
    fn add_pending_start(
        &self,
        handle: &str,
        app_id: &str,
        session_path: &str,
    ) -> Result<(), RelayError> {
        self.register(handle, app_id, session_path, Phase::Start, true)
    }

    fn register(
        &self,
        handle: &str,
        app_id: &str,
        session_path: &str,
        phase: Phase,
        listed: bool,
    ) -> Result<(), RelayError> {
        let mut state = self.state();
        if state.pending.len() >= MAX_PENDING {
            return Err(RelayError::local("LimitsExceeded", "too many requests"));
        }
        // A handle already listed is a request in progress: listing another
        // under it would replace that row, and the turn it may hold with it.
        if state.pending.contains_key(handle) {
            return Err(RelayError::invalid_args("the request path is in use"));
        }
        state.requests += 1;
        let seq = state.requests;
        // An app that gave no `types` at all asked for the portal's default,
        // monitors, and the question says 1 (see `wire::asked_from`). One that
        // is malformed (a `types` that is 0, holds unknown bits, or is not a
        // number) says 0, never a mask the picker would take for "anything".
        let types = state
            .sessions
            .get(session_path)
            .filter(|rec| rec.asked.is_valid())
            .map_or(0, |rec| rec.asked.types);
        state.pending.insert(
            handle.to_string(),
            Pending {
                app_id: app_id.to_string(),
                session: session_path.to_string(),
                seq,
                types,
                phase,
                listed,
                sent: false,
                cancelled: false,
            },
        );
        Ok(())
    }

    /// The request at `handle` is over, or forgotten. The turn it had, if it
    /// had it, goes to the next request in line. Nothing for a handle that is
    /// not listed.
    fn remove_pending(&self, handle: &str) {
        let woken = {
            let mut state = self.state();
            state.pending.remove(handle);
            state.wakers.remove(handle);
            if state.turn.as_deref() == Some(handle) {
                state.turn = None;
            }
            advance_turn(&mut state)
        };
        if let Some(waker) = woken {
            waker.wake();
        }
    }

    /// What a picker of ours says the user chose for "remember", for the
    /// listed request `request` (the id `PendingRequests` gave). Taken for a
    /// request still in progress, once: the first answer of an exchange stands
    /// and no other replaces it, so a second call, for this request or for
    /// another call of the same session, is refused. What the answer does is in
    /// [`Origin::Answered`].
    pub fn answer(&self, request: &str, remember: bool) -> Result<(), RelayError> {
        let mut state = self.state();
        let Some((session, phase)) = state
            .pending
            .values()
            .find(|p| p.listed && p.id() == request)
            .map(|p| (p.session.clone(), p.phase))
        else {
            return Err(RelayError::invalid_args("no such request"));
        };
        // A request that waits for its turn is not being asked yet: no picker
        // is up for it, so nobody has a choice to report for it.
        if phase == Phase::Queued {
            return Err(RelayError::failed("this request is not being asked yet"));
        }
        match state.sessions.get_mut(&session) {
            Some(rec) if rec.answer.is_some() => {
                Err(RelayError::failed("this request was already answered"))
            }
            Some(rec) => {
                rec.answer = Some(remember);
                Ok(())
            }
            None => Err(RelayError::invalid_args("no such request")),
        }
    }

    // -- the control interface --

    /// The readable name and icon of an app: its desktop file's, else the id
    /// itself (as it is shown, see [`shown`]) and no icon. The desktop file
    /// is looked up under the id as it came, never the cleaned one: an id
    /// with a control character in it is not a plain id and finds nothing,
    /// whatever it looks like once cleaned.
    fn describe(&self, app_id: &str) -> (String, String) {
        let found = self.desktop.find(app_id).unwrap_or_default();
        let name = if found.name.is_empty() {
            shown(app_id)
        } else {
            found.name
        };
        (name, found.icon)
    }

    /// One row per request in progress, the oldest first. A replayed request
    /// has none: it shows no picker, so there is nothing a picker could read
    /// or answer for it, though it queues like the others.
    pub fn pending_requests(&self) -> Vec<PendingRow> {
        let state = self.state();
        let mut requests: Vec<_> = state.pending.values().filter(|p| p.listed).collect();
        requests.sort_by_key(|p| p.seq);
        let rows: Vec<_> = requests
            .into_iter()
            .map(|p| {
                let preference = state.kept.preference(&p.app_id).cloned();
                (
                    p.app_id.clone(),
                    p.id(),
                    p.types,
                    p.phase.code(),
                    preference,
                )
            })
            .collect();
        drop(state);
        rows.into_iter()
            .map(|(app_id, request, types, phase, preference)| {
                let (name, icon) = self.describe(&app_id);
                let remember_allowed = is_trusted_app_id(&app_id);
                let (kind, output, class, target_name, saved_at) = match preference {
                    Some(p) => {
                        let (kind, output, class, name) = p.target.row_columns();
                        (
                            kind,
                            output,
                            class,
                            name,
                            i64::try_from(p.saved_at).unwrap_or(i64::MAX),
                        )
                    }
                    None => (0, String::new(), String::new(), String::new(), 0),
                };
                (
                    shown(&app_id),
                    name,
                    icon,
                    remember_allowed,
                    kind,
                    output,
                    class,
                    target_name,
                    saved_at,
                    request,
                    types,
                    phase,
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
                let (kind, output, class, target_name) = e.target.row_columns();
                (
                    shown(&e.app_id),
                    name,
                    icon,
                    kind,
                    output,
                    class,
                    target_name,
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

/// How a `Start` is learned from. A choice of the user's own that a picker of
/// ours answered becomes [`Origin::Answered`]; for a replay an answer means
/// nothing (it shows no picker).
fn learning_origin(origin: Origin, answer: Option<bool>) -> Origin {
    match (origin, answer) {
        (Origin::Fresh, Some(remember)) => Origin::Answered(remember),
        (origin, _) => origin,
    }
}

/// An app id as the control interface shows it: without control characters,
/// at most [`MAX_APP_ID_LEN`] bytes, like every other text it shows. The id
/// is whatever the frontend was told by the calling app's unit name, and a
/// picker draws it.
fn shown(app_id: &str) -> String {
    wire::clean_text(app_id, MAX_APP_ID_LEN)
}

/// The relay never hands an app a restore token, so a `Start` answer carries
/// no `restore_data` and `persist_mode` 0, whatever the app asked for,
/// whatever the backend gave back and whatever "remember" the user chose: the
/// app id is forgeable, and a token in the portal's permission store would
/// let a forged name skip the picker next time. "Remember" keeps a preference
/// for the picker to preselect and nothing else. The relay has read the raw
/// answer by then: the backend's restore data serves the same gesture, from
/// memory, towards the backend only.
fn withhold_token(response: u32, results: &mut HashMap<String, OwnedValue>) {
    strip_token(results);
    if response == 0 {
        results.insert("persist_mode".to_string(), OwnedValue::from(0u32));
    }
}

/// No restore token in an answer: neither `restore_data` nor `persist_mode`.
fn strip_token(results: &mut HashMap<String, OwnedValue>) {
    results.remove("restore_data");
    results.remove("persist_mode");
}

/// The answer to `CreateSession` or `SelectSources` with no restore token in
/// it. A backend has no business putting one there (xdph gives restore data
/// at `Start` only), but the portal frontend would store it for the app all
/// the same, so the relay does not let one through, whoever the backend is.
fn without_token(result: Result<Reply, RelayError>) -> Result<Reply, RelayError> {
    result.map(|(response, mut results)| {
        strip_token(&mut results);
        (response, results)
    })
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
    shared: &Arc<Shared>,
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
                shared: shared.clone(),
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
            SessionRec::new(sender.clone(), app_id.to_string()),
        )?;
        if let Err(e) = export_request(connection, &self.shared, handle.as_str(), &sender).await {
            self.shared.drop_session(session_path);
            return Err(e);
        }
        let result = without_token(reply_of(
            connection
                .call_method(
                    Some(UPSTREAM),
                    OBJECT_PATH,
                    Some(SCREENCAST_INTERFACE),
                    "CreateSession",
                    &(&handle, &session_handle, app_id, &options),
                )
                .await,
        ));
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
        // here, at `SelectSources`), and a launcher can tell which request it
        // is for only because one is with the backend at a time. So every
        // `SelectSources` takes its turn, the replayed ones too: a replay shows
        // no picker as a rule, so it has no row for one to take, but it must
        // not be with the backend while another request is, or a picker xdph
        // opens for either could land on the other's row. This is the only
        // call to the backend's `SelectSources`, and it is made with the turn.
        if origin == Origin::Replay {
            self.shared
                .add_replay(handle.as_str(), app_id, session_handle.as_str())?;
        } else {
            self.shared
                .add_pending(handle.as_str(), app_id, session_handle.as_str())?;
        }
        // Off the list, and its turn handed on, however this call ends.
        let registered = PendingGuard {
            shared: &self.shared,
            handle: handle.to_string(),
        };
        let result = match export_request(connection, &self.shared, handle.as_str(), &sender).await
        {
            Err(e) => Err(e),
            Ok(()) => {
                // One `SelectSources` is with the backend at a time: this one
                // waits here for the ones before it. The request object is
                // exported already, so a `Close` reaches it while it waits.
                // With the turn in hand it is read again before the call: a
                // `Close` that came after it got the turn is not lost, since
                // the backend does not know the request yet and the call must
                // not go out. Nothing is awaited between that and the call.
                let has_turn = Turn {
                    shared: &self.shared,
                    handle: handle.as_str(),
                }
                .await
                    && self.shared.mark_sent(handle.as_str());
                let answer = if has_turn {
                    without_token(reply_of(
                        connection
                            .call_method(
                                Some(UPSTREAM),
                                OBJECT_PATH,
                                Some(SCREENCAST_INTERFACE),
                                "SelectSources",
                                &(&handle, &session_handle, app_id, &options),
                            )
                            .await,
                    ))
                } else {
                    // Closed (or its frontend gone) before it was sent: the
                    // backend never saw it, and it is answered as a cancelled
                    // one is. Its turn, if it had it, goes on with the guard.
                    Ok((1, HashMap::new()))
                };
                unexport_request(connection, handle.as_str()).await;
                answer
            }
        };
        drop(registered);
        self.shared.finish_select(session_handle.as_str(), &result);
        result
    }

    // The D-Bus method has five arguments of its own and the macro hands over
    // the message header and the connection besides: no way to group them.
    #[allow(clippy::too_many_arguments)]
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
            if let Err(e) =
                self.shared
                    .add_pending_start(handle.as_str(), app_id, session_handle.as_str())
            {
                // The call fails, and with it any answer given for it.
                return self.shared.finish_start(session_handle.as_str(), Err(e));
            }
        }
        let result = match export_request(connection, &self.shared, handle.as_str(), &sender).await
        {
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
    shared: Arc<Shared>,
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
        // A request that was not handed to the backend yet (it waits for its
        // turn, or has it and has not called) is cancelled here: the backend
        // does not know it, so a `Close` sent there would be lost.
        if self.shared.cancel_unsent(&self.handle) {
            return Ok(());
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

/// Which connection a `NameOwnerChanged` (`name`, its old owner, its new
/// owner; unique names, an empty string for none) says can no longer be the
/// portal frontend we serve: the unique name of a connection that closed
/// (`name` is its own unique name and has no owner now), or the old owner of
/// the frontend's well-known name once that name left it (gone, or taken by
/// another connection). Anything else is none of our business.
pub fn departed_frontend<'a>(name: &str, old_owner: &'a str, new_owner: &str) -> Option<&'a str> {
    if old_owner.is_empty() {
        return None;
    }
    let closed = name == old_owner && new_owner.is_empty();
    let handed_over = name == FRONTEND && new_owner != old_owner;
    (closed || handed_over).then_some(old_owner)
}

/// The frontend connection `owner` is gone (see [`departed_frontend`]): the
/// relay forgets what it held, takes its session objects off the bus, and
/// tells the backend, so that no picker stays up with nobody to answer it and
/// no capture goes on with nobody able to stop it. `true` when it held
/// anything. The backend is told from a thread of its own, one best-effort
/// call after the other: the thread that reads the bus must not wait for it.
pub fn drop_frontend(
    shared: &Shared,
    connection: &zbus::blocking::Connection,
    owner: &str,
) -> bool {
    let dropped = shared.drop_owner(owner);
    if dropped == Dropped::default() {
        return false;
    }
    for path in &dropped.sessions {
        let _ = connection
            .object_server()
            .remove::<SessionObj, _>(path.as_str());
    }
    let connection = connection.clone();
    thread::spawn(move || {
        for handle in &dropped.requests {
            let result = connection.call_method(
                Some(UPSTREAM),
                handle.as_str(),
                Some("org.freedesktop.impl.portal.Request"),
                "Close",
                &(),
            );
            note_close_failure("request", handle, &result);
        }
        for path in &dropped.sessions {
            let result = connection.call_method(
                Some(UPSTREAM),
                path.as_str(),
                Some(SESSION_INTERFACE),
                "Close",
                &(),
            );
            note_close_failure("session", path, &result);
        }
    });
    true
}

/// A `Close` the backend did not take, for a request or a session of a
/// frontend that went away: the relay has forgotten it either way and cannot
/// do more, but a backend that goes on with a picker or a capture nobody can
/// stop is worth a line when someone is debugging. Debugging mode only: the
/// call is best effort and an absent backend is an ordinary case.
fn note_close_failure(what: &str, path: &str, result: &zbus::Result<Message>) {
    if let (true, Err(e)) = (debug_enabled(), result) {
        eprintln!(
            "xdg-desktop-portal-hyprnux-screencast: the backend did not take the Close of a {what} ({path}): {e}"
        );
    }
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
    use crate::decision::{Grant, Persist, Restore, Target, Why, SOURCE_MONITOR, SOURCE_WINDOW};
    use std::time::Duration;
    use zbus::zvariant::{Array, StructureBuilder, Value};

    /// The results of a granted `Start` for one monitor, as xdph gives them:
    /// the stream, restore data naming the output, and `persist_mode` 1 (a
    /// choice for the same gesture, no "remember").
    fn start_answer(output: &str) -> HashMap<String, OwnedValue> {
        let mut props: HashMap<String, Value<'static>> = HashMap::new();
        props.insert("source_type".to_string(), Value::from(SOURCE_MONITOR));
        let stream = StructureBuilder::new()
            .add_field(77u32)
            .append_field(Value::from(props))
            .build()
            .unwrap();
        let mut streams = Array::new(stream.signature());
        streams.append(Value::Structure(stream)).unwrap();
        let mut payload: HashMap<String, Value<'static>> = HashMap::new();
        payload.insert("output".to_string(), Value::from(output.to_string()));
        let restore = StructureBuilder::new()
            .add_field("hyprland".to_string())
            .add_field(3u32)
            .append_field(Value::Value(Box::new(Value::from(payload))))
            .build()
            .unwrap();
        let mut results = HashMap::new();
        results.insert(
            "streams".to_string(),
            OwnedValue::try_from(Value::Array(streams)).unwrap(),
        );
        results.insert(
            "restore_data".to_string(),
            OwnedValue::try_from(Value::Structure(restore)).unwrap(),
        );
        results.insert("persist_mode".to_string(), OwnedValue::from(1u32));
        results
    }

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
                    rect: None,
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

    /// A session of `app` as the frontend's `CreateSession` opens it.
    fn open(shared: &Shared, session_path: &str, app: &str) {
        shared
            .open_session(
                session_path,
                SessionRec::new(":1.1".to_string(), app.to_string()),
            )
            .unwrap();
    }

    /// The id of the one request of `app` in progress.
    fn id_of(shared: &Shared, app: &str) -> String {
        let rows = shared.pending_requests();
        let mut mine = rows.iter().filter(|r| r.0 == app);
        let row = mine.next().expect("a request of that app is listed");
        assert!(mine.next().is_none(), "only one request of that app");
        row.9.clone()
    }

    #[test]
    fn a_pending_request_carries_the_preference_of_its_app() {
        let shared = shared();
        shared
            .add_pending("/r/1", "org.example.Rec", "/s/1")
            .unwrap();
        shared
            .add_pending("/r/2", "org.example.Other", "/s/2")
            .unwrap();
        shared.add_pending("/r/3", "", "/s/3").unwrap();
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
            shared
                .add_pending(&format!("/r/{i}"), "a.b", "/s/1")
                .unwrap();
        }
        let error = shared.add_pending("/r/more", "a.b", "/s/1").unwrap_err();
        assert_eq!(error.name, "org.freedesktop.DBus.Error.LimitsExceeded");
        shared.remove_pending("/r/0");
        assert!(shared.add_pending("/r/more", "a.b", "/s/1").is_ok());
    }

    #[test]
    fn each_request_has_its_own_id_that_is_never_a_bus_path_nor_reused() {
        let shared = shared();
        let mut seen = std::collections::HashSet::new();
        // The same app twice at once, then again once they are gone: all
        // different, in the order the requests came.
        for round in 0..3 {
            let first = format!("/org/freedesktop/portal/desktop/request/1_9/a{round}");
            let second = format!("/org/freedesktop/portal/desktop/request/1_9/b{round}");
            shared.add_pending(&first, "a.b", "/s/1").unwrap();
            shared.add_pending(&second, "a.b", "/s/2").unwrap();
            let rows = shared.pending_requests();
            assert_eq!(rows.len(), 2);
            for row in &rows {
                assert!(
                    !row.9.is_empty() && !row.9.contains('/'),
                    "{:?} must not look like a bus path",
                    row.9
                );
                assert!(seen.insert(row.9.clone()), "{:?} came twice", row.9);
            }
            shared.remove_pending(&first);
            shared.remove_pending(&second);
        }
        assert_eq!(seen.len(), 6);
    }

    #[test]
    fn a_pending_request_says_what_the_app_asked_and_whether_it_waits_for_the_choice() {
        let shared = shared();
        open(&shared, "/s/1", "org.example.Rec");
        open(&shared, "/s/2", "org.example.Rec");
        open(&shared, "/s/3", "org.example.Rec");
        // Session 1 asks for a window or a monitor, session 2 for a window
        // only; session 3 never asked anything valid.
        for (path, types) in [
            ("/s/1", SOURCE_MONITOR | SOURCE_WINDOW),
            ("/s/2", SOURCE_WINDOW),
        ] {
            let mut options = HashMap::new();
            options.insert("types".to_string(), OwnedValue::from(types));
            shared.plan_select(path, "org.example.Rec", options);
        }
        shared
            .add_pending("/r/1", "org.example.Rec", "/s/1")
            .unwrap();
        shared
            .add_pending("/r/2", "org.example.Rec", "/s/2")
            .unwrap();
        // The `Start` of a session whose choice is made: not waiting for one.
        shared
            .add_pending_start("/r/3", "org.example.Rec", "/s/3")
            .unwrap();
        let rows = shared.pending_requests();
        // The backend has one `SelectSources` at a time: the second waits its
        // turn (phase 2).
        assert_eq!(
            rows.iter().map(|r| (r.10, r.11)).collect::<Vec<_>>(),
            vec![
                (SOURCE_MONITOR | SOURCE_WINDOW, 0),
                (SOURCE_WINDOW, 2),
                (0, 1)
            ]
        );
        // Numbers the pickers rely on.
        assert_eq!(
            (
                Phase::Choice.code(),
                Phase::Start.code(),
                Phase::Queued.code()
            ),
            (0, 1, 2)
        );
        // A malformed question reads as no types at all, never as "any".
        let mut options = HashMap::new();
        options.insert("types".to_string(), OwnedValue::from(8u32));
        shared.plan_select("/s/3", "org.example.Rec", options);
        shared.remove_pending("/r/1");
        shared.remove_pending("/r/2");
        shared
            .add_pending("/r/4", "org.example.Rec", "/s/3")
            .unwrap();
        let rows = shared.pending_requests();
        assert_eq!(rows.last().map(|r| (r.10, r.11)), Some((0, 0)));
    }

    #[test]
    fn a_request_with_no_types_says_monitors_and_a_zero_or_unknown_mask_says_none() {
        let shared = shared();
        // The `types` the app said (`None`: it did not say) and what the row
        // of its request carries.
        let cases: [(Option<u32>, u32); 9] = [
            (None, SOURCE_MONITOR),
            (Some(0), 0),
            (Some(1), 1),
            (Some(2), 2),
            (Some(3), 3),
            (Some(4), 4),
            (Some(8), 0),
            (Some(9), 0),
            (Some(u32::MAX), 0),
        ];
        for (n, (said, row_types)) in cases.into_iter().enumerate() {
            let session = format!("/s/{n}");
            let handle = format!("/r/{n}");
            open(&shared, &session, "org.example.Rec");
            let mut options = HashMap::new();
            if let Some(types) = said {
                options.insert("types".to_string(), OwnedValue::from(types));
            }
            shared.plan_select(&session, "org.example.Rec", options);
            shared
                .add_pending(&handle, "org.example.Rec", &session)
                .unwrap();
            let rows = shared.pending_requests();
            assert_eq!(
                rows.last().map(|r| (r.10, r.11)),
                Some((row_types, 0)),
                "{said:?}"
            );
            shared.remove_pending(&handle);
        }
    }

    /// What a test uses to see whether a waiting request was woken.
    #[derive(Default)]
    struct Raised(std::sync::atomic::AtomicBool);

    impl std::task::Wake for Raised {
        fn wake(self: Arc<Self>) {
            self.0.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    impl Raised {
        fn is_up(&self) -> bool {
            self.0.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    fn fresh() -> Arc<Raised> {
        Arc::new(Raised::default())
    }

    /// One poll of the turn of `handle`, with a waker that raises `raised`.
    fn poll_turn(shared: &Shared, handle: &str, raised: &Arc<Raised>) -> Poll<bool> {
        let waker = Waker::from(raised.clone());
        let mut cx = Context::from_waker(&waker);
        let mut turn = Turn { shared, handle };
        Pin::new(&mut turn).poll(&mut cx)
    }

    /// Session `i` of app `i`, and its request `i`, registered.
    fn enqueue(shared: &Shared, i: u32) {
        open(shared, &format!("/s/{i}"), &format!("org.example.App{i}"));
        shared
            .add_pending(
                &format!("/r/{i}"),
                &format!("org.example.App{i}"),
                &format!("/s/{i}"),
            )
            .unwrap();
    }

    /// The phase of each request listed, the oldest first.
    fn phases(shared: &Shared) -> Vec<u32> {
        shared.pending_requests().iter().map(|r| r.11).collect()
    }

    #[test]
    fn one_request_at_a_time_is_with_the_backend_and_the_others_queue_in_order() {
        let shared = shared();
        for i in 1..=3 {
            enqueue(&shared, i);
        }
        // The first is the one the backend serves; the others wait, and no
        // two are ever in the choice phase.
        assert_eq!(phases(&shared), vec![0, 2, 2]);
        // A handle that is listed is not listed again: that would replace the
        // row (and the turn it holds).
        for handle in ["/r/1", "/r/2"] {
            let error = shared
                .add_pending(handle, "org.example.App1", "/s/1")
                .unwrap_err();
            assert_eq!(error.name, "org.freedesktop.DBus.Error.InvalidArgs");
        }
        assert_eq!(phases(&shared), vec![0, 2, 2]);
        let (second, third) = (fresh(), fresh());
        assert_eq!(poll_turn(&shared, "/r/1", &fresh()), Poll::Ready(true));
        assert_eq!(poll_turn(&shared, "/r/2", &second), Poll::Pending);
        assert_eq!(poll_turn(&shared, "/r/3", &third), Poll::Pending);
        // The first ends: the second, and only the second, is woken.
        shared.remove_pending("/r/1");
        assert!(second.is_up());
        assert!(!third.is_up());
        assert_eq!(phases(&shared), vec![0, 2]);
        assert_eq!(poll_turn(&shared, "/r/2", &second), Poll::Ready(true));
        assert_eq!(poll_turn(&shared, "/r/3", &third), Poll::Pending);
        shared.remove_pending("/r/2");
        assert!(third.is_up());
        assert_eq!(poll_turn(&shared, "/r/3", &third), Poll::Ready(true));
        assert_eq!(phases(&shared), vec![0]);
        // A request that arrives while one is with the backend waits; one
        // that arrives when nobody is ahead does not.
        enqueue(&shared, 4);
        assert_eq!(phases(&shared), vec![0, 2]);
        shared.remove_pending("/r/3");
        shared.remove_pending("/r/4");
        enqueue(&shared, 5);
        assert_eq!(phases(&shared), vec![0]);
    }

    #[test]
    fn a_request_closed_while_it_waits_never_gets_the_turn_and_holds_nobody_up() {
        let shared = shared();
        for i in 1..=3 {
            enqueue(&shared, i);
        }
        let (second, third) = (fresh(), fresh());
        assert_eq!(poll_turn(&shared, "/r/2", &second), Poll::Pending);
        assert_eq!(poll_turn(&shared, "/r/3", &third), Poll::Pending);
        // The second is closed: it is woken to learn it is cancelled, and the
        // first still has the turn.
        assert!(shared.cancel_unsent("/r/2"));
        assert!(second.is_up());
        assert_eq!(poll_turn(&shared, "/r/2", &second), Poll::Ready(false));
        assert_eq!(poll_turn(&shared, "/r/3", &third), Poll::Pending);
        // The first ends before the cancelled one has been taken off the
        // list: the turn skips it.
        shared.remove_pending("/r/1");
        assert!(third.is_up());
        assert_eq!(poll_turn(&shared, "/r/3", &third), Poll::Ready(true));
        shared.remove_pending("/r/2");
        assert_eq!(phases(&shared), vec![0]);
        // Closing a request the backend was handed, one that is gone or one
        // that never was changes nothing here: the first is for the backend.
        assert!(shared.mark_sent("/r/3"));
        assert!(!shared.cancel_unsent("/r/3"));
        assert!(!shared.cancel_unsent("/r/1"));
        assert!(!shared.cancel_unsent("/r/nothing"));
        assert_eq!(poll_turn(&shared, "/r/3", &third), Poll::Ready(true));
    }

    #[test]
    fn a_close_after_the_turn_is_taken_and_before_the_call_is_not_lost() {
        let shared = shared();
        for i in 1..=3 {
            enqueue(&shared, i);
        }
        let (second, third) = (fresh(), fresh());
        // The first has the turn and its task has seen it, as it does just
        // before it calls the backend; the others wait.
        assert_eq!(poll_turn(&shared, "/r/1", &fresh()), Poll::Ready(true));
        assert_eq!(poll_turn(&shared, "/r/2", &second), Poll::Pending);
        assert_eq!(poll_turn(&shared, "/r/3", &third), Poll::Pending);
        // The frontend closes it right then, before the call went out: the
        // backend does not know the request, so the close is kept here...
        assert!(shared.cancel_unsent("/r/1"));
        // ... and the task, reading the request again with the turn in hand,
        // finds it cancelled: no call goes out.
        assert!(!shared.mark_sent("/r/1"));
        // It still holds the turn until its guard goes, so the second is not
        // asked in its place, and then the turn goes on in order.
        assert!(!second.is_up());
        assert_eq!(phases(&shared), vec![0, 2, 2]);
        drop(PendingGuard {
            shared: &shared,
            handle: "/r/1".to_string(),
        });
        assert!(second.is_up());
        assert!(!third.is_up());
        assert_eq!(poll_turn(&shared, "/r/2", &second), Poll::Ready(true));
        assert_eq!(phases(&shared), vec![0, 2]);
    }

    #[test]
    fn a_close_that_comes_as_the_turn_is_given_is_not_lost() {
        let shared = shared();
        for i in 1..=3 {
            enqueue(&shared, i);
        }
        let (second, third) = (fresh(), fresh());
        assert_eq!(poll_turn(&shared, "/r/2", &second), Poll::Pending);
        assert_eq!(poll_turn(&shared, "/r/3", &third), Poll::Pending);
        // The first ends: the second is promoted and woken, and has not run
        // yet when the frontend closes it.
        shared.remove_pending("/r/1");
        assert!(second.is_up());
        assert_eq!(phases(&shared), vec![0, 2]);
        assert!(shared.cancel_unsent("/r/2"));
        assert_eq!(poll_turn(&shared, "/r/2", &second), Poll::Ready(false));
        assert!(!shared.mark_sent("/r/2"));
        // It gives the turn back without calling the backend, and the third,
        // not the closed one, advances.
        shared.remove_pending("/r/2");
        assert!(third.is_up());
        assert_eq!(poll_turn(&shared, "/r/3", &third), Poll::Ready(true));
        assert!(shared.mark_sent("/r/3"));
        assert_eq!(phases(&shared), vec![0]);
    }

    #[test]
    fn a_close_after_the_call_went_out_is_for_the_backend() {
        let shared = shared();
        enqueue(&shared, 1);
        assert_eq!(poll_turn(&shared, "/r/1", &fresh()), Poll::Ready(true));
        assert!(shared.mark_sent("/r/1"));
        // Handed to the backend: a close is forwarded, not kept here, and
        // never marks the request cancelled.
        assert!(!shared.cancel_unsent("/r/1"));
        assert!(!shared.state().pending["/r/1"].cancelled);
        // A request that is not listed (gone) can neither be sent nor closed.
        shared.remove_pending("/r/1");
        assert!(!shared.mark_sent("/r/1"));
        assert!(!shared.cancel_unsent("/r/1"));
    }

    #[test]
    fn a_close_for_a_start_in_progress_is_for_the_backend() {
        let shared = shared();
        open(&shared, "/s/1", "org.example.App1");
        shared
            .add_pending_start("/r/1", "org.example.App1", "/s/1")
            .unwrap();
        // A `Start` is never held back: the close goes to the backend.
        assert!(!shared.cancel_unsent("/r/1"));
        assert!(!shared.state().pending["/r/1"].cancelled);
    }

    /// Session `i` of app `i`, and its replayed request `i`, registered.
    fn enqueue_replay(shared: &Shared, i: u32) {
        open(shared, &format!("/s/{i}"), &format!("org.example.App{i}"));
        shared
            .add_replay(
                &format!("/r/{i}"),
                &format!("org.example.App{i}"),
                &format!("/s/{i}"),
            )
            .unwrap();
    }

    #[test]
    fn a_replayed_request_takes_its_turn_like_any_other_but_has_no_row() {
        let shared = shared();
        enqueue(&shared, 1);
        enqueue_replay(&shared, 2);
        enqueue(&shared, 3);
        // The replay is not listed, though it is in the queue: the first is
        // the only row in the choice phase and the third waits behind both.
        assert_eq!(phases(&shared), vec![0, 2]);
        assert_eq!(shared.state().pending.len(), 3);
        let (second, third) = (fresh(), fresh());
        assert_eq!(poll_turn(&shared, "/r/2", &second), Poll::Pending);
        assert_eq!(poll_turn(&shared, "/r/3", &third), Poll::Pending);
        // Nothing can be answered for it: no picker is up for a replay.
        let error = shared.answer("req-2", true).unwrap_err();
        assert_eq!(error.name, "org.freedesktop.DBus.Error.InvalidArgs");
        assert_eq!(shared.state().sessions["/s/2"].answer, None);
        // The first ends: the replay, which is older than the third, has the
        // turn, and the third still waits: never two at the backend.
        shared.remove_pending("/r/1");
        assert!(second.is_up());
        assert!(!third.is_up());
        assert_eq!(poll_turn(&shared, "/r/2", &second), Poll::Ready(true));
        assert_eq!(poll_turn(&shared, "/r/3", &third), Poll::Pending);
        assert!(shared.pending_requests().iter().all(|r| r.11 == 2));
        // The replay ends and the third gets the turn.
        shared.remove_pending("/r/2");
        assert!(third.is_up());
        assert_eq!(poll_turn(&shared, "/r/3", &third), Poll::Ready(true));
        assert_eq!(phases(&shared), vec![0]);
    }

    #[test]
    fn a_replayed_request_with_nobody_ahead_has_the_turn_at_once() {
        let shared = shared();
        enqueue_replay(&shared, 1);
        enqueue(&shared, 2);
        // The replay holds the turn with no row, and the one that comes
        // behind it waits.
        assert_eq!(poll_turn(&shared, "/r/1", &fresh()), Poll::Ready(true));
        assert_eq!(phases(&shared), vec![2]);
        // Closed while it waits, a replay is cancelled like any other and
        // the turn is not held up.
        enqueue_replay(&shared, 3);
        assert!(shared.cancel_unsent("/r/3"));
        shared.remove_pending("/r/1");
        assert_eq!(phases(&shared), vec![0]);
        assert_eq!(poll_turn(&shared, "/r/3", &fresh()), Poll::Ready(false));
        shared.remove_pending("/r/3");
        assert_eq!(phases(&shared), vec![0]);
    }

    #[test]
    fn a_request_that_is_dropped_hands_its_turn_on() {
        let shared = shared();
        for i in 1..=2 {
            enqueue(&shared, i);
        }
        let second = fresh();
        assert_eq!(poll_turn(&shared, "/r/2", &second), Poll::Pending);
        // The call of the first is dropped: the guard is what goes.
        drop(PendingGuard {
            shared: &shared,
            handle: "/r/1".to_string(),
        });
        assert!(second.is_up());
        assert_eq!(poll_turn(&shared, "/r/2", &second), Poll::Ready(true));
        // Taking a handle off twice, or one that was never there, is harmless.
        shared.remove_pending("/r/1");
        shared.remove_pending("/r/9");
        assert_eq!(phases(&shared), vec![0]);
    }

    #[test]
    fn a_frontend_that_goes_frees_the_queue_for_the_others() {
        let shared = shared();
        // Requests 1 and 3 are the frontend `:1.1`'s, request 2 belongs to
        // another connection.
        open(&shared, "/s/1", "org.example.App1");
        shared
            .open_session(
                "/s/2",
                SessionRec::new(":1.2".to_string(), "org.example.App2".to_string()),
            )
            .unwrap();
        open(&shared, "/s/3", "org.example.App3");
        for i in 1..=3 {
            shared
                .add_pending(
                    &format!("/r/{i}"),
                    &format!("org.example.App{i}"),
                    &format!("/s/{i}"),
                )
                .unwrap();
        }
        let (second, third) = (fresh(), fresh());
        assert_eq!(poll_turn(&shared, "/r/2", &second), Poll::Pending);
        assert_eq!(poll_turn(&shared, "/r/3", &third), Poll::Pending);
        let dropped = shared.drop_owner(":1.1");
        assert_eq!(
            dropped.requests,
            vec!["/r/1".to_string(), "/r/3".to_string()]
        );
        // The turn goes to the request that is left, and the one that went is
        // woken to find itself forgotten.
        assert!(second.is_up());
        assert!(third.is_up());
        assert_eq!(poll_turn(&shared, "/r/2", &second), Poll::Ready(true));
        assert_eq!(poll_turn(&shared, "/r/3", &third), Poll::Ready(false));
        assert_eq!(phases(&shared), vec![0]);
    }

    #[test]
    fn a_request_that_waits_for_its_turn_cannot_be_answered_until_it_has_it() {
        let shared = shared();
        for i in 1..=2 {
            enqueue(&shared, i);
        }
        let rows = shared.pending_requests();
        let (first, second) = (rows[0].9.clone(), rows[1].9.clone());
        let error = shared.answer(&second, true).unwrap_err();
        assert_eq!(error.name, "org.freedesktop.DBus.Error.Failed");
        assert_eq!(
            error.description.as_deref(),
            Some("this request is not being asked yet")
        );
        assert_eq!(shared.state().sessions["/s/2"].answer, None);
        // The one the backend serves can be answered, and once the turn has
        // gone to the second, so can it.
        shared.answer(&first, false).unwrap();
        shared.remove_pending("/r/1");
        shared.answer(&second, true).unwrap();
        assert_eq!(shared.state().sessions["/s/2"].answer, Some(true));
    }

    #[test]
    fn a_start_in_progress_neither_takes_the_turn_nor_waits_for_it() {
        let shared = shared();
        open(&shared, "/s/1", "org.example.App1");
        open(&shared, "/s/2", "org.example.App2");
        shared
            .add_pending_start("/r/1", "org.example.App1", "/s/1")
            .unwrap();
        shared
            .add_pending("/r/2", "org.example.App2", "/s/2")
            .unwrap();
        assert_eq!(phases(&shared), vec![1, 0]);
        shared.remove_pending("/r/1");
        assert_eq!(phases(&shared), vec![0]);
    }

    #[test]
    fn an_answer_is_taken_once_for_a_request_that_is_in_progress() {
        let shared = shared();
        open(&shared, "/s/1", "org.example.Rec");
        // Nothing listed yet: nothing to answer.
        let error = shared.answer("req-1", true).unwrap_err();
        assert_eq!(error.name, "org.freedesktop.DBus.Error.InvalidArgs");
        shared
            .add_pending("/r/1", "org.example.Rec", "/s/1")
            .unwrap();
        let id = id_of(&shared, "org.example.Rec");
        // An id the relay never gave, and the bus path of the handle, are
        // refused and change nothing.
        for unknown in ["", "req-0", "req-99", "/r/1", "1", "REQ-1"] {
            let error = shared.answer(unknown, true).unwrap_err();
            assert_eq!(
                error.name, "org.freedesktop.DBus.Error.InvalidArgs",
                "{unknown:?}"
            );
        }
        assert_eq!(shared.state().sessions["/s/1"].answer, None);
        // The first answer stands; a second one, the same or the other, is
        // refused and does not replace it.
        shared.answer(&id, false).unwrap();
        assert_eq!(shared.state().sessions["/s/1"].answer, Some(false));
        for second in [true, false] {
            let error = shared.answer(&id, second).unwrap_err();
            assert_eq!(error.name, "org.freedesktop.DBus.Error.Failed");
            assert_eq!(
                error.description.as_deref(),
                Some("this request was already answered")
            );
        }
        assert_eq!(shared.state().sessions["/s/1"].answer, Some(false));
        // Another call of the same session (the `Start` after the
        // `SelectSources`) does not get to change it either.
        shared
            .add_pending("/r/2", "org.example.Rec", "/s/1")
            .unwrap();
        let second_id = shared
            .pending_requests()
            .into_iter()
            .map(|r| r.9)
            .find(|r| *r != id)
            .unwrap();
        assert!(shared.answer(&second_id, true).is_err());
        assert_eq!(shared.state().sessions["/s/1"].answer, Some(false));
        // Once the request is over there is nothing to answer.
        shared.remove_pending("/r/1");
        shared.remove_pending("/r/2");
        assert!(shared.answer(&id, true).is_err());
        assert!(shared.answer(&second_id, true).is_err());
    }

    #[test]
    fn an_answer_for_a_session_that_is_gone_is_refused() {
        let shared = shared();
        open(&shared, "/s/1", "org.example.Rec");
        shared
            .add_pending("/r/1", "org.example.Rec", "/s/1")
            .unwrap();
        let id = id_of(&shared, "org.example.Rec");
        shared.drop_session("/s/1");
        let error = shared.answer(&id, true).unwrap_err();
        assert_eq!(error.name, "org.freedesktop.DBus.Error.InvalidArgs");
    }

    #[test]
    fn an_answer_lives_for_one_start_and_not_beyond_a_failed_select() {
        let shared = shared();
        let app = "org.example.Rec";
        let answer_now = |shared: &Shared| {
            shared.add_pending("/r/1", app, "/s/1").unwrap();
            let id = id_of(shared, app);
            shared.answer(&id, true).unwrap();
            shared.remove_pending("/r/1");
        };
        let held = |shared: &Shared| shared.state().sessions["/s/1"].answer;
        open(&shared, "/s/1", app);

        // A `SelectSources` that the backend granted keeps it for `Start`.
        answer_now(&shared);
        shared.finish_select("/s/1", &Ok((0, HashMap::new())));
        assert_eq!(held(&shared), Some(true));
        // A new question starts afresh.
        let _ = shared.plan_select("/s/1", app, HashMap::new());
        assert_eq!(held(&shared), None);
        // One that was cancelled, refused or failed drops it.
        for result in [
            Ok((1, HashMap::new())),
            Ok((2, HashMap::new())),
            Err(RelayError::access_denied("no")),
            Err(RelayError::failed("gone")),
        ] {
            answer_now(&shared);
            shared.finish_select("/s/1", &result);
            assert_eq!(held(&shared), None, "{result:?}");
        }
        // A `Start` that ends, however it ends, drops it, and learns nothing
        // from a failure.
        for result in [
            Err(RelayError::access_denied("no")),
            Err(RelayError::failed("gone")),
            Ok((1, HashMap::new())),
        ] {
            answer_now(&shared);
            shared.finish_select("/s/1", &Ok((0, HashMap::new())));
            let _ = shared.finish_start("/s/1", result);
            assert_eq!(held(&shared), None);
            assert!(shared.state().kept.preferences().is_empty());
        }
    }

    #[test]
    fn an_answer_only_means_something_for_a_choice_of_the_users_own() {
        for answer in [None, Some(true), Some(false)] {
            // A replay shows no picker: it does not learn from an answer.
            assert_eq!(learning_origin(Origin::Replay, answer), Origin::Replay);
        }
        assert_eq!(learning_origin(Origin::Fresh, None), Origin::Fresh);
        assert_eq!(
            learning_origin(Origin::Fresh, Some(true)),
            Origin::Answered(true)
        );
        assert_eq!(
            learning_origin(Origin::Fresh, Some(false)),
            Origin::Answered(false)
        );
    }

    #[test]
    fn restore_data_an_app_brings_never_reaches_the_backend() {
        let shared = shared();
        let app = "org.example.Rec";
        // Whatever the app id, well formed or not: the old token is dropped
        // and the request is a fresh one, for the picker.
        for (n, app_id) in [app, "", "../x"].into_iter().enumerate() {
            let path = format!("/s/{n}");
            open(&shared, &path, app_id);
            let mut options = HashMap::new();
            options.insert("restore_data".to_string(), OwnedValue::from(1u32));
            options.insert("persist_mode".to_string(), OwnedValue::from(2u32));
            options.insert("types".to_string(), OwnedValue::from(1u32));
            let (sent, origin) = shared.plan_select(&path, app_id, options);
            assert_eq!(origin, Origin::Fresh, "{app_id:?}");
            assert!(!sent.contains_key("restore_data"), "{app_id:?}");
            // The rest of the question goes through as it was.
            assert_eq!(wire::as_u32(&sent["types"]), Some(1));
            assert_eq!(wire::as_u32(&sent["persist_mode"]), Some(2));
        }
    }

    #[test]
    fn a_start_answer_never_carries_a_token_whatever_the_app_asked_or_the_user_chose() {
        for asked in [None, Some(0), Some(1), Some(2)] {
            for restore in [false, true] {
                // The backend's answer to a granted `Start`: the app gets no
                // restore data and persistence 0, not even a lower mode.
                let mut r = results_with(asked, restore);
                withhold_token(0, &mut r);
                assert!(!r.contains_key("restore_data"), "{asked:?} {restore}");
                assert_eq!(wire::as_u32(&r["persist_mode"]), Some(0));
            }
        }
        // Another response: nothing about persistence is left either.
        for response in [1, 2] {
            let mut r = results_with(Some(2), true);
            withhold_token(response, &mut r);
            assert!(!r.contains_key("restore_data") && !r.contains_key("persist_mode"));
        }
    }

    #[test]
    fn a_start_of_a_session_the_relay_forgot_still_carries_no_token() {
        let shared = shared();
        let (response, results) = shared
            .finish_start("/s/unknown", Ok((0, results_with(Some(2), true))))
            .unwrap();
        assert_eq!(response, 0);
        assert!(!results.contains_key("restore_data"));
        assert_eq!(wire::as_u32(&results["persist_mode"]), Some(0));
    }

    #[test]
    fn a_create_or_select_answer_never_carries_a_token_either() {
        for response in [0, 1, 2] {
            let mut results = results_with(Some(2), true);
            results.insert("session_id".to_string(), OwnedValue::from(9u32));
            let (back, results) = without_token(Ok((response, results))).unwrap();
            assert_eq!(back, response);
            assert!(!results.contains_key("restore_data"), "{response}");
            assert!(!results.contains_key("persist_mode"), "{response}");
            // Nothing else is touched, and nothing is added.
            assert_eq!(results.len(), 1);
            assert!(results.contains_key("session_id"));
        }
        // An error is the backend's, name and message as they were.
        let error = without_token(Err(RelayError::access_denied("no"))).unwrap_err();
        assert_eq!(error.name, "org.freedesktop.DBus.Error.AccessDenied");
        assert_eq!(error.description.as_deref(), Some("no"));
    }

    #[test]
    fn a_slow_start_does_not_give_the_choice_more_time() {
        let shared = shared();
        let app = "org.example.Rec";
        let ask = Asked {
            types: SOURCE_MONITOR,
            multiple: false,
        };
        let question = || {
            let mut options = HashMap::new();
            options.insert("types".to_string(), OwnedValue::from(SOURCE_MONITOR));
            options
        };

        // The user chose at `chosen`, the picker took its time to let `Start`
        // end: four seconds later, which is nearly the whole window.
        let chosen = Instant::now();
        let ended = chosen + Duration::from_secs(4);
        open(&shared, "/s/1", app);
        let (_, origin) = shared.plan_select("/s/1", app, question());
        assert_eq!(origin, Origin::Fresh);
        shared.finish_select_at("/s/1", &Ok((0, HashMap::new())), chosen);
        let (_, results) = shared
            .finish_start_at("/s/1", Ok((0, start_answer("DP-2"))), ended)
            .unwrap();
        assert!(!results.contains_key("restore_data"));
        let verdict = |at: Instant| shared.state().kept.decide(app, ask, at);
        // Inside five seconds of the choice: the same gesture.
        let almost = chosen + GESTURE_WINDOW - Duration::from_millis(1);
        assert!(matches!(verdict(almost), Verdict::Replay { .. }));
        // Five seconds after the choice is over, though it is only one
        // second after `Start` ended: the picker shows.
        assert_eq!(verdict(chosen + GESTURE_WINDOW), Verdict::Ask(Why::TooOld));
        assert_eq!(
            verdict(ended + Duration::from_secs(1)),
            Verdict::Ask(Why::TooOld)
        );

        // A `Start` that no granted `SelectSources` came before has no
        // choice to count from: no gesture comes of it, however the backend
        // answered.
        let other = "org.example.Other";
        open(&shared, "/s/2", other);
        shared.plan_select("/s/2", other, question());
        shared.finish_select_at("/s/2", &Err(RelayError::failed("cancelled")), chosen);
        shared
            .finish_start_at("/s/2", Ok((0, start_answer("DP-2"))), ended)
            .unwrap();
        for at in [ended, ended + Duration::from_secs(1)] {
            let verdict = shared.state().kept.decide(other, ask, at);
            assert!(matches!(verdict, Verdict::Ask(_)), "{verdict:?}");
        }
        // Nor does an earlier grant count for a question that was not
        // granted, or for a new one: the moment is forgotten.
        let moment = || shared.state().sessions["/s/1"].chosen_at;
        shared.finish_select_at("/s/1", &Ok((0, HashMap::new())), chosen);
        assert_eq!(moment(), Some(chosen));
        shared.finish_select_at("/s/1", &Err(RelayError::failed("cancelled")), ended);
        assert_eq!(moment(), None);
        shared.finish_select_at("/s/1", &Ok((0, HashMap::new())), chosen);
        shared.plan_select("/s/1", app, question());
        assert_eq!(moment(), None);
    }

    #[test]
    fn an_app_id_is_cleaned_before_a_picker_sees_it() {
        let shared = shared();
        let long = "a".repeat(1000);
        shared
            .add_pending("/r/1", "org.example.Evil\u{1b}[31m\nName", "/s/1")
            .unwrap();
        shared.add_pending("/r/2", &long, "/s/2").unwrap();
        shared
            .add_pending("/r/3", "org.example.Fine", "/s/3")
            .unwrap();
        let rows = shared.pending_requests();
        assert_eq!(rows.len(), 3);
        // No control character, at most the usual length, in the id and in
        // the name that stands for it when there is no desktop file.
        assert_eq!(rows[0].0, "org.example.Evil[31mName");
        assert_eq!(rows[1].0, "a".repeat(MAX_APP_ID_LEN));
        assert_eq!(rows[2].0, "org.example.Fine");
        for row in &rows {
            assert_eq!(row.1, row.0);
            for text in [&row.0, &row.1] {
                assert!(!text.chars().any(char::is_control), "{text:?}");
                assert!(text.len() <= MAX_APP_ID_LEN, "{} bytes", text.len());
            }
        }
        // What may be remembered is decided on the id as it came, not as it
        // is shown: only the plain one.
        assert_eq!(
            rows.iter().map(|r| r.3).collect::<Vec<_>>(),
            [false, false, true]
        );
    }

    #[test]
    fn a_frontend_that_goes_takes_its_sessions_requests_and_gestures_with_it() {
        let shared = shared();
        let (gone, stays) = (":1.7", ":1.8");
        let (mine, theirs, nobodys) =
            ("org.example.Mine", "org.example.Theirs", "org.example.None");
        let open_for = |owner: &str, path: &str, app: &str| {
            shared
                .open_session(path, SessionRec::new(owner.to_string(), app.to_string()))
                .unwrap();
        };
        open_for(gone, "/s/1", mine);
        open_for(gone, "/s/2", mine);
        open_for(stays, "/s/3", theirs);
        shared.add_pending("/r/1", mine, "/s/1").unwrap();
        shared.add_pending("/r/3", theirs, "/s/3").unwrap();
        // Each of the three apps made a choice a moment ago, and `mine` asked
        // for it to be remembered.
        let now = Instant::now();
        for (app, persist) in [
            (mine, Persist::Always),
            (theirs, Persist::Session),
            (nobodys, Persist::Session),
        ] {
            shared.state().kept.record(
                app,
                Origin::Fresh,
                granted(SOURCE_MONITOR, "DP-2", "", persist),
                now,
                100,
            );
        }
        let ask = Asked {
            types: SOURCE_MONITOR | SOURCE_WINDOW,
            multiple: false,
        };
        let replays = |app: &str| {
            matches!(
                shared.state().kept.decide(app, ask, now),
                Verdict::Replay { .. }
            )
        };
        assert!(replays(mine) && replays(theirs) && replays(nobodys));

        let dropped = shared.drop_owner(gone);
        assert_eq!(
            dropped,
            Dropped {
                sessions: vec!["/s/1".to_string(), "/s/2".to_string()],
                requests: vec!["/r/1".to_string()],
            }
        );
        // Its sessions are gone (nobody may use them now), the other
        // frontend's is not.
        assert!(shared.session_of("/s/1", gone).is_err());
        assert!(shared.session_of("/s/2", gone).is_err());
        assert!(shared.session_of("/s/3", stays).is_ok());
        // Its request is no longer listed for a picker, the other is.
        let rows = shared.pending_requests();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, theirs);
        // Its apps' memory of the gesture is gone; the preference it
        // had made them keep is not, and the others' gestures stay.
        assert!(!replays(mine));
        assert!(replays(theirs) && replays(nobodys));
        assert_eq!(shared.remembered_apps().len(), 1);
        assert_eq!(shared.remembered_apps()[0].0, mine);
        // Nothing is left to forget the second time, and a connection that
        // never held anything changes nothing.
        assert_eq!(shared.drop_owner(gone), Dropped::default());
        assert_eq!(shared.drop_owner(":1.99"), Dropped::default());
        assert!(replays(theirs) && replays(nobodys));
        assert_eq!(shared.pending_requests().len(), 1);
    }

    #[test]
    fn only_a_closed_connection_or_the_frontends_name_leaving_is_a_departure() {
        for (name, old, new, departed) in [
            // A connection closed: its own unique name has no owner now.
            (":1.5", ":1.5", "", Some(":1.5")),
            // The frontend's name left its owner: gone, or taken over.
            (FRONTEND, ":1.5", "", Some(":1.5")),
            (FRONTEND, ":1.5", ":1.6", Some(":1.5")),
            // A name acquired, a connection opened, nothing changed.
            (FRONTEND, "", ":1.6", None),
            (FRONTEND, ":1.5", ":1.5", None),
            (":1.5", "", ":1.5", None),
            // Other names, of the frontend's connection or not.
            ("org.example.Other", ":1.5", "", None),
            ("org.example.Other", ":1.5", ":1.6", None),
            (UPSTREAM, ":1.5", "", None),
            (":1.5", ":1.4", "", None),
        ] {
            assert_eq!(
                departed_frontend(name, old, new),
                departed,
                "{name} {old:?} {new:?}"
            );
        }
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
            shared.state().kept.decide(app, asked, later),
            Verdict::Ask(Why::TooOld)
        );
        // Revoking forgets it.
        assert!(shared.revoke(app).unwrap());
        assert!(shared.remembered_apps().is_empty());
        assert!(!shared.revoke(app).unwrap());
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
