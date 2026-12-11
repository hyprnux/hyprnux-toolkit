//! The resume decision and what a user's choice leaves behind: pure logic,
//! no D-Bus, no file, no clock of its own (the caller passes `now`).
//!
//! Two memories, both keyed by the app id the portal frontend gives the
//! backend. The app id of a host app comes from the caller's systemd unit
//! name and anyone can pick one, so it is never enough to skip the picker for
//! good: only the first memory may skip it, and only for a few seconds.
//!
//! - the same gesture: the choice a user made a moment ago, with the restore
//!   data the backend handed back, kept in memory for [`GESTURE_WINDOW`] only.
//!   A browser opens two or three sessions for one share; the later ones are
//!   the same gesture and need no picker. Never written to a file, and the
//!   restore data goes back to the backend only, never to an app.
//! - the preference: what the user picked last time with "remember" on (the
//!   kind of source, the output name or window class, for a region its
//!   rectangle on its screen, for a workspace its name, a readable name, the
//!   date). It never holds restore data, nor a workspace's id (which lasts
//!   one picker request), and is never replayed: it is handed to
//!   the picker, which shows anyway and may preselect it. Written to a file.
//!   Whether the user wanted it kept is the backend's answer (xdph's own
//!   picker), or the explicit answer of a picker of ours ([`Origin::Answered`]).
//!
//! Nothing here is ever kept or replayed for an empty or malformed app id, for
//! another source type than the one that was granted, or for a request with
//! other `types` or `multiple` than the one the user answered.

use std::collections::HashMap;
use std::time::{Duration, Instant};

pub const SOURCE_MONITOR: u32 = 1;
pub const SOURCE_WINDOW: u32 = 2;
pub const SOURCE_VIRTUAL: u32 = 4;
const KNOWN_TYPES: u32 = SOURCE_MONITOR | SOURCE_WINDOW | SOURCE_VIRTUAL;

/// How long after a choice another session of the same app is the same
/// gesture. It counts from the user's choice, never from a replay, and an
/// open session does not extend it: the app id is the browser, not the site,
/// so a long-lived share must not let another tab in without a question.
pub const GESTURE_WINDOW: Duration = Duration::from_secs(5);
/// Most gestures kept in memory at once (the oldest goes first).
pub const MAX_GESTURES: usize = 32;
/// Most apps a preference is kept for (the oldest goes first).
pub const MAX_PREFERENCES: usize = 64;
/// Longest app id taken in (a desktop file id is far shorter).
pub const MAX_APP_ID_LEN: usize = 255;
/// Largest opaque restore payload held in memory for a gesture, in bytes.
pub const MAX_RESTORE_DATA: usize = 1024;
/// Longest provider name taken in.
pub const MAX_PROVIDER_LEN: usize = 64;
/// Longest output name, window class or readable name kept.
pub const MAX_TARGET_TEXT_LEN: usize = 128;

/// An app id the relay may key a memory on: not empty, plain desktop-file-id
/// characters only. (The id comes from the systemd unit of the caller; the
/// portal itself says "no security guarantees for host apps". This only keeps
/// junk and path-like strings out.)
pub fn is_trusted_app_id(app_id: &str) -> bool {
    !app_id.is_empty()
        && app_id.len() <= MAX_APP_ID_LEN
        && !app_id.starts_with('.')
        && app_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'+'))
}

pub fn is_one_known_type(source_type: u32) -> bool {
    matches!(source_type, SOURCE_MONITOR | SOURCE_WINDOW | SOURCE_VIRTUAL)
}

/// Whether a D-Bus error name says "nobody answered" (the backend is gone,
/// too slow or not there) rather than "the backend answered and said no".
pub fn is_no_answer(error_name: &str) -> bool {
    matches!(
        error_name.strip_prefix("org.freedesktop.DBus.Error."),
        Some(
            "ServiceUnknown"
                | "NoReply"
                | "Timeout"
                | "TimedOut"
                | "Disconnected"
                | "NameHasNoOwner"
                | "NoServer"
                | "UnknownObject"
        )
    )
}

/// What an app asked in `SelectSources`: the source types and whether more
/// than one. A request is only ever served from a choice made for exactly
/// the same question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Asked {
    pub types: u32,
    pub multiple: bool,
}

impl Asked {
    /// The portal's defaults when the app says nothing: monitors, one source.
    pub const DEFAULT: Asked = Asked {
        types: SOURCE_MONITOR,
        multiple: false,
    };
    /// What a malformed request becomes: never equal to a granted question.
    pub const INVALID: Asked = Asked {
        types: 0,
        multiple: false,
    };

    pub fn is_valid(self) -> bool {
        self.types != 0 && self.types & !KNOWN_TYPES == 0
    }
}

/// The backend's opaque restore data, `(suv)` on the bus: its name, the
/// version of its private format and the serialized private payload. Held in
/// memory for a gesture, never written down and never handed to a client of
/// the control interface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restore {
    pub provider: String,
    pub version: u32,
    pub data: Vec<u8>,
}

/// Whether a source of `source_type` is a coherent answer to a question that
/// asked for the types `asked` (a mask).
///
/// A monitor or a window answers a question that asked for it. A virtual
/// source is what the backend calls a region of a screen or a workspace, which
/// is screen content: it answers a question that asked for virtual sources
/// and also one that asked for monitors, which is how an app that wants "a
/// screen" is offered them. A question that asked for windows only is never
/// answered by one. A mask of 0 (a malformed question, which the relay never
/// remembers anything for) answers nothing.
pub fn source_fits(source_type: u32, asked: u32) -> bool {
    let wanted = match source_type {
        SOURCE_VIRTUAL => SOURCE_MONITOR | SOURCE_VIRTUAL,
        other => other,
    };
    asked & wanted != 0
}

/// A rectangle of a screen, in the logical pixels the backend uses: where it
/// starts on that screen and how big it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    /// Something to share: at least one pixel each way, and numbers the
    /// backend itself accepts (a width or height above a signed 32-bit
    /// integer is refused by it).
    pub fn is_valid(self) -> bool {
        const MOST: u32 = i32::MAX as u32;
        self.width >= 1
            && self.height >= 1
            && [self.x, self.y, self.width, self.height]
                .iter()
                .all(|n| *n <= MOST)
    }

    /// `x,y,width,height`, plain decimal: how a row of the control interface
    /// says it.
    pub fn text(self) -> String {
        format!("{},{},{},{}", self.x, self.y, self.width, self.height)
    }
}

/// The kinds of preference a row of the control interface says: the first two
/// are the source types of a monitor and a window, and a virtual source is
/// told apart in a region and a workspace.
pub const ROW_REGION: u32 = 3;
pub const ROW_WORKSPACE: u32 = 4;

/// The one source a choice picked, and what a picker needs to preselect it
/// again. Facts a user could read on screen, nothing that grants access.
///
/// A virtual source is one of two things. A region: `output` is the screen it
/// is on and `rect` where it is on that screen. A workspace: `name` is its
/// name, and `output`, `class` and `rect` are empty (its id lasts for one
/// picker request and is never kept).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Target {
    /// One of the three source types, exactly one bit.
    pub kind: u32,
    /// The output (monitor) name, empty when the backend gave none.
    pub output: String,
    /// The window class, empty when the backend gave none.
    pub class: String,
    /// Readable, best effort, may be empty. For a workspace, its name.
    pub name: String,
    /// The rectangle of a region on `output`. Only a virtual source has one.
    pub rect: Option<Rect>,
}

