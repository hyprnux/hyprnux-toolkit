//! The resume decision and what a user's choice leaves behind: pure logic,
//! no D-Bus, no file, no clock of its own (the caller passes `now`).
//!
//! Two memories, both keyed by the app id the portal frontend gives the
//! backend:
//!
//! - the same gesture: the choice a user made a moment ago, kept in memory
//!   for [`GESTURE_WINDOW`] only. A browser opens two or three sessions for
//!   one share; the later ones are the same gesture and need no picker.
//! - the remembered choice: the backend handed back restore data with
//!   `persist_mode` 2, which only happens when the user ticked "remember".
//!   It is kept until revoked (the caller writes it to a file).
//!
//! Nothing here is ever kept or replayed for an empty or malformed app id,
//! for another source type than the one that was granted, or for a request
//! with other `types` or `multiple` than the one the user answered.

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
/// Most remembered apps (the oldest choice goes first).
pub const MAX_REMEMBERED: usize = 64;
/// Longest app id taken in (a desktop file id is far shorter).
pub const MAX_APP_ID_LEN: usize = 255;
/// Largest opaque restore payload kept, in bytes.
pub const MAX_RESTORE_DATA: usize = 1024;
/// Longest provider name or readable target name kept.
pub const MAX_PROVIDER_LEN: usize = 64;
pub const MAX_TARGET_NAME_LEN: usize = 128;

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
/// version of its private format and the serialized private payload. The
/// relay never reads inside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restore {
    pub provider: String,
    pub version: u32,
    pub data: Vec<u8>,
}

/// What a user's choice granted: the question that was answered, the one
/// source it picked, and what the backend gave to get it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    pub asked: Asked,
    /// One of the three source types, exactly one bit.
    pub target_type: u32,
    /// Readable, best effort, may be empty.
    pub target_name: String,
    pub restore: Restore,
}

impl Grant {
    /// Whether this grant may answer `asked`: the very same question, a
    /// single granted type, and that type is among those asked. A wider
    /// request never matches (it would hand out more than was granted).
    pub fn covers(&self, asked: Asked) -> bool {
        asked.is_valid()
            && asked == self.asked
            && is_one_known_type(self.target_type)
            && asked.types & self.target_type != 0
    }
}

/// A choice the user asked to keep (the file's entry).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remembered {
    pub app_id: String,
    pub grant: Grant,
    /// Unix seconds, for display and for evicting the oldest.
    pub saved_at: u64,
}

#[derive(Clone, Debug)]
struct Gesture {
    grant: Grant,
    at: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    SameGesture,
    Remembered,
}

/// Why the picker is left to show (or the backend to decide).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    NoAppId,
    UntrustedAppId,
    /// The app already brings restore data of its own: forwarded untouched.
    AppBringsRestore,
    NothingKept,
    DifferentRequest,
    TooOld,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Ask(Why),
    Replay { source: Source, restore: Restore },
}

/// How a `SelectSources` was served, which says what its `Start` may teach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Nothing replayed: whatever comes back is the user's own choice.
    Fresh,
    /// The app brought restore data. Its consent is the portal's: nothing is
    /// learned from it.
    AppRestore,
    /// The relay replayed a kept choice.
    Replay(Source),
}

/// How long the backend says a choice lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Persist {
    Never,
    /// Transient: usable for the same gesture, never written down.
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
    /// usable: one stream of a known type with restore data.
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
    remembered: Vec<Remembered>,
}

