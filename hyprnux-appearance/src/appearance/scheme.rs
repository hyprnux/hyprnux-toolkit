//! Which scheme (dark or light) Hyprnux renders in right now: the
//! one rule chain every app and the desktop portal share. The appearance's
//! `theme` ([`ThemeMode`]), resolved through the day/night schedule when it
//! is `System` ([`evaluate_daynight`]), then the background, since an
//! opaque enough "Solid color" picks the scheme its text reads on
//! ([`BackgroundMode::scheme`]).
//!
//! [`effective_scheme`] is the whole chain at an instant, for a process that
//! reads `appearance.json` itself (the portal). `hyprnux-ui` runs the same
//! two steps apart ([`requested_dark`] when the appearance or the day/night
//! answer changes, [`BackgroundMode::scheme`] when the background does),
//! because its day/night answer comes from its own subscription.
//!
//! A long-running consumer re-evaluates when one of [`inputs`] changes, and
//! at [`EffectiveScheme::next_transition_unix`] (a `CLOCK_REALTIME` timer,
//! never a polling loop).

use std::path::PathBuf;

#[cfg(target_os = "linux")]
use super::daynight::SystemClock;
use super::daynight::{self, ColorScheme, Evaluation};
#[cfg(target_os = "linux")]
use super::AppearanceModel;
#[cfg(target_os = "linux")]
use super::ThemeSchedule;
use super::{cascade, palette, BackgroundMode, ThemeMode};

/// `HYPRNUX_DAYNIGHT_NOW` — **QA only**: an ISO-8601 UTC instant that
/// [`current_instant`] returns instead of the real clock, so a bench can
/// capture both sides of a day/night transition deterministically (the
/// showcase's `--daynight-now` sets it). Never set by a shipped app.
pub const DAYNIGHT_NOW_ENV: &str = "HYPRNUX_DAYNIGHT_NOW";

/// Whether a QA override makes this process render a theme other than the
/// user's: a frozen day/night instant ([`DAYNIGHT_NOW_ENV`], set at all,
/// valid or not) or a palette read from a fixture rather than the real
/// `palette.json` ([`palette::palette_source_path`], which follows
/// `HYPRNUX_PALETTE_FILE`). A process that publishes something derived from
/// its theme (Settings' contrast score) keeps it local when this holds.
pub fn theme_forced_by_qa_env() -> bool {
    std::env::var_os(DAYNIGHT_NOW_ENV).is_some()
        || palette::palette_source_path() != palette::palette_path()
}

/// "Now", in Unix seconds: the real clock, unless [`DAYNIGHT_NOW_ENV`] holds
/// a valid ISO-8601 UTC instant (QA only).
pub fn current_instant() -> i64 {
    if let Ok(value) = std::env::var(DAYNIGHT_NOW_ENV) {
        match daynight::parse_iso8601_utc_to_unix(&value) {
            Some(unix) => return unix,
            None => eprintln!(
                "hyprnux: {DAYNIGHT_NOW_ENV}={value:?} is not a valid ISO-8601 UTC instant (e.g. \"2026-06-21T21:00:00Z\"); using the real clock instead"
            ),
        }
    }
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// The files the appearance itself is read from: the `appearance.json`
/// cascade tiers ([`cascade::tier_paths`]) and the wallpaper palette
/// (`palette.json`, the accent: the file [`palette::load_palette`] reads, QA
/// override included); the user's files only when the home folder is
/// known. The one list every watcher of the appearance builds
/// on; [`inputs`] adds the timezone.
pub fn appearance_inputs() -> Vec<PathBuf> {
    let mut files = cascade::tier_paths();
    files.extend(palette::palette_source_path());
    files
}

/// Every file whose change can change the effective scheme:
/// [`appearance_inputs`] and `/etc/localtime` (the timezone the day/night
/// schedule runs in), as [`crate::file_watch::TargetsWatch`] follows them:
/// the files may not exist yet, and editors and `timedatectl` replace them
/// rather than write in place.
pub fn inputs() -> Vec<PathBuf> {
    let mut files = appearance_inputs();
    files.push(PathBuf::from("/etc/localtime"));
    files
}

#[cfg(target_os = "linux")]
extern "C" {
    /// POSIX `tzset(3)`: glibc's, which the `libc` crate doesn't bind.
    fn tzset();
}

/// The day/night answer for `schedule` at `now_unix`, against the system
/// timezone and location. Re-reads the timezone first (`tzset`): glibc's
/// `localtime_r` keeps the zone it loaded at startup, so a long-running
/// process would otherwise keep answering in the old zone after
/// `timedatectl set-timezone`.
#[cfg(target_os = "linux")]
pub fn evaluate_daynight(schedule: &ThemeSchedule, now_unix: i64) -> Evaluation {
    // Safety: `tzset` only re-reads `TZ`/`/etc/localtime` into libc's
    // process-wide timezone state; it takes no arguments and returns
    // nothing. `localtime_r`/`mktime` (`SystemClock`) read that state.
    unsafe { tzset() };
    let location = daynight::resolve_location(schedule);
    daynight::evaluate(schedule, location, now_unix, &SystemClock)
}

/// The scheme the appearance's `theme` asks for (`true` = dark), before the
/// background has its say. `System` follows the day/night answer; with none
/// yet, it is [`ColorScheme::default`] (dark).
pub fn requested_dark(theme: ThemeMode, daynight: Option<ColorScheme>) -> bool {
    match theme {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::System => daynight.unwrap_or_default() == ColorScheme::Dark,
    }
}

/// [`effective_scheme`]'s answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectiveScheme {
    /// `true` for dark.
    pub dark: bool,
    /// When re-evaluating could give another answer: the day/night
    /// schedule's next transition, for a `System` theme. `None` when only a
    /// change of [`inputs`] can change it.
    pub next_transition_unix: Option<i64>,
}