impl Target {
    /// A region of a screen: a virtual source with a rectangle.
    pub fn is_region(&self) -> bool {
        self.kind == SOURCE_VIRTUAL && self.rect.is_some()
    }

    /// A workspace: a virtual source that is neither on a screen of its own
    /// nor a rectangle, and has the name a picker finds it by.
    pub fn is_workspace(&self) -> bool {
        self.kind == SOURCE_VIRTUAL
            && self.rect.is_none()
            && self.output.is_empty()
            && self.class.is_empty()
            && !self.name.is_empty()
    }

    /// Whether this can be kept: one known type, bounded plain text, and for a
    /// virtual source one of the two shapes it can have.
    fn is_sane(&self) -> bool {
        // A region has a screen and a rectangle that makes sense, and no
        // window class; anything else virtual is a workspace or nothing.
        let region = self.rect.is_some_and(Rect::is_valid)
            && !self.output.is_empty()
            && self.class.is_empty();
        let shape = match self.kind {
            SOURCE_VIRTUAL => region || self.is_workspace(),
            _ => self.rect.is_none(),
        };
        is_one_known_type(self.kind)
            && shape
            && [&self.output, &self.class, &self.name]
                .iter()
                .all(|t| t.len() <= MAX_TARGET_TEXT_LEN && !t.chars().any(char::is_control))
    }

    /// Whether a picker could find it again: an output, a window class or a
    /// workspace name.
    pub fn identifies(&self) -> bool {
        !self.output.is_empty() || !self.class.is_empty() || self.is_workspace()
    }

    /// The target as the control interface's rows say it: the kind (1 a
    /// monitor, 2 a window, 3 a region, 4 a workspace, 0 for a virtual source
    /// that is none of the two), the output, the window class (for a region,
    /// its rectangle in its place) and the readable name.
    pub fn row_columns(&self) -> (u32, String, String, String) {
        match self.rect {
            Some(rect) if self.is_region() => (
                ROW_REGION,
                self.output.clone(),
                rect.text(),
                self.name.clone(),
            ),
            _ if self.is_workspace() => (
                ROW_WORKSPACE,
                String::new(),
                String::new(),
                self.name.clone(),
            ),
            _ if self.kind == SOURCE_VIRTUAL => (0, String::new(), String::new(), String::new()),
            _ => (
                self.kind,
                self.output.clone(),
                self.class.clone(),
                self.name.clone(),
            ),
        }
    }
}

/// What a user's choice granted: the question that was answered, the one
/// source it picked, and what the backend gave to get it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    pub asked: Asked,
    pub target: Target,
    pub restore: Restore,
}

impl Grant {
    /// Whether this grant may answer `asked`: the very same question, a
    /// single granted type, and that type fits the types asked (see
    /// [`source_fits`]). A wider request never matches (it would hand out
    /// more than was granted).
    pub fn covers(&self, asked: Asked) -> bool {
        asked.is_valid()
            && asked == self.asked
            && is_one_known_type(self.target.kind)
            && source_fits(self.target.kind, asked.types)
    }
}

/// What the user picked last time with "remember" on, for one app (the
/// file's entry). A hint for the picker, never a permission.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preference {
    pub app_id: String,
    pub target: Target,
    /// Unix seconds, for display and for evicting the oldest.
    pub saved_at: u64,
}

#[derive(Clone, Debug)]
struct Gesture {
    grant: Grant,
    at: Instant,
}

/// Why the picker is left to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    NoAppId,
    UntrustedAppId,
    NothingKept,
    DifferentRequest,
    TooOld,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Ask(Why),
    /// The same gesture: give the backend this restore data, no picker. It
    /// goes to the backend only, never to the app.
    Replay {
        restore: Restore,
    },
}

/// How a `SelectSources` was served, which says what its `Start` may teach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Nothing replayed: whatever comes back is the user's own choice, and
    /// whether to remember it is read from the backend's answer (restore data
    /// with `persist_mode` 2), which is how xdph's own picker says it. This is
    /// also how a request is served when the app brought restore data of its
    /// own: the relay drops it and the picker shows.
    Fresh,
    /// Like [`Origin::Fresh`], and a picker of ours said explicitly what the
    /// user chose for "remember" (the control interface's `Answer`). That is
    /// the answer: the restore data the backend hands back then serves the
    /// same gesture only (a picker that always asks for it, as ours does, says
    /// nothing about "remember" by it).
    Answered(bool),
    /// The relay replayed the same gesture's choice.
    Replay,
}

/// How long the backend says a choice lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Persist {
    Never,
    /// Transient: usable for the same gesture, no "remember".
    Session,
    /// `persist_mode` 2: the user asked to remember.
    Always,
}

impl Persist {
    /// From the `persist_mode` of a `Start` result. No value means the
    /// `SelectSources` one stands, which the relay does not know: transient.
    pub fn from_result(mode: Option<u32>) -> Self {
        match mode {
            Some(0) => Persist::Never,
            Some(2) => Persist::Always,
            _ => Persist::Session,
        }
    }
}

/// What a `Start` ended in, as far as memory is concerned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The user (or the replay) got a source. `Some` when it left something
    /// usable: one stream of a known type with restore data. `None` when the
    /// backend gave no restore data, which is how it says the user did not
    /// ask to remember.
    Granted(Option<(Grant, Persist)>),
    /// The user said no: never memorized.
    Cancelled,
    /// The backend answered with an error or a failure response.
    Refused,
    /// The backend did not answer at all: nothing changes.
    NoAnswer,
}

#[derive(Debug, Default)]
pub struct Kept {
    gestures: HashMap<String, Gesture>,
    preferences: Vec<Preference>,
}

/// `entries` made safe to keep: trusted app ids, a sane target a picker could
/// find again, one entry per app (the newest), at most [`MAX_PREFERENCES`]
/// (the newest).
pub fn bound(mut entries: Vec<Preference>) -> Vec<Preference> {
    entries.retain(|e| is_trusted_app_id(&e.app_id) && e.target.is_sane() && e.target.identifies());
    // Newest first, so a duplicate app keeps its latest choice.
    entries.sort_by(|a, b| b.saved_at.cmp(&a.saved_at).then(a.app_id.cmp(&b.app_id)));
    let mut seen = std::collections::HashSet::new();
    entries.retain(|e| seen.insert(e.app_id.clone()));
    entries.truncate(MAX_PREFERENCES);
    entries
}

impl Kept {
    pub fn from_preferences(entries: Vec<Preference>) -> Self {
        Self {
            gestures: HashMap::new(),
            preferences: bound(entries),
        }
    }

    pub fn preferences(&self) -> &[Preference] {
        &self.preferences
    }

    /// What `app_id` picked last time with "remember" on, for the picker.
    pub fn preference(&self, app_id: &str) -> Option<&Preference> {
        self.preferences.iter().find(|e| e.app_id == app_id)
    }

    /// What to do with a `SelectSources` from `app_id` asking `asked`. Restore
    /// data the app itself brought plays no part: the caller drops it before
    /// the question is even asked.
    pub fn decide(&self, app_id: &str, asked: Asked, now: Instant) -> Verdict {
        if app_id.is_empty() {
            return Verdict::Ask(Why::NoAppId);
        }
        if !is_trusted_app_id(app_id) {
            return Verdict::Ask(Why::UntrustedAppId);
        }
        if !asked.is_valid() {
            return Verdict::Ask(Why::DifferentRequest);
        }
        match self.gestures.get(app_id) {
            None => Verdict::Ask(Why::NothingKept),
            Some(gesture) if now.saturating_duration_since(gesture.at) >= GESTURE_WINDOW => {
                Verdict::Ask(Why::TooOld)
            }
            Some(gesture) if !gesture.grant.covers(asked) => Verdict::Ask(Why::DifferentRequest),
            Some(gesture) => Verdict::Replay {
                restore: gesture.grant.restore.clone(),
            },
        }
    }