/// `entries` made safe to keep: trusted app ids, one entry per app (the
/// newest), granted types sane, at most [`MAX_REMEMBERED`] (the newest).
pub fn bound(mut entries: Vec<Remembered>) -> Vec<Remembered> {
    entries.retain(|e| {
        is_trusted_app_id(&e.app_id)
            && e.grant.asked.is_valid()
            && is_one_known_type(e.grant.target_type)
            && e.grant.asked.types & e.grant.target_type != 0
            && !e.grant.restore.provider.is_empty()
            && e.grant.restore.provider.len() <= MAX_PROVIDER_LEN
            && e.grant.restore.data.len() <= MAX_RESTORE_DATA
            && e.grant.target_name.len() <= MAX_TARGET_NAME_LEN
    });
    // Newest first, so a duplicate app keeps its latest choice.
    entries.sort_by(|a, b| b.saved_at.cmp(&a.saved_at).then(a.app_id.cmp(&b.app_id)));
    let mut seen = std::collections::HashSet::new();
    entries.retain(|e| seen.insert(e.app_id.clone()));
    entries.truncate(MAX_REMEMBERED);
    entries
}

impl Kept {
    pub fn from_remembered(entries: Vec<Remembered>) -> Self {
        Self {
            gestures: HashMap::new(),
            remembered: bound(entries),
        }
    }

    pub fn remembered(&self) -> &[Remembered] {
        &self.remembered
    }

    /// What to do with a `SelectSources` from `app_id` asking `asked`.
    /// `brings_restore`: the app (through the portal) already sent restore
    /// data, which the backend handles on its own.
    pub fn decide(
        &self,
        app_id: &str,
        asked: Asked,
        brings_restore: bool,
        now: Instant,
    ) -> Verdict {
        if app_id.is_empty() {
            return Verdict::Ask(Why::NoAppId);
        }
        if !is_trusted_app_id(app_id) {
            return Verdict::Ask(Why::UntrustedAppId);
        }
        if brings_restore {
            return Verdict::Ask(Why::AppBringsRestore);
        }
        if !asked.is_valid() {
            return Verdict::Ask(Why::DifferentRequest);
        }
        let mut why = Why::NothingKept;
        if let Some(gesture) = self.gestures.get(app_id) {
            if now.saturating_duration_since(gesture.at) >= GESTURE_WINDOW {
                why = Why::TooOld;
            } else if !gesture.grant.covers(asked) {
                why = Why::DifferentRequest;
            } else {
                return Verdict::Replay {
                    source: Source::SameGesture,
                    restore: gesture.grant.restore.clone(),
                };
            }
        }
        if let Some(entry) = self.remembered.iter().find(|e| e.app_id == app_id) {
            if entry.grant.covers(asked) {
                return Verdict::Replay {
                    source: Source::Remembered,
                    restore: entry.grant.restore.clone(),
                };
            }
            why = Why::DifferentRequest;
        }
        Verdict::Ask(why)
    }