/// The scheme Hyprnux renders in at `now_unix` (usually
/// [`current_instant`]), from an already loaded appearance
/// (`cascade::load()`).
#[cfg(target_os = "linux")]
pub fn effective_scheme<P>(appearance: &AppearanceModel<P>, now_unix: i64) -> EffectiveScheme {
    let daynight = (appearance.theme == ThemeMode::System)
        .then(|| evaluate_daynight(&appearance.theme_schedule, now_unix));
    resolve_scheme(appearance.theme, daynight, &appearance.background)
}

/// [`effective_scheme`]'s pure part: `daynight` is the schedule's answer
/// (read only for a `System` theme).
pub fn resolve_scheme(
    theme: ThemeMode,
    daynight: Option<Evaluation>,
    background: &BackgroundMode,
) -> EffectiveScheme {
    let daynight = daynight.filter(|_| theme == ThemeMode::System);
    let requested = requested_dark(theme, daynight.map(|e| e.scheme));
    EffectiveScheme {
        dark: background.scheme(requested),
        next_transition_unix: daynight.and_then(|e| e.next_transition_unix),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::appearance::LiquidPresetName;

    fn evaluation(scheme: ColorScheme) -> Evaluation {
        Evaluation {
            scheme,
            next_transition_unix: Some(1_000),
        }
    }

    const PRESET: BackgroundMode = BackgroundMode::LiquidPreset {
        preset: LiquidPresetName::Frosted,
    };

    #[test]
    fn a_fixed_theme_ignores_the_schedule() {
        let light_night = resolve_scheme(
            ThemeMode::Light,
            Some(evaluation(ColorScheme::Dark)),
            &PRESET,
        );
        assert_eq!(
            light_night,
            EffectiveScheme {
                dark: false,
                next_transition_unix: None
            }
        );
        assert!(resolve_scheme(ThemeMode::Dark, None, &PRESET).dark);
    }

    #[test]
    fn system_follows_the_schedule_and_reports_its_next_transition() {
        let day = resolve_scheme(
            ThemeMode::System,
            Some(evaluation(ColorScheme::Light)),
            &PRESET,
        );
        assert_eq!(
            day,
            EffectiveScheme {
                dark: false,
                next_transition_unix: Some(1_000)
            }
        );
        // No answer yet: dark, the ColorScheme default.
        assert!(resolve_scheme(ThemeMode::System, None, &PRESET).dark);
    }

    #[test]
    fn an_opaque_light_solid_color_makes_a_dark_request_light() {
        let white = BackgroundMode::Custom {
            color: "#FFFFFF".to_string(),
            alpha: 1.0,
        };
        assert!(!resolve_scheme(ThemeMode::Dark, None, &white).dark);
        // Too translucent to decide: the request stands.
        let faint = BackgroundMode::Custom {
            color: "#FFFFFF".to_string(),
            alpha: 0.2,
        };
        assert!(resolve_scheme(ThemeMode::Dark, None, &faint).dark);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn inputs_cover_the_cascade_the_palette_and_the_timezone() {
        let _env = crate::testing::env_lock();
        let appearance = appearance_inputs();
        assert_eq!(appearance.len(), 5);
        assert!(cascade::tier_paths()
            .iter()
            .all(|tier| appearance.contains(tier)));
        let inputs = inputs();
        assert_eq!(inputs[..5], appearance[..]);
        assert_eq!(inputs.len(), 6);
        assert!(inputs.contains(&cascade::user_path().unwrap()));
        assert!(inputs.contains(&palette::palette_source_path().unwrap()));
        assert!(inputs.contains(&PathBuf::from("/etc/localtime")));
    }

    /// With no home folder known, the watchers follow the system files
    /// only: no user tier, no palette in a shared stand-in folder.
    #[cfg(target_os = "linux")]
    #[test]
    fn with_no_home_the_inputs_are_the_system_files() {
        let _env = crate::testing::env_lock();
        crate::xdg::without_home(|| {
            let appearance = appearance_inputs();
            assert_eq!(
                appearance,
                [cascade::legacy_system_path(), cascade::system_path()]
            );
            assert_eq!(inputs().last(), Some(&PathBuf::from("/etc/localtime")));
        });
    }
}