    /// Learn from a `Start` of `app_id` that was served as `origin` and ended
    /// in `outcome`. Returns whether the preferences changed (the caller
    /// writes the file then). `wall` is the clock in unix seconds.
    ///
    /// Whether the user wants it remembered is, for a choice made in a picker
    /// that said nothing explicit (`Origin::Fresh`), the backend's answer:
    /// restore data with `persist_mode` 2 means the user ticked it. When a
    /// picker of ours answered (`Origin::Answered`), its answer decides and the
    /// backend's `persist_mode` only says whether the restore data may serve
    /// the same gesture.
    ///
    /// A preference is written by a "yes" and erased only by an explicit "no"
    /// (`Answered(false)`, which only a caller the control interface lets in
    /// can give) or by [`Kept::revoke`]. An exchange nobody answered never
    /// erases one: the absence of restore data does not say the user declined
    /// (the launcher prints no `r` flag when its `Answer` was refused or the
    /// relay was out of reach, and the user was then never asked), so reading
    /// it as a "no" would let a failure, or a caller that is refused, wipe
    /// what the user chose. A cancelled or failed `Start` (and with it the
    /// answer) teaches nothing.
    pub fn record(
        &mut self,
        app_id: &str,
        origin: Origin,
        outcome: Outcome,
        now: Instant,
        wall: u64,
    ) -> bool {
        self.gestures
            .retain(|_, g| now.saturating_duration_since(g.at) < GESTURE_WINDOW);
        if !is_trusted_app_id(app_id) {
            return false;
        }
        match (origin, outcome) {
            (_, Outcome::NoAnswer) => false,
            (Origin::Fresh | Origin::Answered(_), Outcome::Granted(Some((grant, persist)))) => {
                if persist != Persist::Never {
                    self.put_gesture(app_id, grant.clone(), now);
                }
                match origin {
                    Origin::Answered(true) => self.put_preference(app_id, grant.target, wall),
                    Origin::Answered(false) => self.forget_preference(app_id),
                    // Nobody said no: a tick keeps the choice, anything else
                    // leaves the older preference as it is.
                    _ if persist == Persist::Always => {
                        self.put_preference(app_id, grant.target, wall)
                    }
                    _ => false,
                }
            }
            // Granted with no restore data, after an answer: nothing says what
            // was picked, so an older preference no longer says what the user
            // picked, whatever the answer was.
            (Origin::Answered(_), Outcome::Granted(None)) => self.forget_preference(app_id),
            // Granted with no restore data and nobody having answered: nothing
            // is learned, nothing is erased.
            (Origin::Fresh, Outcome::Granted(None)) => false,
            // A cancel or a refusal: nothing learned, nothing erased.
            (Origin::Fresh | Origin::Answered(_), Outcome::Cancelled | Outcome::Refused) => false,
            (Origin::Replay, Outcome::Granted(Some((grant, _)))) => {
                self.refresh(app_id, &grant);
                false
            }
            (Origin::Replay, Outcome::Granted(None)) => false,
            // The backend refused or the target is gone: forget the gesture,
            // so the next request meets the picker.
            (Origin::Replay, Outcome::Cancelled | Outcome::Refused) => {
                self.gestures.remove(app_id);
                false
            }
        }
    }

    /// Forget everything kept for `app_id`; true when a preference went.
    pub fn revoke(&mut self, app_id: &str) -> bool {
        self.gestures.remove(app_id);
        self.forget_preference(app_id)
    }

    /// Forget the same-gesture memory of `app_id`, and only that one: the
    /// preference stays. True when there was one.
    pub fn forget_gesture(&mut self, app_id: &str) -> bool {
        self.gestures.remove(app_id).is_some()
    }

    /// Forget everything; the number of preferences that went.
    pub fn revoke_all(&mut self) -> usize {
        self.gestures.clear();
        let count = self.preferences.len();
        self.preferences.clear();
        count
    }

    fn put_gesture(&mut self, app_id: &str, grant: Grant, now: Instant) {
        if self.gestures.len() >= MAX_GESTURES && !self.gestures.contains_key(app_id) {
            if let Some(oldest) = self
                .gestures
                .iter()
                .min_by_key(|(_, g)| g.at)
                .map(|(k, _)| k.clone())
            {
                self.gestures.remove(&oldest);
            }
        }
        self.gestures
            .insert(app_id.to_string(), Gesture { grant, at: now });
    }

    /// Keep `target` as the preference of `app_id`. True when the list
    /// changed: a target the picker could not find again keeps nothing (and
    /// drops the old preference, which no longer says what the user picked).
    fn put_preference(&mut self, app_id: &str, target: Target, wall: u64) -> bool {
        if !target.is_sane() || !target.identifies() {
            return self.forget_preference(app_id);
        }
        if self
            .preferences
            .iter()
            .any(|e| e.app_id == app_id && e.target == target)
        {
            return false;
        }
        self.preferences.retain(|e| e.app_id != app_id);
        self.preferences.push(Preference {
            app_id: app_id.to_string(),
            target,
            saved_at: wall,
        });
        self.preferences = bound(std::mem::take(&mut self.preferences));
        true
    }

    fn forget_preference(&mut self, app_id: &str) -> bool {
        let before = self.preferences.len();
        self.preferences.retain(|e| e.app_id != app_id);
        self.preferences.len() != before
    }