    /// Learn from a `Start` of `app_id` that was served as `origin` and ended
    /// in `outcome`. Returns whether the remembered list changed (the caller
    /// writes the file then). `wall` is the clock in unix seconds.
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
            (_, Outcome::NoAnswer) | (Origin::AppRestore, _) => false,
            (Origin::Fresh, Outcome::Granted(Some((grant, persist)))) => match persist {
                Persist::Never => false,
                Persist::Session => {
                    self.put_gesture(app_id, grant, now);
                    false
                }
                Persist::Always => {
                    self.put_gesture(app_id, grant.clone(), now);
                    self.put_remembered(app_id, grant, wall);
                    true
                }
            },
            // A choice that left nothing usable, or a cancel: nothing kept.
            (Origin::Fresh, _) => false,
            (Origin::Replay(_), Outcome::Granted(Some((grant, _)))) => self.refresh(app_id, &grant),
            (Origin::Replay(_), Outcome::Granted(None)) => false,
            // The backend refused or the target is gone: forget it, so the
            // next request meets the picker.
            (Origin::Replay(_), Outcome::Cancelled | Outcome::Refused) => {
                self.gestures.remove(app_id);
                let before = self.remembered.len();
                self.remembered.retain(|e| e.app_id != app_id);
                self.remembered.len() != before
            }
        }
    }

    /// Forget everything kept for `app_id`; true when a remembered entry went.
    pub fn revoke(&mut self, app_id: &str) -> bool {
        self.gestures.remove(app_id);
        let before = self.remembered.len();
        self.remembered.retain(|e| e.app_id != app_id);
        self.remembered.len() != before
    }

    /// Forget everything; the number of remembered entries that went.
    pub fn revoke_all(&mut self) -> usize {
        self.gestures.clear();
        let count = self.remembered.len();
        self.remembered.clear();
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

    fn put_remembered(&mut self, app_id: &str, grant: Grant, wall: u64) {
        self.remembered.retain(|e| e.app_id != app_id);
        self.remembered.push(Remembered {
            app_id: app_id.to_string(),
            grant,
            saved_at: wall,
        });
        self.remembered = bound(std::mem::take(&mut self.remembered));
    }

    /// A replay's `Start` came back with fresh restore data (the backend
    /// rotates it): keep the new data under the same grant, and the same
    /// dates. Only for the very same question and target.
    fn refresh(&mut self, app_id: &str, grant: &Grant) -> bool {
        if let Some(gesture) = self.gestures.get_mut(app_id) {
            if gesture.grant.asked == grant.asked && gesture.grant.target_type == grant.target_type
            {
                gesture.grant.restore = grant.restore.clone();
            }
        }
        match self.remembered.iter_mut().find(|e| e.app_id == app_id) {
            Some(entry)
                if entry.grant.asked == grant.asked
                    && entry.grant.target_type == grant.target_type
                    && entry.grant.restore != grant.restore =>
            {
                entry.grant.restore = grant.restore.clone();
                true
            }
            _ => false,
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

    fn grant(asked: Asked, target_type: u32, tag: u8) -> Grant {
        Grant {
            asked,
            target_type,
            target_name: "DP-2".to_string(),
            restore: restore(tag),
        }
    }

    fn monitor_grant() -> Grant {
        grant(asked(SOURCE_MONITOR, false), SOURCE_MONITOR, 1)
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

    fn replayed(verdict: &Verdict) -> Option<(Source, u8)> {
        match verdict {
            Verdict::Replay { source, restore } => Some((*source, restore.data[0])),
            Verdict::Ask(_) => None,
        }
    }

    // -- the decision table --

    #[test]
    fn same_gesture_replays_within_the_window_and_not_after() {
        let t0 = Instant::now();
        let kept = kept_after_choice(Persist::Session, t0);
        let ask = asked(SOURCE_MONITOR, false);
        let early = kept.decide(APP, ask, false, at(t0, 1));
        assert_eq!(replayed(&early), Some((Source::SameGesture, 1)));
        let edge = kept.decide(
            APP,
            ask,
            false,
            t0 + GESTURE_WINDOW - Duration::from_millis(1),
        );
        assert_eq!(replayed(&edge), Some((Source::SameGesture, 1)));
        assert_eq!(
            kept.decide(APP, ask, false, t0 + GESTURE_WINDOW),
            Verdict::Ask(Why::TooOld)
        );
        assert_eq!(
            kept.decide(APP, ask, false, at(t0, 3600)),
            Verdict::Ask(Why::TooOld)
        );
    }

    #[test]
    fn a_transient_choice_is_never_written_down() {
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
        assert!(kept.remembered().is_empty());
    }

    #[test]
    fn a_remembered_choice_replays_until_revoked() {
        let t0 = Instant::now();
        let mut kept = kept_after_choice(Persist::Always, t0);
        assert_eq!(kept.remembered().len(), 1);
        assert_eq!(kept.remembered()[0].saved_at, 1000);
        let ask = asked(SOURCE_MONITOR, false);
        // Long after the gesture window: the remembered one answers.
        let late = kept.decide(APP, ask, false, at(t0, 86_400));
        assert_eq!(replayed(&late), Some((Source::Remembered, 1)));
        assert!(kept.revoke(APP));
        assert_eq!(
            kept.decide(APP, ask, false, at(t0, 86_401)),
            Verdict::Ask(Why::NothingKept)
        );
        assert!(!kept.revoke(APP));
    }

    #[test]
    fn restart_keeps_only_what_was_remembered() {
        let t0 = Instant::now();
        let kept = kept_after_choice(Persist::Always, t0);
        let reloaded = Kept::from_remembered(kept.remembered().to_vec());
        let ask = asked(SOURCE_MONITOR, false);
        // The gesture is gone with the process; the remembered choice stays.
        let verdict = reloaded.decide(APP, ask, false, t0);
        assert_eq!(replayed(&verdict), Some((Source::Remembered, 1)));
    }

    #[test]
    fn no_app_id_and_untrusted_app_ids_never_replay_nor_learn() {
        let t0 = Instant::now();
        let ask = asked(SOURCE_MONITOR, false);
        let kept = kept_after_choice(Persist::Always, t0);
        assert_eq!(kept.decide("", ask, false, t0), Verdict::Ask(Why::NoAppId));
        let long = "x".repeat(256);
        for bad in ["../x", "a b", "a/b", ".hidden", "é", "a\nb", long.as_str()] {
            assert_eq!(
                kept.decide(bad, ask, false, t0),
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
        assert!(learner.remembered().is_empty());
        assert_eq!(
            learner.decide(APP, ask, false, t0),
            Verdict::Ask(Why::NothingKept)
        );
    }

    #[test]
    fn other_types_or_multiple_are_asked_again() {
        let t0 = Instant::now();
        let kept = kept_after_choice(Persist::Always, t0);
        for other in [
            asked(SOURCE_WINDOW, false),
            asked(SOURCE_MONITOR | SOURCE_WINDOW, false),
            asked(SOURCE_MONITOR, true),
            asked(SOURCE_VIRTUAL, false),
        ] {
            assert_eq!(
                kept.decide(APP, other, false, at(t0, 1)),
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
            Outcome::Granted(Some((grant(wide, SOURCE_MONITOR, 7), Persist::Always))),
            t0,
            5,
        );
        assert_eq!(
            replayed(&kept.decide(APP, wide, false, at(t0, 60))),
            Some((Source::Remembered, 7))
        );
        assert_eq!(
            kept.decide(APP, asked(SOURCE_WINDOW, false), false, at(t0, 60)),
            Verdict::Ask(Why::DifferentRequest)
        );
        // A grant that is not exactly one known type never covers anything.
        for bad_target in [0, 3, 8, 7] {
            let g = grant(wide, bad_target, 1);
            assert!(!g.covers(wide), "{bad_target}");
        }
        // A target outside the question never covers it.
        assert!(!grant(asked(SOURCE_WINDOW, false), SOURCE_MONITOR, 1)
            .covers(asked(SOURCE_WINDOW, false)));
        // Malformed questions never match.
        for bad in [Asked::INVALID, asked(8, false), asked(15, false)] {
            assert!(!monitor_grant().covers(bad), "{bad:?}");
            assert_eq!(
                kept.decide(APP, bad, false, at(t0, 1)),
                Verdict::Ask(Why::DifferentRequest)
            );
        }
    }

    #[test]
    fn an_app_that_brings_its_own_restore_data_is_left_alone() {
        let t0 = Instant::now();
        let kept = kept_after_choice(Persist::Always, t0);
        assert_eq!(
            kept.decide(APP, asked(SOURCE_MONITOR, false), true, at(t0, 1)),
            Verdict::Ask(Why::AppBringsRestore)
        );
        // And nothing is learned from such a session.
        let mut learner = Kept::default();
        assert!(!learner.record(
            APP,
            Origin::AppRestore,
            Outcome::Granted(Some((monitor_grant(), Persist::Always))),
            t0,
            1,
        ));
        assert!(learner.remembered().is_empty());
    }

    #[test]
    fn a_user_cancel_is_never_memorized() {
        let t0 = Instant::now();
        let mut kept = Kept::default();
        assert!(!kept.record(APP, Origin::Fresh, Outcome::Cancelled, t0, 1));
        assert!(!kept.record(APP, Origin::Fresh, Outcome::Refused, t0, 1));
        assert!(!kept.record(APP, Origin::Fresh, Outcome::Granted(None), t0, 1));
        assert_eq!(
            kept.decide(APP, asked(SOURCE_MONITOR, false), false, t0),
            Verdict::Ask(Why::NothingKept)
        );
        // A cancel does not erase an older remembered choice either.
        let mut kept = kept_after_choice(Persist::Always, t0);
        assert!(!kept.record(APP, Origin::Fresh, Outcome::Cancelled, at(t0, 100), 2));
        assert_eq!(kept.remembered().len(), 1);
    }

    #[test]
    fn a_choice_with_no_usable_data_leaves_nothing_to_replay() {
        // The backend returned no restore data (the user did not ask to
        // remember): the next session meets the picker.
        let t0 = Instant::now();
        let mut kept = Kept::default();
        kept.record(APP, Origin::Fresh, Outcome::Granted(None), t0, 1);
        assert_eq!(
            kept.decide(APP, asked(SOURCE_MONITOR, false), false, at(t0, 1)),
            Verdict::Ask(Why::NothingKept)
        );
        // Mode 0 from the backend keeps nothing either.
        let mut kept = Kept::default();
        kept.record(
            APP,
            Origin::Fresh,
            Outcome::Granted(Some((monitor_grant(), Persist::Never))),
            t0,
            1,
        );
        assert_eq!(
            kept.decide(APP, asked(SOURCE_MONITOR, false), false, at(t0, 1)),
            Verdict::Ask(Why::NothingKept)
        );
    }

    #[test]
    fn a_refused_replay_erases_the_entries_so_the_picker_shows() {
        let t0 = Instant::now();
        for refusal in [Outcome::Refused, Outcome::Cancelled] {
            let mut kept = kept_after_choice(Persist::Always, t0);
            let changed = kept.record(
                APP,
                Origin::Replay(Source::SameGesture),
                refusal,
                at(t0, 1),
                2,
            );
            assert!(changed, "the file must be rewritten");
            assert!(kept.remembered().is_empty());
            assert_eq!(
                kept.decide(APP, asked(SOURCE_MONITOR, false), false, at(t0, 2)),
                Verdict::Ask(Why::NothingKept)
            );
        }
    }

    #[test]
    fn no_answer_from_the_backend_changes_nothing() {
        let t0 = Instant::now();
        let mut kept = kept_after_choice(Persist::Always, t0);
        for origin in [
            Origin::Fresh,
            Origin::Replay(Source::Remembered),
            Origin::AppRestore,
        ] {
            assert!(!kept.record(APP, origin, Outcome::NoAnswer, at(t0, 1), 2));
        }
        assert_eq!(kept.remembered().len(), 1);
        assert_eq!(
            replayed(&kept.decide(APP, asked(SOURCE_MONITOR, false), false, at(t0, 1))),
            Some((Source::SameGesture, 1))
        );
    }

    #[test]
    fn a_replay_neither_extends_the_window_nor_the_dates() {
        let t0 = Instant::now();
        let mut kept = kept_after_choice(Persist::Always, t0);
        // A replay at +4 s succeeds and brings rotated data.
        let rotated = grant(asked(SOURCE_MONITOR, false), SOURCE_MONITOR, 9);
        let changed = kept.record(
            APP,
            Origin::Replay(Source::SameGesture),
            Outcome::Granted(Some((rotated, Persist::Always))),
            at(t0, 4),
            2000,
        );
        assert!(changed, "the remembered data rotated");
        assert_eq!(kept.remembered()[0].saved_at, 1000);
        assert_eq!(kept.remembered()[0].grant.restore.data[0], 9);
        // The window still ends 5 s after the user's choice.
        assert_eq!(
            replayed(&kept.decide(APP, asked(SOURCE_MONITOR, false), false, at(t0, 4))),
            Some((Source::SameGesture, 9))
        );
        assert_eq!(
            replayed(&kept.decide(APP, asked(SOURCE_MONITOR, false), false, at(t0, 6))),
            Some((Source::Remembered, 9))
        );
        // The same data again is no change.
        let same = grant(asked(SOURCE_MONITOR, false), SOURCE_MONITOR, 9);
        assert!(!kept.record(
            APP,
            Origin::Replay(Source::Remembered),
            Outcome::Granted(Some((same, Persist::Always))),
            at(t0, 7),
            3,
        ));
    }

    #[test]
    fn rotated_data_for_another_target_is_not_taken() {
        let t0 = Instant::now();
        let mut kept = kept_after_choice(Persist::Always, t0);
        let other = grant(asked(SOURCE_MONITOR, false), SOURCE_WINDOW, 9);
        assert!(!kept.record(
            APP,
            Origin::Replay(Source::Remembered),
            Outcome::Granted(Some((other, Persist::Always))),
            at(t0, 1),
            2,
        ));
        assert_eq!(kept.remembered()[0].grant.restore.data[0], 1);
    }

    #[test]
    fn a_new_choice_replaces_the_remembered_one_of_the_same_app() {
        let t0 = Instant::now();
        let mut kept = kept_after_choice(Persist::Always, t0);
        let newer = grant(asked(SOURCE_WINDOW, false), SOURCE_WINDOW, 5);
        assert!(kept.record(
            APP,
            Origin::Fresh,
            Outcome::Granted(Some((newer, Persist::Always))),
            at(t0, 100),
            2000,
        ));
        assert_eq!(kept.remembered().len(), 1);
        assert_eq!(kept.remembered()[0].grant.target_type, SOURCE_WINDOW);
        assert_eq!(kept.remembered()[0].saved_at, 2000);
    }

    #[test]
    fn apps_do_not_share_choices() {
        let t0 = Instant::now();
        let kept = kept_after_choice(Persist::Always, t0);
        assert_eq!(
            kept.decide("org.example.Other", asked(SOURCE_MONITOR, false), false, t0),
            Verdict::Ask(Why::NothingKept)
        );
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
        assert!(kept.remembered().is_empty());
        assert_eq!(kept.revoke_all(), 0);
        assert_eq!(
            kept.decide("a.b", asked(SOURCE_MONITOR, false), false, t0),
            Verdict::Ask(Why::NothingKept)
        );
    }

    // -- bounds --

    #[test]
    fn remembered_entries_are_bounded_and_the_oldest_goes_first() {
        let t0 = Instant::now();
        let mut kept = Kept::default();
        for i in 0..(MAX_REMEMBERED + 10) {
            kept.record(
                &format!("app.n{i}"),
                Origin::Fresh,
                Outcome::Granted(Some((monitor_grant(), Persist::Always))),
                t0,
                i as u64,
            );
        }
        assert_eq!(kept.remembered().len(), MAX_REMEMBERED);
        assert!(kept.remembered().iter().all(|e| e.saved_at >= 10));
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
        let good = |app: &str, saved_at: u64| Remembered {
            app_id: app.to_string(),
            grant: monitor_grant(),
            saved_at,
        };
        let mut oversized = good("big.one", 1);
        oversized.grant.restore.data = vec![0; MAX_RESTORE_DATA + 1];
        let mut bad_target = good("bad.target", 1);
        bad_target.grant.target_type = 3;
        let mut no_provider = good("no.provider", 1);
        no_provider.grant.restore.provider.clear();
        let kept = bound(vec![
            good("a.b", 1),
            good("a.b", 5),
            good("", 1),
            good("../x", 1),
            oversized,
            bad_target,
            no_provider,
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
}