    /// A replay's `Start` came back with fresh restore data (the backend
    /// rotates it): keep the new data under the same grant, and the same
    /// window. Only for the very same question and target.
    fn refresh(&mut self, app_id: &str, grant: &Grant) {
        if let Some(gesture) = self.gestures.get_mut(app_id) {
            if gesture.grant.asked == grant.asked
                && gesture.grant.target.kind == grant.target.kind
                && gesture.grant.target.rect == grant.target.rect
            {
                gesture.grant.restore = grant.restore.clone();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = "org.example.Recorder";

    fn restore(tag: u8) -> Restore {
        Restore {
            provider: "hyprland".to_string(),
            version: 3,
            data: vec![tag, 1, 2, 3],
        }
    }

    fn asked(types: u32, multiple: bool) -> Asked {
        Asked { types, multiple }
    }

    fn monitor_target(output: &str) -> Target {
        Target {
            kind: SOURCE_MONITOR,
            output: output.to_string(),
            class: String::new(),
            name: output.to_string(),
            rect: None,
        }
    }

    fn window_target(class: &str) -> Target {
        Target {
            kind: SOURCE_WINDOW,
            output: String::new(),
            class: class.to_string(),
            name: class.to_string(),
            rect: None,
        }
    }

    fn region_target(output: &str, rect: Rect) -> Target {
        Target {
            kind: SOURCE_VIRTUAL,
            output: output.to_string(),
            class: String::new(),
            name: format!("{output} {}", rect.text()),
            rect: Some(rect),
        }
    }

    fn workspace_target(name: &str) -> Target {
        Target {
            kind: SOURCE_VIRTUAL,
            output: String::new(),
            class: String::new(),
            name: name.to_string(),
            rect: None,
        }
    }

    const RECT: Rect = Rect {
        x: 10,
        y: 20,
        width: 300,
        height: 200,
    };

    fn grant(asked: Asked, target: Target, tag: u8) -> Grant {
        Grant {
            asked,
            target,
            restore: restore(tag),
        }
    }

    fn monitor_grant() -> Grant {
        grant(asked(SOURCE_MONITOR, false), monitor_target("DP-2"), 1)
    }

    fn at(base: Instant, secs: u64) -> Instant {
        base + Duration::from_secs(secs)
    }

    /// A kept state with one choice taken at `t0`, as the given persist.
    fn kept_after_choice(persist: Persist, t0: Instant) -> Kept {
        let mut kept = Kept::default();
        kept.record(
            APP,
            Origin::Fresh,
            Outcome::Granted(Some((monitor_grant(), persist))),
            t0,
            1000,
        );
        kept
    }

    fn replayed(verdict: &Verdict) -> Option<u8> {
        match verdict {
            Verdict::Replay { restore, .. } => Some(restore.data[0]),
            Verdict::Ask(_) => None,
        }
    }

    // -- the decision table --

    #[test]
    fn same_gesture_replays_within_the_window_and_not_after() {
        let t0 = Instant::now();
        let kept = kept_after_choice(Persist::Session, t0);
        let ask = asked(SOURCE_MONITOR, false);
        assert_eq!(replayed(&kept.decide(APP, ask, at(t0, 1))), Some(1));
        let edge = kept.decide(APP, ask, t0 + GESTURE_WINDOW - Duration::from_millis(1));
        assert_eq!(replayed(&edge), Some(1));
        assert_eq!(
            kept.decide(APP, ask, t0 + GESTURE_WINDOW),
            Verdict::Ask(Why::TooOld)
        );
        assert_eq!(
            kept.decide(APP, ask, at(t0, 3600)),
            Verdict::Ask(Why::TooOld)
        );
    }

    #[test]
    fn a_transient_choice_writes_no_preference() {
        let t0 = Instant::now();
        let mut kept = Kept::default();
        let changed = kept.record(
            APP,
            Origin::Fresh,
            Outcome::Granted(Some((monitor_grant(), Persist::Session))),
            t0,
            1000,
        );
        assert!(!changed);
        assert!(kept.preferences().is_empty());
    }

    #[test]
    fn remember_on_keeps_a_preference_and_never_a_replay_after_the_window() {
        let t0 = Instant::now();
        let mut kept = kept_after_choice(Persist::Always, t0);
        assert_eq!(kept.preferences().len(), 1);
        let pref = kept.preference(APP).expect("a preference");
        assert_eq!(pref.saved_at, 1000);
        assert_eq!(pref.target, monitor_target("DP-2"));
        let ask = asked(SOURCE_MONITOR, false);
        // Long after the gesture window: the picker shows, nothing replays.
        assert_eq!(
            kept.decide(APP, ask, at(t0, 86_400)),
            Verdict::Ask(Why::TooOld)
        );
        // After a restart the preference is still there, the gesture is not:
        // still no replay.
        let reloaded = Kept::from_preferences(kept.preferences().to_vec());
        assert_eq!(
            reloaded.decide(APP, ask, t0),
            Verdict::Ask(Why::NothingKept)
        );
        assert!(reloaded.preference(APP).is_some());
        assert!(kept.revoke(APP));
        assert!(kept.preference(APP).is_none());
        assert!(!kept.revoke(APP));
    }

    #[test]
    fn an_exchange_nobody_answered_never_erases_a_preference() {
        let t0 = Instant::now();
        // Granted with a transient answer, with mode 0, or with no restore
        // data at all: no restore data does not say the user declined (our
        // launcher sends no flag when its answer was refused), so the older
        // preference stays, and nothing is reported as changed.
        for outcome in [
            Outcome::Granted(Some((monitor_grant(), Persist::Session))),
            Outcome::Granted(Some((monitor_grant(), Persist::Never))),
            Outcome::Granted(None),
        ] {
            let mut kept = kept_after_choice(Persist::Always, t0);
            let before = kept.preferences().to_vec();
            assert!(!kept.record(APP, Origin::Fresh, outcome.clone(), at(t0, 100), 2000));
            assert_eq!(kept.preferences(), before, "{outcome:?}");
        }
        // A tick still writes, and moves the preference to what was chosen.
        let mut kept = kept_after_choice(Persist::Always, t0);
        let other = Outcome::Granted(Some((
            Grant {
                target: monitor_target("HDMI-A-1"),
                ..monitor_grant()
            },
            Persist::Always,
        )));
        assert!(kept.record(APP, Origin::Fresh, other, at(t0, 100), 2000));
        assert_eq!(
            kept.preference(APP).unwrap().target,
            monitor_target("HDMI-A-1")
        );
    }

    #[test]
    fn only_an_explicit_no_or_a_revoke_erases_a_preference() {
        let t0 = Instant::now();
        // An explicit no erases, whatever the backend said and whether or not
        // it gave restore data.
        for outcome in [
            Outcome::Granted(Some((monitor_grant(), Persist::Always))),
            Outcome::Granted(Some((monitor_grant(), Persist::Session))),
            Outcome::Granted(Some((monitor_grant(), Persist::Never))),
            Outcome::Granted(None),
        ] {
            let mut kept = kept_after_choice(Persist::Always, t0);
            assert!(kept.record(
                APP,
                Origin::Answered(false),
                outcome.clone(),
                at(t0, 100),
                2000
            ));
            assert!(kept.preference(APP).is_none(), "{outcome:?}");
            // Nothing to erase any more: no change reported.
            assert!(!kept.record(APP, Origin::Answered(false), outcome, at(t0, 200), 3000));
        }
        let mut kept = kept_after_choice(Persist::Always, t0);
        assert!(kept.revoke(APP));
        assert!(kept.preference(APP).is_none());
    }

    // -- an explicit answer from a picker of ours --

    #[test]
    fn the_answer_decides_remember_and_the_backend_only_serves_the_gesture() {
        // The table, with and without an answer: for each way the backend can
        // say "persist", whether a preference is kept and whether the same
        // gesture replays. A picker of ours always asks for restore data, so
        // the backend says "always" whatever the user ticked: the answer is
        // what counts for the preference.
        let t0 = Instant::now();
        let ask = asked(SOURCE_MONITOR, false);
        let table = [
            // No answer: the backend's mode is the answer (xdph's picker).
            (Origin::Fresh, Persist::Always, true, true),
            (Origin::Fresh, Persist::Session, false, true),
            (Origin::Fresh, Persist::Never, false, false),
            // An answer of yes: a preference whatever the backend said.
            (Origin::Answered(true), Persist::Always, true, true),
            (Origin::Answered(true), Persist::Session, true, true),
            (Origin::Answered(true), Persist::Never, true, false),
            // An answer of no: none, even when the backend says "always".
            (Origin::Answered(false), Persist::Always, false, true),
            (Origin::Answered(false), Persist::Session, false, true),
            (Origin::Answered(false), Persist::Never, false, false),
        ];
        for (origin, persist, preference, gesture) in table {
            let mut kept = Kept::default();
            kept.record(
                APP,
                origin,
                Outcome::Granted(Some((monitor_grant(), persist))),
                t0,
                1000,
            );
            assert_eq!(
                kept.preference(APP).is_some(),
                preference,
                "preference for {origin:?} {persist:?}"
            );
            let replays = replayed(&kept.decide(APP, ask, at(t0, 1))).is_some();
            assert_eq!(replays, gesture, "gesture for {origin:?} {persist:?}");
            // Whatever was kept, the picker shows once the gesture is over.
            assert!(
                replayed(&kept.decide(APP, ask, at(t0, 5))).is_none(),
                "{origin:?} {persist:?}"
            );
        }
    }

    #[test]
    fn an_answer_of_no_erases_the_older_preference_and_yes_replaces_it() {
        let t0 = Instant::now();
        let granted = |persist| Outcome::Granted(Some((monitor_grant(), persist)));
        let mut kept = kept_after_choice(Persist::Always, t0);
        assert!(kept.record(
            APP,
            Origin::Answered(false),
            granted(Persist::Always),
            at(t0, 100),
            2000
        ));
        assert!(kept.preference(APP).is_none());
        // Nothing to erase any more: no change, so no file write.
        assert!(!kept.record(
            APP,
            Origin::Answered(false),
            granted(Persist::Always),
            at(t0, 200),
            3000
        ));
        // Yes keeps it again, and the same target again is no change.
        assert!(kept.record(
            APP,
            Origin::Answered(true),
            granted(Persist::Always),
            at(t0, 300),
            4000
        ));
        assert_eq!(kept.preference(APP).unwrap().saved_at, 4000);
        assert!(!kept.record(
            APP,
            Origin::Answered(true),
            granted(Persist::Session),
            at(t0, 400),
            5000
        ));
        assert_eq!(kept.preference(APP).unwrap().saved_at, 4000);
        // A grant with no restore data says nothing about what was picked:
        // even an answer of yes cannot keep it, and the older one goes.
        assert!(kept.record(
            APP,
            Origin::Answered(true),
            Outcome::Granted(None),
            at(t0, 500),
            6000
        ));
        assert!(kept.preference(APP).is_none());
    }

    #[test]
    fn an_answer_is_dropped_with_a_cancelled_or_failed_start() {
        let t0 = Instant::now();
        for answer in [true, false] {
            for outcome in [Outcome::Cancelled, Outcome::Refused, Outcome::NoAnswer] {
                // Nothing is erased...
                let mut kept = kept_after_choice(Persist::Always, t0);
                assert!(!kept.record(
                    APP,
                    Origin::Answered(answer),
                    outcome.clone(),
                    at(t0, 100),
                    2000
                ));
                assert_eq!(kept.preferences().len(), 1, "{answer} {outcome:?}");
                // ... and nothing is written.
                let mut empty = Kept::default();
                assert!(!empty.record(
                    APP,
                    Origin::Answered(answer),
                    outcome.clone(),
                    at(t0, 100),
                    2000
                ));
                assert!(empty.preferences().is_empty(), "{answer} {outcome:?}");
            }
        }
    }

    #[test]
    fn the_same_gesture_replays_whatever_the_user_answered_for_remembering() {
        // The restore data serves the same gesture, from memory, and nothing
        // else: the answer for "remember" only decides the preference.
        let t0 = Instant::now();
        let ask = asked(SOURCE_MONITOR, false);
        for (origin, remembered) in [
            (Origin::Fresh, true),
            (Origin::Answered(true), true),
            (Origin::Answered(false), false),
        ] {
            let mut kept = Kept::default();
            let granted = Outcome::Granted(Some((monitor_grant(), Persist::Always)));
            kept.record(APP, origin, granted, t0, 1);
            assert_eq!(kept.preference(APP).is_some(), remembered, "{origin:?}");
            assert_eq!(
                replayed(&kept.decide(APP, ask, at(t0, 1))),
                Some(1),
                "{origin:?}"
            );
            assert!(
                replayed(&kept.decide(APP, ask, t0 + GESTURE_WINDOW)).is_none(),
                "{origin:?}"
            );
        }
    }

    #[test]
    fn an_answer_never_keeps_anything_for_an_untrusted_app_id() {
        let t0 = Instant::now();
        let long = "x".repeat(256);
        let mut kept = Kept::default();
        for bad in ["", "../x", "a b", long.as_str()] {
            assert!(!kept.record(
                bad,
                Origin::Answered(true),
                Outcome::Granted(Some((monitor_grant(), Persist::Always))),
                t0,
                1
            ));
        }
        assert!(kept.preferences().is_empty());
        assert!(kept.gestures.is_empty());
    }

    #[test]
    fn never_persists_keeps_no_gesture_either() {
        let t0 = Instant::now();
        let kept = kept_after_choice(Persist::Never, t0);
        assert_eq!(
            kept.decide(APP, asked(SOURCE_MONITOR, false), at(t0, 1)),
            Verdict::Ask(Why::NothingKept)
        );
    }

    #[test]
    fn a_host_app_is_never_replayed_outside_the_gesture_window() {
        // The core rule: an app id is forgeable, so a "remember" never skips
        // the picker; only the five seconds after a choice do.
        let t0 = Instant::now();
        let kept = kept_after_choice(Persist::Always, t0);
        let ask = asked(SOURCE_MONITOR, false);
        for secs in [5, 6, 60, 86_400] {
            assert!(
                replayed(&kept.decide(APP, ask, at(t0, secs))).is_none(),
                "{secs}"
            );
        }
        // Nor after a restart, even right away.
        let reloaded = Kept::from_preferences(kept.preferences().to_vec());
        assert!(replayed(&reloaded.decide(APP, ask, t0)).is_none());
    }

    #[test]
    fn no_app_id_and_untrusted_app_ids_never_replay_nor_learn() {
        let t0 = Instant::now();
        let ask = asked(SOURCE_MONITOR, false);
        let kept = kept_after_choice(Persist::Always, t0);
        assert_eq!(kept.decide("", ask, t0), Verdict::Ask(Why::NoAppId));
        let long = "x".repeat(256);
        for bad in ["../x", "a b", "a/b", ".hidden", "é", "a\nb", long.as_str()] {
            assert_eq!(
                kept.decide(bad, ask, t0),
                Verdict::Ask(Why::UntrustedAppId),
                "{bad:?}"
            );
        }
        let mut learner = Kept::default();
        for bad in ["", "../x", "a b", long.as_str()] {
            assert!(!learner.record(
                bad,
                Origin::Fresh,
                Outcome::Granted(Some((monitor_grant(), Persist::Always))),
                t0,
                1,
            ));
        }
        assert!(learner.preferences().is_empty());
        assert_eq!(learner.decide(APP, ask, t0), Verdict::Ask(Why::NothingKept));
    }

    #[test]
    fn other_types_or_multiple_are_asked_again() {
        let t0 = Instant::now();
        let kept = kept_after_choice(Persist::Session, t0);
        for other in [
            asked(SOURCE_WINDOW, false),
            asked(SOURCE_MONITOR | SOURCE_WINDOW, false),
            asked(SOURCE_MONITOR, true),
            asked(SOURCE_VIRTUAL, false),
        ] {
            assert_eq!(
                kept.decide(APP, other, at(t0, 1)),
                Verdict::Ask(Why::DifferentRequest),
                "{other:?}"
            );
        }
    }

    #[test]
    fn a_request_wider_than_the_grant_is_never_served() {
        // The user picked a monitor out of "monitor or window": asking the
        // same wide question again is the same question and replays the
        // monitor; a different one does not.
        let t0 = Instant::now();
        let wide = asked(SOURCE_MONITOR | SOURCE_WINDOW, false);
        let mut kept = Kept::default();
        kept.record(
            APP,
            Origin::Fresh,
            Outcome::Granted(Some((
                grant(wide, monitor_target("DP-2"), 7),
                Persist::Session,
            ))),
            t0,
            5,
        );
        assert_eq!(replayed(&kept.decide(APP, wide, at(t0, 1))), Some(7));
        assert_eq!(
            kept.decide(APP, asked(SOURCE_WINDOW, false), at(t0, 1)),
            Verdict::Ask(Why::DifferentRequest)
        );
        // A grant that is not exactly one known type never covers anything.
        for bad_kind in [0, 3, 8, 7] {
            let mut target = monitor_target("DP-2");
            target.kind = bad_kind;
            let g = grant(wide, target, 1);
            assert!(!g.covers(wide), "{bad_kind}");
        }
        // A target outside the question never covers it.
        assert!(
            !grant(asked(SOURCE_WINDOW, false), monitor_target("DP-2"), 1)
                .covers(asked(SOURCE_WINDOW, false))
        );
        // Malformed questions never match.
        for bad in [Asked::INVALID, asked(8, false), asked(15, false)] {
            assert!(!monitor_grant().covers(bad), "{bad:?}");
            assert_eq!(
                kept.decide(APP, bad, at(t0, 1)),
                Verdict::Ask(Why::DifferentRequest)
            );
        }
    }

    #[test]
    fn a_user_cancel_is_never_memorized_nor_erases() {
        let t0 = Instant::now();
        let mut kept = Kept::default();
        assert!(!kept.record(APP, Origin::Fresh, Outcome::Cancelled, t0, 1));
        assert!(!kept.record(APP, Origin::Fresh, Outcome::Refused, t0, 1));
        assert_eq!(
            kept.decide(APP, asked(SOURCE_MONITOR, false), t0),
            Verdict::Ask(Why::NothingKept)
        );
        // A cancel does not erase an older preference either.
        let mut kept = kept_after_choice(Persist::Always, t0);
        assert!(!kept.record(APP, Origin::Fresh, Outcome::Cancelled, at(t0, 100), 2));
        assert!(!kept.record(APP, Origin::Fresh, Outcome::Refused, at(t0, 100), 2));
        assert_eq!(kept.preferences().len(), 1);
    }

    #[test]
    fn a_refused_replay_erases_the_gesture_so_the_picker_shows() {
        let t0 = Instant::now();
        for refusal in [Outcome::Refused, Outcome::Cancelled] {
            let mut kept = kept_after_choice(Persist::Always, t0);
            let changed = kept.record(APP, Origin::Replay, refusal, at(t0, 1), 2);
            assert!(!changed, "a replay never touches the file");
            assert_eq!(
                kept.decide(APP, asked(SOURCE_MONITOR, false), at(t0, 2)),
                Verdict::Ask(Why::NothingKept)
            );
            // The preference is the user's own word: it stays.
            assert_eq!(kept.preferences().len(), 1);
        }
    }

    #[test]
    fn no_answer_from_the_backend_changes_nothing() {
        let t0 = Instant::now();
        let mut kept = kept_after_choice(Persist::Always, t0);
        for origin in [Origin::Fresh, Origin::Answered(true), Origin::Replay] {
            assert!(!kept.record(APP, origin, Outcome::NoAnswer, at(t0, 1), 2));
        }
        assert_eq!(kept.preferences().len(), 1);
        assert_eq!(
            replayed(&kept.decide(APP, asked(SOURCE_MONITOR, false), at(t0, 1))),
            Some(1)
        );
    }

    #[test]
    fn a_replay_neither_extends_the_window_nor_touches_the_preference() {
        let t0 = Instant::now();
        let mut kept = kept_after_choice(Persist::Always, t0);
        // A replay at +4 s succeeds and brings rotated data.
        let rotated = grant(asked(SOURCE_MONITOR, false), monitor_target("DP-2"), 9);
        let changed = kept.record(
            APP,
            Origin::Replay,
            Outcome::Granted(Some((rotated, Persist::Always))),
            at(t0, 4),
            2000,
        );
        assert!(!changed, "the file is not written for a replay");
        assert_eq!(kept.preference(APP).unwrap().saved_at, 1000);
        // The window still ends 5 s after the user's choice, and the rotated
        // data is the one replayed within it.
        assert_eq!(
            replayed(&kept.decide(APP, asked(SOURCE_MONITOR, false), at(t0, 4))),
            Some(9)
        );
        assert!(replayed(&kept.decide(APP, asked(SOURCE_MONITOR, false), at(t0, 6))).is_none());
    }

    #[test]
    fn rotated_data_for_another_target_is_not_taken() {
        let t0 = Instant::now();
        let mut kept = kept_after_choice(Persist::Session, t0);
        let other = grant(asked(SOURCE_MONITOR, false), window_target("firefox"), 9);
        kept.record(
            APP,
            Origin::Replay,
            Outcome::Granted(Some((other, Persist::Session))),
            at(t0, 1),
            2,
        );
        assert_eq!(
            replayed(&kept.decide(APP, asked(SOURCE_MONITOR, false), at(t0, 2))),
            Some(1)
        );
    }

    #[test]
    fn a_new_choice_replaces_the_preference_of_the_same_app() {
        let t0 = Instant::now();
        let mut kept = kept_after_choice(Persist::Always, t0);
        let newer = grant(asked(SOURCE_WINDOW, false), window_target("firefox"), 5);
        assert!(kept.record(
            APP,
            Origin::Fresh,
            Outcome::Granted(Some((newer, Persist::Always))),
            at(t0, 100),
            2000,
        ));
        assert_eq!(kept.preferences().len(), 1);
        let pref = kept.preference(APP).unwrap();
        assert_eq!(pref.target.kind, SOURCE_WINDOW);
        assert_eq!(pref.target.class, "firefox");
        assert_eq!(pref.saved_at, 2000);
        // The same target again is no change, so no file write.
        let same = grant(asked(SOURCE_WINDOW, false), window_target("firefox"), 6);
        assert!(!kept.record(
            APP,
            Origin::Fresh,
            Outcome::Granted(Some((same, Persist::Always))),
            at(t0, 200),
            3000,
        ));
        assert_eq!(kept.preference(APP).unwrap().saved_at, 2000);
    }

    #[test]
    fn a_target_the_picker_could_not_find_again_keeps_no_preference() {
        let t0 = Instant::now();
        let mut kept = kept_after_choice(Persist::Always, t0);
        let nameless = grant(
            asked(SOURCE_MONITOR, false),
            Target {
                kind: SOURCE_MONITOR,
                ..Target::default()
            },
            3,
        );
        assert!(kept.record(
            APP,
            Origin::Fresh,
            Outcome::Granted(Some((nameless, Persist::Always))),
            at(t0, 1),
            2,
        ));
        assert!(kept.preference(APP).is_none());
    }

    #[test]
    fn apps_do_not_share_choices() {
        let t0 = Instant::now();
        let kept = kept_after_choice(Persist::Always, t0);
        assert_eq!(
            kept.decide("org.example.Other", asked(SOURCE_MONITOR, false), t0),
            Verdict::Ask(Why::NothingKept)
        );
        assert!(kept.preference("org.example.Other").is_none());
    }

    #[test]
    fn revoke_all_forgets_every_app() {
        let t0 = Instant::now();
        let mut kept = Kept::default();
        for (i, app) in ["a.b", "c.d", "e.f"].iter().enumerate() {
            kept.record(
                app,
                Origin::Fresh,
                Outcome::Granted(Some((monitor_grant(), Persist::Always))),
                t0,
                i as u64,
            );
        }
        assert_eq!(kept.revoke_all(), 3);
        assert!(kept.preferences().is_empty());
        assert_eq!(kept.revoke_all(), 0);
        assert_eq!(
            kept.decide("a.b", asked(SOURCE_MONITOR, false), t0),
            Verdict::Ask(Why::NothingKept)
        );
    }

    #[test]
    fn forgetting_a_gesture_keeps_the_preference_and_other_apps() {
        let t0 = Instant::now();
        let mut kept = kept_after_choice(Persist::Always, t0);
        kept.record(
            "c.d",
            Origin::Fresh,
            Outcome::Granted(Some((monitor_grant(), Persist::Session))),
            t0,
            2000,
        );
        let ask = asked(SOURCE_MONITOR, false);
        assert!(replayed(&kept.decide(APP, ask, at(t0, 1))).is_some());
        assert!(kept.forget_gesture(APP));
        // The next request of that app meets the picker, with the same
        // preference for it to preselect; the other app's gesture stays.
        assert_eq!(
            kept.decide(APP, ask, at(t0, 1)),
            Verdict::Ask(Why::NothingKept)
        );
        assert!(kept.preference(APP).is_some());
        assert!(replayed(&kept.decide("c.d", ask, at(t0, 1))).is_some());
        // Nothing to forget the second time, or for an app never seen.
        assert!(!kept.forget_gesture(APP));
        assert!(!kept.forget_gesture("never.seen"));
    }

    // -- bounds --

    #[test]
    fn preferences_are_bounded_and_the_oldest_goes_first() {
        let t0 = Instant::now();
        let mut kept = Kept::default();
        for i in 0..(MAX_PREFERENCES + 10) {
            kept.record(
                &format!("app.n{i}"),
                Origin::Fresh,
                Outcome::Granted(Some((monitor_grant(), Persist::Always))),
                t0,
                i as u64,
            );
        }
        assert_eq!(kept.preferences().len(), MAX_PREFERENCES);
        assert!(kept.preferences().iter().all(|e| e.saved_at >= 10));
    }

    #[test]
    fn gestures_are_bounded() {
        let t0 = Instant::now();
        let mut kept = Kept::default();
        for i in 0..(MAX_GESTURES + 5) {
            kept.record(
                &format!("app.n{i}"),
                Origin::Fresh,
                Outcome::Granted(Some((monitor_grant(), Persist::Session))),
                at(t0, 0) + Duration::from_millis(i as u64),
                0,
            );
        }
        assert_eq!(kept.gestures.len(), MAX_GESTURES);
        // The oldest five went; the newest is still there.
        assert!(!kept.gestures.contains_key("app.n0"));
        assert!(kept
            .gestures
            .contains_key(&format!("app.n{}", MAX_GESTURES + 4)));
    }

    #[test]
    fn bound_drops_junk_dedupes_and_caps() {
        let good = |app: &str, saved_at: u64| Preference {
            app_id: app.to_string(),
            target: monitor_target("DP-2"),
            saved_at,
        };
        let mut bad_kind = good("bad.kind", 1);
        bad_kind.target.kind = 3;
        let mut unfindable = good("no.identity", 1);
        unfindable.target.output.clear();
        unfindable.target.name.clear();
        let mut long_text = good("long.text", 1);
        long_text.target.output = "x".repeat(MAX_TARGET_TEXT_LEN + 1);
        let mut control = good("control.char", 1);
        control.target.name = "a\u{7}b".to_string();
        let kept = bound(vec![
            good("a.b", 1),
            good("a.b", 5),
            good("", 1),
            good("../x", 1),
            bad_kind,
            unfindable,
            long_text,
            control,
            good("c.d", 2),
        ]);
        let apps: Vec<_> = kept
            .iter()
            .map(|e| (e.app_id.as_str(), e.saved_at))
            .collect();
        assert_eq!(apps, vec![("a.b", 5), ("c.d", 2)]);
    }

    // -- small rules --

    #[test]
    fn no_answer_is_told_from_a_refusal() {
        for name in [
            "org.freedesktop.DBus.Error.ServiceUnknown",
            "org.freedesktop.DBus.Error.NoReply",
            "org.freedesktop.DBus.Error.Timeout",
            "org.freedesktop.DBus.Error.TimedOut",
            "org.freedesktop.DBus.Error.Disconnected",
            "org.freedesktop.DBus.Error.NameHasNoOwner",
            "org.freedesktop.DBus.Error.NoServer",
            "org.freedesktop.DBus.Error.UnknownObject",
        ] {
            assert!(is_no_answer(name), "{name}");
        }
        for name in [
            "org.freedesktop.DBus.Error.AccessDenied",
            "org.freedesktop.DBus.Error.InvalidArgs",
            "org.freedesktop.DBus.Error.Failed",
            "org.freedesktop.portal.Error.Failed",
            "org.example.ServiceUnknown",
            "",
        ] {
            assert!(!is_no_answer(name), "{name}");
        }
    }

    #[test]
    fn persist_mode_maps_as_documented() {
        assert_eq!(Persist::from_result(Some(0)), Persist::Never);
        assert_eq!(Persist::from_result(Some(1)), Persist::Session);
        assert_eq!(Persist::from_result(Some(2)), Persist::Always);
        assert_eq!(Persist::from_result(Some(7)), Persist::Session);
        assert_eq!(Persist::from_result(None), Persist::Session);
    }

    #[test]
    fn app_id_rule() {
        for ok in [
            "org.gnome.Nautilus",
            "code-oss",
            "gtk+-demo",
            "a",
            "X_y.z-1",
        ] {
            assert!(is_trusted_app_id(ok), "{ok}");
        }
        for bad in ["", ".x", "a/b", "a b", "a:b", "é"] {
            assert!(!is_trusted_app_id(bad), "{bad:?}");
        }
        assert!(is_trusted_app_id(&"a".repeat(MAX_APP_ID_LEN)));
        assert!(!is_trusted_app_id(&"a".repeat(MAX_APP_ID_LEN + 1)));
    }

    // -- regions and workspaces --

    #[test]
    fn a_virtual_source_fits_a_question_that_asked_for_monitors_or_virtual_sources() {
        // A monitor and a window answer what asked for them, only.
        assert!(source_fits(SOURCE_MONITOR, SOURCE_MONITOR));
        assert!(source_fits(SOURCE_MONITOR, SOURCE_MONITOR | SOURCE_WINDOW));
        assert!(!source_fits(SOURCE_MONITOR, SOURCE_WINDOW));
        assert!(!source_fits(SOURCE_MONITOR, SOURCE_VIRTUAL));
        assert!(source_fits(SOURCE_WINDOW, SOURCE_WINDOW));
        assert!(!source_fits(SOURCE_WINDOW, SOURCE_MONITOR | SOURCE_VIRTUAL));
        // A virtual source (a region or a workspace): monitors or virtual.
        for asked in [
            SOURCE_MONITOR,
            SOURCE_VIRTUAL,
            SOURCE_MONITOR | SOURCE_VIRTUAL,
            SOURCE_MONITOR | SOURCE_WINDOW,
            SOURCE_WINDOW | SOURCE_VIRTUAL,
            KNOWN_TYPES,
        ] {
            assert!(source_fits(SOURCE_VIRTUAL, asked), "{asked}");
        }
        // Not for windows only, nor for a malformed question.
        assert!(!source_fits(SOURCE_VIRTUAL, SOURCE_WINDOW));
        assert!(!source_fits(SOURCE_VIRTUAL, 0));
        assert!(!source_fits(SOURCE_VIRTUAL, 8));
        assert!(!source_fits(SOURCE_MONITOR, 0));
    }

    #[test]
    fn a_region_or_a_workspace_covers_the_same_question_only() {
        let region = grant(asked(SOURCE_MONITOR, false), region_target("DP-2", RECT), 4);
        // An app that asked for monitors is answered by a region it was given.
        assert!(region.covers(asked(SOURCE_MONITOR, false)));
        // Not another question, and not one that asked for windows.
        assert!(!region.covers(asked(SOURCE_MONITOR | SOURCE_WINDOW, false)));
        assert!(!region.covers(asked(SOURCE_MONITOR, true)));
        assert!(!region.covers(asked(SOURCE_WINDOW, false)));
        let workspace = grant(asked(SOURCE_VIRTUAL, false), workspace_target("web"), 5);
        assert!(workspace.covers(asked(SOURCE_VIRTUAL, false)));
        assert!(!workspace.covers(asked(SOURCE_WINDOW, false)));
        // A grant made for windows only never covers a virtual source's
        // question the other way round either.
        let mut odd = grant(asked(SOURCE_WINDOW, false), region_target("DP-2", RECT), 6);
        assert!(!odd.covers(asked(SOURCE_WINDOW, false)));
        odd.target = workspace_target("web");
        assert!(!odd.covers(asked(SOURCE_WINDOW, false)));
    }

    #[test]
    fn a_region_is_kept_as_a_preference_with_its_screen_and_rectangle() {
        let t0 = Instant::now();
        let mut kept = Kept::default();
        let region = grant(asked(SOURCE_MONITOR, false), region_target("DP-2", RECT), 4);
        assert!(kept.record(
            APP,
            Origin::Fresh,
            Outcome::Granted(Some((region, Persist::Always))),
            t0,
            1000,
        ));
        let pref = kept.preference(APP).expect("a preference");
        assert_eq!(pref.target, region_target("DP-2", RECT));
        assert!(pref.target.is_region() && !pref.target.is_workspace());
        // The control interface's rows say it as a kind, the screen and the
        // rectangle in the place of a window class.
        assert_eq!(
            pref.target.row_columns(),
            (
                ROW_REGION,
                "DP-2".to_string(),
                "10,20,300,200".to_string(),
                "DP-2 10,20,300,200".to_string()
            )
        );
        // The same gesture serves the same question, with its restore data.
        assert_eq!(
            replayed(&kept.decide(APP, asked(SOURCE_MONITOR, false), at(t0, 1))),
            Some(4)
        );
    }

    #[test]
    fn a_workspace_is_kept_as_a_preference_by_its_name_alone() {
        let t0 = Instant::now();
        let mut kept = Kept::default();
        let workspace = grant(asked(SOURCE_VIRTUAL, false), workspace_target("web"), 5);
        assert!(kept.record(
            APP,
            Origin::Answered(true),
            Outcome::Granted(Some((workspace, Persist::Session))),
            t0,
            1000,
        ));
        let pref = kept.preference(APP).expect("a preference");
        assert_eq!(pref.target, workspace_target("web"));
        assert!(pref.target.is_workspace() && !pref.target.is_region());
        assert!(pref.target.identifies());
        assert_eq!(
            pref.target.row_columns(),
            (
                ROW_WORKSPACE,
                String::new(),
                String::new(),
                "web".to_string()
            )
        );
        // A monitor and a window keep the columns they always had.
        assert_eq!(
            monitor_target("DP-2").row_columns(),
            (
                SOURCE_MONITOR,
                "DP-2".to_string(),
                String::new(),
                "DP-2".to_string()
            )
        );
        assert_eq!(
            window_target("firefox").row_columns(),
            (
                SOURCE_WINDOW,
                String::new(),
                "firefox".to_string(),
                "firefox".to_string()
            )
        );
    }

    #[test]
    fn a_virtual_source_that_is_neither_a_region_nor_a_workspace_keeps_no_preference() {
        let rect = |width, height| Rect {
            x: 0,
            y: 0,
            width,
            height,
        };
        // A region that also says it is a window's.
        let mut with_class = region_target("DP-2", RECT);
        with_class.class = "firefox".to_string();
        // A workspace that also has a screen.
        let mut on_a_screen = workspace_target("web");
        on_a_screen.output = "DP-2".to_string();
        // A rectangle on a monitor or a window is not a thing.
        let mut monitor = monitor_target("DP-2");
        monitor.rect = Some(RECT);
        let mut window = window_target("firefox");
        window.rect = Some(RECT);
        let cases = vec![
            // A region without a screen, or with an empty or huge rectangle.
            region_target("", RECT),
            region_target("DP-2", rect(0, 10)),
            region_target("DP-2", rect(10, 0)),
            region_target("DP-2", rect(u32::MAX, 10)),
            region_target("DP-2", rect(10, 1 << 31)),
            with_class,
            // What an older relay may have written for a region: a screen
            // and no rectangle. It cannot be found again as a region.
            Target {
                kind: SOURCE_VIRTUAL,
                output: "DP-2".to_string(),
                class: String::new(),
                name: "DP-2".to_string(),
                rect: None,
            },
            // A workspace with no name.
            workspace_target(""),
            on_a_screen,
            monitor,
            window,
        ];
        for target in cases {
            let t0 = Instant::now();
            let mut kept = Kept::default();
            let granted = grant(
                asked(SOURCE_VIRTUAL | SOURCE_MONITOR, false),
                target.clone(),
                7,
            );
            kept.record(
                APP,
                Origin::Fresh,
                Outcome::Granted(Some((granted, Persist::Always))),
                t0,
                1000,
            );
            assert!(kept.preferences().is_empty(), "{target:?}");
        }
    }

    #[test]
    fn a_region_or_a_workspace_that_is_in_a_file_is_read_back_whole_or_not_at_all() {
        let good = [
            Preference {
                app_id: "a.a".to_string(),
                target: region_target("DP-2", RECT),
                saved_at: 3,
            },
            Preference {
                app_id: "b.b".to_string(),
                target: workspace_target("web"),
                saved_at: 2,
            },
            Preference {
                app_id: "c.c".to_string(),
                target: monitor_target("DP-2"),
                saved_at: 1,
            },
        ];
        let bad = Preference {
            app_id: "d.d".to_string(),
            target: region_target("DP-2", Rect { width: 0, ..RECT }),
            saved_at: 9,
        };
        let kept = bound(good.iter().cloned().chain([bad]).collect());
        assert_eq!(kept, good.to_vec());
    }

    #[test]
    fn the_rectangle_reads_as_plain_numbers() {
        assert_eq!(RECT.text(), "10,20,300,200");
        assert!(RECT.is_valid());
        let most = i32::MAX as u32;
        assert!(Rect {
            x: most,
            y: most,
            width: most,
            height: most
        }
        .is_valid());
        assert!(!Rect {
            width: most + 1,
            ..RECT
        }
        .is_valid());
        assert!(!Rect {
            x: most + 1,
            ..RECT
        }
        .is_valid());
        assert!(!Rect { height: 0, ..RECT }.is_valid());
    }
}
