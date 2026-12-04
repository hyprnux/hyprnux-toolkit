//! Pure day/night computation backing [`ThemeMode::System`](super::ThemeMode::System)
//! (see `docs/auto-theme-daynight-plan.md`) — no I/O beyond the two
//! read-only lookups in [`auto_location`], no iced, no threads. Everything
//! here is a plain function of its inputs, unit-tested directly; the
//! runtime wiring (the background thread, the timerfd, the filesystem
//! watch) lives in [`super::system_theme`].
//!
//! Three independent pieces, composed by [`evaluate`]:
//!
//! 1. **Zone lookup** ([`auto_location`]/[`parse_zone_tab`]/
//!    [`zone_from_localtime_link`]) — turns the system's own timezone
//!    (`/etc/localtime`) into a representative `(lat, lon)`, with zero
//!    external services: `readlink`, then `tzdata`'s own
//!    `zone1970.tab`/`zone.tab`.
//! 2. **Sunrise/sunset** ([`sun_times`]) — the NOAA Solar Calculator
//!    spreadsheet's closed-form formulas, hand-written (deliberately not
//!    the `sunrise` crate or `chrono`, to keep the crate's dependencies
//!    small).
//! 3. **Schedule evaluation** ([`evaluate`]) — turns a
//!    [`super::ThemeSchedule`] plus a resolved location and "now" into a
//!    dark/light answer and the next instant that answer changes, so a
//!    caller can sleep exactly that long instead of polling.
//!
//! [`LocalClock`] abstracts "what's the local wall-clock time" so
//! [`evaluate`] itself needs no libc/timezone-database access: production
//! code uses [`SystemClock`] (`libc::localtime_r`/`mktime`, DST-aware);
//! tests use a fixed-offset stand-in (see this module's own `tests`).

use std::collections::HashMap;
use std::path::Path;
#[cfg(unix)]
use std::sync::OnceLock;

use super::{ScheduleMode, ThemeSchedule};

// ---------------------------------------------------------------------
// Color scheme
// ---------------------------------------------------------------------

/// The resolved system color scheme. Unlike a tri-state preference, this
/// has no "no preference" state: [`super::ThemeMode::System`] needs one
/// concrete answer to apply, and `Dark` is the documented fallback (e.g.
/// [`super::ScheduleLocation::Auto`] failing to resolve *and* falling through to
/// [`evaluate`]'s customTimes-default path still always produces a
/// concrete `Dark`/`Light`, never a third state).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColorScheme {
    #[default]
    Dark,
    Light,
}

// ---------------------------------------------------------------------
// Zone lookup
// ---------------------------------------------------------------------

/// Parses a `zone1970.tab`/`zone.tab`-formatted file into `{zone name ->
/// (lat, lon)}`. Tab-separated columns, `#`-prefixed comment lines and
/// blank lines skipped; column 1 (0-indexed) is the ISO 6709 coordinate
/// (`±DDMM±DDDMM` or the seconds-precision `±DDMMSS±DDDMMSS`), column 2 is
/// the zone name. A line whose coordinate doesn't parse is skipped (that
/// zone is simply absent from the result) rather than aborting the whole
/// file.
pub fn parse_zone_tab(text: &str) -> HashMap<String, (f64, f64)> {
    let mut map = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut cols = line.split('\t');
        let Some(_code) = cols.next() else { continue };
        let Some(coord) = cols.next() else { continue };
        let Some(name) = cols.next() else { continue };
        if let Some(coords) = parse_iso6709(coord) {
            map.insert(name.to_string(), coords);
        }
    }
    map
}

/// Parses one ISO 6709 coordinate pair (`±DDMM±DDDMM` or
/// `±DDMMSS±DDDMMSS`, no separator between the latitude and longitude
/// parts) into `(lat, lon)` degrees. `None` on any shape this doesn't
/// recognize.
fn parse_iso6709(coord: &str) -> Option<(f64, f64)> {
    let bytes = coord.as_bytes();
    if bytes.is_empty() || (bytes[0] != b'+' && bytes[0] != b'-') {
        return None;
    }
    // The longitude part starts at the second `+`/`-` sign, searched from
    // index 1 so the leading sign itself isn't matched.
    let second_sign = coord.get(1..)?.find(['+', '-']).map(|i| i + 1)?;
    let lat = parse_dms(&coord[..second_sign], 2)?;
    let lon = parse_dms(&coord[second_sign..], 3)?;
    Some((lat, lon))
}

/// Parses one signed degrees/minutes[/seconds] component. `deg_digits` is
/// `2` for a latitude (`DD`) or `3` for a longitude (`DDD`); the remaining
/// digits after the sign and the degree field must be exactly `MM` (basic
/// form) or `MMSS` (seconds-precision form).
fn parse_dms(s: &str, deg_digits: usize) -> Option<f64> {
    let sign = if s.starts_with('-') { -1.0 } else { 1.0 };
    let digits = s.get(1..)?;
    let deg: f64 = digits.get(..deg_digits)?.parse().ok()?;
    match digits.len() - deg_digits {
        2 => {
            let min: f64 = digits.get(deg_digits..deg_digits + 2)?.parse().ok()?;
            Some(sign * (deg + min / 60.0))
        }
        4 => {
            let min: f64 = digits.get(deg_digits..deg_digits + 2)?.parse().ok()?;
            let sec: f64 = digits.get(deg_digits + 2..deg_digits + 4)?.parse().ok()?;
            Some(sign * (deg + min / 60.0 + sec / 3600.0))
        }
        _ => None,
    }
}

/// The IANA zone name a `/etc/localtime` symlink target names, e.g.
/// `/usr/share/zoneinfo/Europe/Paris` (or `../usr/share/zoneinfo/Europe/Paris`,
/// a relative-link form some distros use) -> `Europe/Paris`. `None` if
/// `target` doesn't contain a `zoneinfo/` path segment at all, or names
/// nothing after it.
pub fn zone_from_localtime_link(target: &Path) -> Option<String> {
    let s = target.to_str()?;
    let idx = s.find("zoneinfo/")?;
    let rest = &s[idx + "zoneinfo/".len()..];
    (!rest.is_empty()).then(|| rest.to_string())
}

/// The parsed `zone1970.tab`/`zone.tab` table, loaded at most once per
/// process (parsing it is the expensive part; `/etc/localtime` itself is
/// re-read fresh on every [`auto_location`] call, since *that* can change
/// live — e.g. a user changing timezone — without a restart).
#[cfg(unix)]
static ZONE_TABLE: OnceLock<HashMap<String, (f64, f64)>> = OnceLock::new();

#[cfg(unix)]
fn load_zone_table() -> HashMap<String, (f64, f64)> {
    for path in [
        "/usr/share/zoneinfo/zone1970.tab",
        "/usr/share/zoneinfo/zone.tab",
    ] {
        if let Ok(text) = std::fs::read_to_string(path) {
            let table = parse_zone_tab(&text);
            if !table.is_empty() {
                return table;
            }
        }
    }
    HashMap::new()
}

/// Derives `(lat, lon)` from the system's own timezone, with zero external
/// services: `readlink /etc/localtime` -> IANA zone name
/// ([`zone_from_localtime_link`]) -> `zone1970.tab`/`zone.tab` lookup
/// ([`parse_zone_tab`], cached in [`ZONE_TABLE`]). `None` if `/etc/localtime`
/// isn't a symlink into `zoneinfo/` (e.g. it's a copied file, as some
/// minimal containers ship), names a zone with no `zone1970.tab`/`zone.tab`
/// entry (`UTC`, most `Etc/*` zones), or neither tab file is readable at
/// all. This is [`super::ScheduleLocation::Auto`]'s resolution — see
/// [`evaluate`]'s doc for what happens when this returns `None`.
#[cfg(unix)]
pub fn auto_location() -> Option<(f64, f64)> {
    let target = std::fs::read_link("/etc/localtime").ok()?;
    let zone = zone_from_localtime_link(&target)?;
    let table = ZONE_TABLE.get_or_init(load_zone_table);
    table.get(&zone).copied()
}

/// [`auto_location`] where there is no `/etc/localtime` and nothing of the system is read: no location, so a schedule
/// without manual coordinates falls back to [`evaluate`]'s fixed times (dark from 19:00 to 07:00, local time).
#[cfg(not(unix))]
pub fn auto_location() -> Option<(f64, f64)> {
    None
}

/// `schedule`'s effective location, resolved to an actual coordinate pair —
/// [`ThemeSchedule::manual_coordinates`] when it's `Some` (an in-range
/// manual override), else [`auto_location`] (covering both
/// [`super::ScheduleLocation::Auto`] and a manual override that degrades to
/// "use auto" — missing/out-of-range `lat`/`lon`, see that method's own
/// doc).
pub fn resolve_location(schedule: &ThemeSchedule) -> Option<(f64, f64)> {
    schedule.manual_coordinates().or_else(auto_location)
}

// ---------------------------------------------------------------------
// NOAA sunrise/sunset
// ---------------------------------------------------------------------

/// [`sun_times`]'s result for one date/location.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SunTimes {
    /// `sunrise_min_utc`/`sunset_min_utc` are minutes from `00:00 UTC` of
    /// the requested date — **may fall outside `0..1440`** (a location far
    /// enough from `lon`'s own UTC offset can have its sunrise/sunset land
    /// on the adjacent UTC calendar day).
    Normal {
        sunrise_min_utc: f64,
        sunset_min_utc: f64,
    },
    /// The sun never rises this date at this latitude.
    PolarNight,
    /// The sun never sets this date at this latitude.
    PolarDay,
}

fn deg2rad(d: f64) -> f64 {
    d * std::f64::consts::PI / 180.0
}

fn rad2deg(r: f64) -> f64 {
    r * 180.0 / std::f64::consts::PI
}

/// Julian Day Number at `12:00 UTC` of the given Gregorian calendar date
/// (Meeus, *Astronomical Algorithms* ch. 7 — valid for any date after the
/// 1582-10-15 Gregorian reform, which covers every real-world use here).
fn julian_day_noon_utc(year: i32, month: u32, day: u32) -> f64 {
    let (y, m) = if month <= 2 {
        (year - 1, month + 12)
    } else {
        (year, month)
    };
    let a = (y as f64 / 100.0).floor();
    let b = 2.0 - a + (a / 4.0).floor();
    let jd_0h = (365.25 * (y as f64 + 4716.0)).floor() + (30.6001 * (m as f64 + 1.0)).floor()
        - 1524.5
        + day as f64
        + b;
    jd_0h + 0.5 // shift from 0h UTC to noon UTC
}

fn geom_mean_long_sun_deg(t: f64) -> f64 {
    let l0 = (280.46646 + t * (36000.76983 + t * 0.0003032)) % 360.0;
    if l0 < 0.0 {
        l0 + 360.0
    } else {
        l0
    }
}

fn geom_mean_anomaly_sun_deg(t: f64) -> f64 {
    357.52911 + t * (35999.05029 - 0.0001537 * t)
}

fn eccentricity_earth_orbit(t: f64) -> f64 {
    0.016708634 - t * (0.000042037 + 0.0000001267 * t)
}

fn sun_eq_of_center_deg(t: f64, m_deg: f64) -> f64 {
    let m = deg2rad(m_deg);
    m.sin() * (1.914602 - t * (0.004817 + 0.000014 * t))
        + (2.0 * m).sin() * (0.019993 - 0.000101 * t)
        + (3.0 * m).sin() * 0.000289
}

fn mean_obliquity_ecliptic_deg(t: f64) -> f64 {
    23.0 + (26.0 + (21.448 - t * (46.815 + t * (0.00059 - t * 0.001813))) / 60.0) / 60.0
}

fn obliquity_correction_deg(t: f64, omega_deg: f64) -> f64 {
    mean_obliquity_ecliptic_deg(t) + 0.00256 * deg2rad(omega_deg).cos()
}

fn eq_of_time_minutes(l0_deg: f64, e: f64, m_deg: f64, obliq_corr_deg: f64) -> f64 {
    let y = (deg2rad(obliq_corr_deg) / 2.0).tan().powi(2);
    let l0 = deg2rad(l0_deg);
    let m = deg2rad(m_deg);
    let etime_rad = y * (2.0 * l0).sin() - 2.0 * e * m.sin()
        + 4.0 * e * y * m.sin() * (2.0 * l0).cos()
        - 0.5 * y * y * (4.0 * l0).sin()
        - 1.25 * e * e * (2.0 * m).sin();
    4.0 * rad2deg(etime_rad)
}

/// Sunrise/sunset for a given Gregorian calendar `(year, month, day)` at
/// `(lat, lon)` (degrees, `lon` East-positive), via the NOAA Solar
/// Calculator spreadsheet's own formulas (evaluated at that date's `12:00
/// UTC`) — hand-written per `docs/auto-theme-daynight-plan.md`'s split of
/// work, deliberately not the `sunrise` crate or `chrono`. See this
/// module's `tests` for the Paris/arctic sanity checks and
/// `docs/daynight-vectors.json` for the shared cross-checked vectors (also
/// run by `hyprnux-shell`'s own JS port).
pub fn sun_times(year: i32, month: u32, day: u32, lat: f64, lon: f64) -> SunTimes {
    let jd = julian_day_noon_utc(year, month, day);
    let t = (jd - 2451545.0) / 36525.0;

    let l0 = geom_mean_long_sun_deg(t);
    let m = geom_mean_anomaly_sun_deg(t);
    let e = eccentricity_earth_orbit(t);
    let c = sun_eq_of_center_deg(t, m);
    let true_long = l0 + c;
    let omega = 125.04 - 1934.136 * t;
    let apparent_long = true_long - 0.00569 - 0.00478 * deg2rad(omega).sin();
    let obliq_corr = obliquity_correction_deg(t, omega);
    let decl = rad2deg((deg2rad(obliq_corr).sin() * deg2rad(apparent_long).sin()).asin());
    let eq_time = eq_of_time_minutes(l0, e, m, obliq_corr);

    let solar_noon = 720.0 - 4.0 * lon - eq_time;

    let lat_rad = deg2rad(lat);
    let decl_rad = deg2rad(decl);
    let arg =
        deg2rad(90.833).cos() / (lat_rad.cos() * decl_rad.cos()) - lat_rad.tan() * decl_rad.tan();

    if arg > 1.0 {
        SunTimes::PolarNight
    } else if arg < -1.0 {
        SunTimes::PolarDay
    } else {
        let ha_deg = rad2deg(arg.acos());
        SunTimes::Normal {
            sunrise_min_utc: solar_noon - 4.0 * ha_deg,
            sunset_min_utc: solar_noon + 4.0 * ha_deg,
        }
    }
}

// ---------------------------------------------------------------------
// Calendar-day arithmetic (no chrono — see this module's doc)
// ---------------------------------------------------------------------

/// Days since the Unix epoch (1970-01-01) for a proleptic-Gregorian civil
/// date — Howard Hinnant's `days_from_civil` (public-domain,
/// <https://howardhinnant.github.io/date_algorithms.html>), chosen for its
/// correctness across the whole `i32` year range with pure integer math.
fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y as i64 - 1 } else { y as i64 };
    let era = (if y >= 0 { y } else { y - 399 }) / 400;
    let yoe = y - era * 400; // [0, 399]
    let mp = (m as i64 + 9) % 12; // [0, 11], Mar=0 .. Feb=11
    let doy = (153 * mp + 2) / 5 + d as i64 - 1; // [0, 365]
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy; // [0, 146096]
    era * 146097 + doe - 719468
}

/// The inverse of [`days_from_civil`] (same source).
fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719468;
    let era = (if z >= 0 { z } else { z - 146096 }) / 146097;
    let doe = z - era * 146097; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32; // [1, 12]
    (if m <= 2 { (y + 1) as i32 } else { y as i32 }, m, d)
}

fn add_days(y: i32, m: u32, d: u32, delta: i64) -> (i32, u32, u32) {
    civil_from_days(days_from_civil(y, m, d) + delta)
}

/// `(y, m, d)` at `minutes_utc` past that date's own `00:00 UTC` — a plain
/// epoch-seconds computation, so `minutes_utc` outside `0..1440` (see
/// [`SunTimes::Normal`]'s doc) just lands on the adjacent day, no special
/// casing needed.
fn utc_minutes_to_unix(y: i32, m: u32, d: u32, minutes_utc: f64) -> i64 {
    days_from_civil(y, m, d) * 86_400 + (minutes_utc * 60.0).round() as i64
}

// ---------------------------------------------------------------------
// Local clock abstraction
// ---------------------------------------------------------------------

/// What [`evaluate`] needs to know about local wall-clock time — kept
/// abstract so the pure scheduling logic never touches libc/timezone
/// databases directly (that's [`SystemClock`]'s job) and so tests can
/// supply a deterministic fixed-offset stand-in instead of depending on
/// the host's own `TZ`.
pub trait LocalClock: Send + Sync {
    /// The local calendar date `(y, m, d)` of the given Unix instant.
    fn local_date(&self, unix: i64) -> (i32, u32, u32);
    /// The Unix instant of a local wall-clock `(y, m, d, hour, minute)` —
    /// DST-aware in the production implementation ([`SystemClock`]).
    fn local_to_unix(&self, year: i32, month: u32, day: u32, hour: u32, minute: u32) -> i64;
}

/// Production [`LocalClock`]: `libc::localtime_r`/`mktime` against the
/// process's own timezone (`TZ`/`/etc/localtime`), DST-aware.
#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

#[cfg(target_os = "linux")]
impl LocalClock for SystemClock {
    fn local_date(&self, unix: i64) -> (i32, u32, u32) {
        // Safety: `tm` is a plain C struct (no invariants beyond its
        // fields being initialized, which `localtime_r` does), and `t`/`tm`
        // are both valid, uniquely-owned local variables for the duration
        // of the call.
        unsafe {
            let t: libc::time_t = unix as libc::time_t;
            let mut tm: libc::tm = std::mem::zeroed();
            libc::localtime_r(&t, &mut tm);
            (tm.tm_year + 1900, (tm.tm_mon + 1) as u32, tm.tm_mday as u32)
        }
    }

    fn local_to_unix(&self, year: i32, month: u32, day: u32, hour: u32, minute: u32) -> i64 {
        // Safety: same as above; `tm_isdst = -1` asks `mktime` to determine
        // DST itself from the other fields, which is what makes this
        // DST-aware rather than assuming a fixed offset.
        unsafe {
            let mut tm: libc::tm = std::mem::zeroed();
            tm.tm_year = year - 1900;
            tm.tm_mon = month as i32 - 1;
            tm.tm_mday = day as i32;
            tm.tm_hour = hour as i32;
            tm.tm_min = minute as i32;
            tm.tm_sec = 0;
            tm.tm_isdst = -1;
            libc::mktime(&mut tm) as i64
        }
    }
}

// ---------------------------------------------------------------------
// Schedule evaluation
// ---------------------------------------------------------------------

/// [`evaluate`]'s result.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Evaluation {
    pub scheme: ColorScheme,
    /// The next Unix instant at which re-evaluating would give a different
    /// `scheme` — `None` only for `customTimes` with `custom_start ==
    /// custom_end` (an empty dark window: always `Light`, nothing will
    /// ever change it). A caller (`system_theme`'s background thread)
    /// sleeps exactly until this instant rather than polling.
    pub next_transition_unix: Option<i64>,
}

/// Resolves [`super::ThemeMode::System`] for a given instant: `schedule`'s
/// mode, `location` (already resolved via [`resolve_location`] — `None`
/// means [`super::ScheduleLocation::Auto`] couldn't determine one), `now_unix`
/// (Unix seconds), and `clock` for local-time conversions.
///
/// - **`daynight` with a location**: dark iff `now` is before that local
///   date's sunrise or at/after its sunset ([`sun_times`]). Polar day/night
///   resolve to a fixed `Light`/`Dark` with the next local midnight as the
///   next transition, so the next calendar day gets a fresh look at
///   whether the polar condition still holds.
/// - **`daynight` without a location** (`Auto` failed to resolve — `UTC`,
///   most `Etc/*` zones, or no `zone1970.tab`/`zone.tab` at all): falls
///   back to `customTimes` with the fixed defaults `19:00`/`07:00` —
///   **not** `schedule.custom_start`/`custom_end`, which belong to the
///   `customTimes` mode specifically.
/// - **`customTimes`**: dark iff local time-of-day is in `[custom_start,
///   custom_end)`, wrapping midnight when `custom_start > custom_end`.
///   `custom_start == custom_end` is an empty interval: always `Light`,
///   `next_transition_unix: None`.
pub fn evaluate(
    schedule: &ThemeSchedule,
    location: Option<(f64, f64)>,
    now_unix: i64,
    clock: &dyn LocalClock,
) -> Evaluation {
    match schedule.mode {
        ScheduleMode::Daynight => match location {
            Some((lat, lon)) => evaluate_daynight(lat, lon, now_unix, clock),
            None => evaluate_custom_times(
                super::TimeOfDay::new(19, 0),
                super::TimeOfDay::new(7, 0),
                now_unix,
                clock,
            ),
        },
        ScheduleMode::CustomTimes => {
            evaluate_custom_times(schedule.custom_start, schedule.custom_end, now_unix, clock)
        }
    }
}

fn next_local_midnight(y: i32, m: u32, d: u32, clock: &dyn LocalClock) -> i64 {
    let (ny, nm, nd) = add_days(y, m, d, 1);
    clock.local_to_unix(ny, nm, nd, 0, 0)
}

fn evaluate_daynight(lat: f64, lon: f64, now_unix: i64, clock: &dyn LocalClock) -> Evaluation {
    let (y, m, d) = clock.local_date(now_unix);
    match sun_times(y, m, d, lat, lon) {
        SunTimes::PolarNight => Evaluation {
            scheme: ColorScheme::Dark,
            next_transition_unix: Some(next_local_midnight(y, m, d, clock)),
        },
        SunTimes::PolarDay => Evaluation {
            scheme: ColorScheme::Light,
            next_transition_unix: Some(next_local_midnight(y, m, d, clock)),
        },
        SunTimes::Normal {
            sunrise_min_utc,
            sunset_min_utc,
        } => {
            let sunrise = utc_minutes_to_unix(y, m, d, sunrise_min_utc);
            let sunset = utc_minutes_to_unix(y, m, d, sunset_min_utc);
            if now_unix < sunrise {
                Evaluation {
                    scheme: ColorScheme::Dark,
                    next_transition_unix: Some(sunrise),
                }
            } else if now_unix < sunset {
                Evaluation {
                    scheme: ColorScheme::Light,
                    next_transition_unix: Some(sunset),
                }
            } else {
                let (ty, tm, td) = add_days(y, m, d, 1);
                let next = match sun_times(ty, tm, td, lat, lon) {
                    SunTimes::Normal {
                        sunrise_min_utc, ..
                    } => utc_minutes_to_unix(ty, tm, td, sunrise_min_utc),
                    // Tomorrow tips into a polar regime: fall back to the
                    // next local midnight as a safe re-evaluation point,
                    // same as the plain polar cases above.
                    SunTimes::PolarDay | SunTimes::PolarNight => {
                        next_local_midnight(y, m, d, clock)
                    }
                };
                Evaluation {
                    scheme: ColorScheme::Dark,
                    next_transition_unix: Some(next),
                }
            }
        }
    }
}

fn evaluate_custom_times(
    start: super::TimeOfDay,
    end: super::TimeOfDay,
    now_unix: i64,
    clock: &dyn LocalClock,
) -> Evaluation {
    if start == end {
        return Evaluation {
            scheme: ColorScheme::Light,
            next_transition_unix: None,
        };
    }

    let (y, m, d) = clock.local_date(now_unix);
    let start_unix = clock.local_to_unix(y, m, d, start.hour as u32, start.minute as u32);
    let end_unix = clock.local_to_unix(y, m, d, end.hour as u32, end.minute as u32);

    if start.minutes_since_midnight() > end.minutes_since_midnight() {
        // Wraps midnight: dark on [start, 24:00) union [00:00, end).
        if now_unix >= start_unix {
            let (ny, nm, nd) = add_days(y, m, d, 1);
            let next_end = clock.local_to_unix(ny, nm, nd, end.hour as u32, end.minute as u32);
            Evaluation {
                scheme: ColorScheme::Dark,
                next_transition_unix: Some(next_end),
            }
        } else if now_unix < end_unix {
            Evaluation {
                scheme: ColorScheme::Dark,
                next_transition_unix: Some(end_unix),
            }
        } else {
            Evaluation {
                scheme: ColorScheme::Light,
                next_transition_unix: Some(start_unix),
            }
        }
    } else {
        // Ordinary same-day interval: dark on [start, end).
        if now_unix >= start_unix && now_unix < end_unix {
            Evaluation {
                scheme: ColorScheme::Dark,
                next_transition_unix: Some(end_unix),
            }
        } else if now_unix < start_unix {
            Evaluation {
                scheme: ColorScheme::Light,
                next_transition_unix: Some(start_unix),
            }
        } else {
            let (ny, nm, nd) = add_days(y, m, d, 1);
            let next_start =
                clock.local_to_unix(ny, nm, nd, start.hour as u32, start.minute as u32);
            Evaluation {
                scheme: ColorScheme::Light,
                next_transition_unix: Some(next_start),
            }
        }
    }
}

// ---------------------------------------------------------------------
// ISO-8601 UTC parsing (QA-only `HYPRNUX_DAYNIGHT_NOW`, and
// `docs/daynight-vectors.json`'s own `nowUtc` field) — deliberately tiny,
// not a general parser: only `YYYY-MM-DDTHH:MM:SSZ` (optionally with a
// fractional-seconds suffix, ignored).
// ---------------------------------------------------------------------

/// Parses `"YYYY-MM-DDTHH:MM:SSZ"` (a trailing `.fff` fractional-seconds
/// suffix, if present, is accepted and ignored) into Unix seconds. `None`
/// on anything else — this is not a general ISO-8601 parser, just enough
/// for this module's own QA/test fixtures, which are all machine-generated
/// in exactly this shape.
pub fn parse_iso8601_utc_to_unix(s: &str) -> Option<i64> {
    let s = s.strip_suffix('Z')?;
    let (date, time) = s.split_once('T')?;
    let mut date_parts = date.split('-');
    let year: i32 = date_parts.next()?.parse().ok()?;
    let month: u32 = date_parts.next()?.parse().ok()?;
    let day: u32 = date_parts.next()?.parse().ok()?;
    if date_parts.next().is_some() {
        return None;
    }

    let time = time.split_once('.').map(|(t, _)| t).unwrap_or(time);
    let mut time_parts = time.split(':');
    let hour: i64 = time_parts.next()?.parse().ok()?;
    let minute: i64 = time_parts.next()?.parse().ok()?;
    let second: i64 = time_parts.next()?.parse().ok()?;
    if time_parts.next().is_some() || !(0..24).contains(&hour) || !(0..60).contains(&minute) {
        return None;
    }

    Some(days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::appearance::{ScheduleLocation, ThemeSchedule};

    // ---------------------------------------------------------------
    // Zone lookup
    // ---------------------------------------------------------------

    #[test]
    fn parses_basic_iso6709_coordinates() {
        let table = parse_zone_tab("FR\t+4852+00220\tEurope/Paris\n");
        assert_eq!(
            table.get("Europe/Paris"),
            Some(&(48.0 + 52.0 / 60.0, 2.0 + 20.0 / 60.0))
        );
    }

    #[test]
    fn parses_negative_and_seconds_precision_coordinates() {
        let table = parse_zone_tab(
            "US\t+404251-0740023\tAmerica/New_York\n\
             AU\t-3352+15113\tAustralia/Sydney\n",
        );
        let (lat, lon) = table["America/New_York"];
        assert!((lat - (40.0 + 42.0 / 60.0 + 51.0 / 3600.0)).abs() < 1e-9);
        assert!((lon - -(74.0 + 0.0 / 60.0 + 23.0 / 3600.0)).abs() < 1e-9);

        let (lat, lon) = table["Australia/Sydney"];
        assert!((lat - -(33.0 + 52.0 / 60.0)).abs() < 1e-9);
        assert!((lon - (151.0 + 13.0 / 60.0)).abs() < 1e-9);
    }

    #[test]
    fn ignores_comments_and_blank_lines() {
        let table = parse_zone_tab("# comment\n\nFR\t+4852+00220\tEurope/Paris\n");
        assert_eq!(table.len(), 1);
    }

    #[test]
    fn zone_from_localtime_link_handles_absolute_and_relative_targets() {
        assert_eq!(
            zone_from_localtime_link(Path::new("/usr/share/zoneinfo/Europe/Paris")),
            Some("Europe/Paris".to_string())
        );
        assert_eq!(
            zone_from_localtime_link(Path::new("../usr/share/zoneinfo/Europe/Paris")),
            Some("Europe/Paris".to_string())
        );
        assert_eq!(
            zone_from_localtime_link(Path::new("/some/other/path")),
            None
        );
    }

    // ---------------------------------------------------------------
    // Sun times sanity checks (worked examples)
    // ---------------------------------------------------------------

    fn assert_close(actual: f64, expected: f64, tolerance: f64, label: &str) {
        assert!(
            (actual - expected).abs() <= tolerance,
            "{label}: expected {expected}, got {actual} (tolerance {tolerance})"
        );
    }

    #[test]
    fn paris_june_solstice_sunrise_sunset() {
        match sun_times(2026, 6, 21, 48.8667, 2.3333) {
            SunTimes::Normal {
                sunrise_min_utc,
                sunset_min_utc,
            } => {
                // 03:47 UTC = 227 min, 19:58 UTC = 1198 min, ±3 min.
                assert_close(sunrise_min_utc, 227.0, 3.0, "sunrise");
                assert_close(sunset_min_utc, 1198.0, 3.0, "sunset");
            }
            other => panic!("expected Normal, got {other:?}"),
        }
    }

    #[test]
    fn longyearbyen_is_polar_day_in_june_and_polar_night_in_december() {
        assert_eq!(sun_times(2026, 6, 21, 78.2, 15.6), SunTimes::PolarDay);
        assert_eq!(sun_times(2026, 12, 21, 78.2, 15.6), SunTimes::PolarNight);
    }

    // ---------------------------------------------------------------
    // Calendar arithmetic
    // ---------------------------------------------------------------

    #[test]
    fn julian_day_epoch_matches_j2000() {
        assert_eq!(julian_day_noon_utc(2000, 1, 1), 2451545.0);
    }

    #[test]
    fn days_from_civil_round_trips() {
        for (y, m, d) in [(1970, 1, 1), (2026, 9, 27), (2024, 2, 29), (2000, 3, 1)] {
            assert_eq!(civil_from_days(days_from_civil(y, m, d)), (y, m, d));
        }
    }

    #[test]
    fn days_from_civil_epoch_is_zero() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
    }

    // ---------------------------------------------------------------
    // Fixed-offset test clock
    // ---------------------------------------------------------------

    /// A [`LocalClock`] at a fixed UTC offset — no libc, no host `TZ`
    /// dependency, deterministic across machines/CI.
    struct FixedOffsetClock {
        offset_seconds: i64,
    }

    impl LocalClock for FixedOffsetClock {
        fn local_date(&self, unix: i64) -> (i32, u32, u32) {
            civil_from_days((unix + self.offset_seconds).div_euclid(86_400))
        }

        fn local_to_unix(&self, year: i32, month: u32, day: u32, hour: u32, minute: u32) -> i64 {
            days_from_civil(year, month, day) * 86_400 + hour as i64 * 3600 + minute as i64 * 60
                - self.offset_seconds
        }
    }

    const PARIS_SUMMER_OFFSET: i64 = 2 * 3600; // CEST, UTC+2

    fn unix(y: i32, m: u32, d: u32, h: u32, min: u32) -> i64 {
        days_from_civil(y, m, d) * 86_400 + h as i64 * 3600 + min as i64 * 60
    }

    // ---------------------------------------------------------------
    // evaluate(): daynight with a location
    // ---------------------------------------------------------------

    #[test]
    fn daynight_before_sunrise_is_dark() {
        let clock = FixedOffsetClock {
            offset_seconds: PARIS_SUMMER_OFFSET,
        };
        let schedule = ThemeSchedule::default();
        // 2026-06-21 02:00 UTC is before Paris's ~03:47 UTC sunrise.
        let eval = evaluate(
            &schedule,
            Some((48.8667, 2.3333)),
            unix(2026, 6, 21, 2, 0),
            &clock,
        );
        assert_eq!(eval.scheme, ColorScheme::Dark);
        assert!(eval.next_transition_unix.is_some());
    }

    #[test]
    fn daynight_at_noon_is_light() {
        let clock = FixedOffsetClock {
            offset_seconds: PARIS_SUMMER_OFFSET,
        };
        let schedule = ThemeSchedule::default();
        let eval = evaluate(
            &schedule,
            Some((48.8667, 2.3333)),
            unix(2026, 6, 21, 12, 0),
            &clock,
        );
        assert_eq!(eval.scheme, ColorScheme::Light);
    }

    #[test]
    fn daynight_after_sunset_is_dark_with_tomorrow_sunrise_as_next() {
        let clock = FixedOffsetClock {
            offset_seconds: PARIS_SUMMER_OFFSET,
        };
        let schedule = ThemeSchedule::default();
        // 2026-06-21 22:00 UTC is after Paris's ~19:58 UTC sunset.
        let eval = evaluate(
            &schedule,
            Some((48.8667, 2.3333)),
            unix(2026, 6, 21, 22, 0),
            &clock,
        );
        assert_eq!(eval.scheme, ColorScheme::Dark);
        let (y, m, d) = clock.local_date(eval.next_transition_unix.unwrap());
        // Local date at the next transition should be the following day.
        assert_eq!((y, m, d), (2026, 6, 22));
    }

    #[test]
    fn daynight_without_location_falls_back_to_custom_defaults() {
        let clock = FixedOffsetClock { offset_seconds: 0 };
        let schedule = ThemeSchedule::default(); // mode: Daynight
        let dark = evaluate(&schedule, None, unix(2026, 1, 1, 20, 0), &clock);
        assert_eq!(dark.scheme, ColorScheme::Dark); // 20:00 is within 19:00-07:00
        let light = evaluate(&schedule, None, unix(2026, 1, 1, 12, 0), &clock);
        assert_eq!(light.scheme, ColorScheme::Light);
    }

    #[test]
    fn polar_day_is_light_polar_night_is_dark_next_transition_is_midnight() {
        let clock = FixedOffsetClock { offset_seconds: 0 };
        let schedule = ThemeSchedule::default();

        let day = evaluate(
            &schedule,
            Some((78.2, 15.6)),
            unix(2026, 6, 21, 12, 0),
            &clock,
        );
        assert_eq!(day.scheme, ColorScheme::Light);
        assert_eq!(day.next_transition_unix, Some(unix(2026, 6, 22, 0, 0)));

        let night = evaluate(
            &schedule,
            Some((78.2, 15.6)),
            unix(2026, 12, 21, 12, 0),
            &clock,
        );
        assert_eq!(night.scheme, ColorScheme::Dark);
        assert_eq!(night.next_transition_unix, Some(unix(2026, 12, 22, 0, 0)));
    }

    // ---------------------------------------------------------------
    // evaluate(): customTimes
    // ---------------------------------------------------------------

    fn custom_schedule(start: (u8, u8), end: (u8, u8)) -> ThemeSchedule {
        ThemeSchedule {
            mode: ScheduleMode::CustomTimes,
            custom_start: super::super::TimeOfDay::new(start.0, start.1),
            custom_end: super::super::TimeOfDay::new(end.0, end.1),
            ..ThemeSchedule::default()
        }
    }

    #[test]
    fn custom_times_wrap_midnight_at_the_five_documented_points() {
        let clock = FixedOffsetClock { offset_seconds: 0 };
        let schedule = custom_schedule((19, 0), (7, 0));

        let cases: [(u32, u32, ColorScheme); 5] = [
            (18, 59, ColorScheme::Light),
            (19, 0, ColorScheme::Dark),
            (23, 0, ColorScheme::Dark),
            (6, 59, ColorScheme::Dark),
            (7, 0, ColorScheme::Light),
        ];
        for (h, m, expected) in cases {
            let eval = evaluate(&schedule, None, unix(2026, 3, 15, h, m), &clock);
            assert_eq!(
                eval.scheme, expected,
                "at {h:02}:{m:02} expected {expected:?}, got {:?}",
                eval.scheme
            );
        }
    }

    #[test]
    fn custom_times_start_equals_end_is_always_light() {
        let clock = FixedOffsetClock { offset_seconds: 0 };
        let schedule = custom_schedule((19, 0), (19, 0));
        let eval = evaluate(&schedule, None, unix(2026, 3, 15, 3, 0), &clock);
        assert_eq!(eval.scheme, ColorScheme::Light);
        assert_eq!(eval.next_transition_unix, None);
    }

    #[test]
    fn custom_times_non_wrapping_interval() {
        let clock = FixedOffsetClock { offset_seconds: 0 };
        // Dark 08:00-17:00 (start < end, no wrap) — an unusual but valid
        // configuration, exercising the non-wrap branch.
        let schedule = custom_schedule((8, 0), (17, 0));
        assert_eq!(
            evaluate(&schedule, None, unix(2026, 3, 15, 7, 0), &clock).scheme,
            ColorScheme::Light
        );
        assert_eq!(
            evaluate(&schedule, None, unix(2026, 3, 15, 12, 0), &clock).scheme,
            ColorScheme::Dark
        );
        assert_eq!(
            evaluate(&schedule, None, unix(2026, 3, 15, 18, 0), &clock).scheme,
            ColorScheme::Light
        );
    }

    // ---------------------------------------------------------------
    // ISO-8601 parsing
    // ---------------------------------------------------------------

    #[test]
    fn parses_iso8601_utc() {
        assert_eq!(
            parse_iso8601_utc_to_unix("2026-06-21T12:00:00Z"),
            Some(unix(2026, 6, 21, 12, 0))
        );
        assert_eq!(
            parse_iso8601_utc_to_unix("2026-06-21T12:00:00.500Z"),
            Some(unix(2026, 6, 21, 12, 0))
        );
    }

    #[test]
    fn rejects_malformed_iso8601() {
        assert_eq!(parse_iso8601_utc_to_unix("not a date"), None);
        assert_eq!(parse_iso8601_utc_to_unix("2026-06-21T12:00:00"), None); // no Z
        assert_eq!(parse_iso8601_utc_to_unix("2026-06-21T25:00:00Z"), None);
    }

    // ---------------------------------------------------------------
    // Shared vectors (`docs/daynight-vectors.json`) — same file
    // `hyprnux-shell`'s JS port runs.
    // ---------------------------------------------------------------

    #[derive(serde::Deserialize)]
    struct VectorsFile {
        zones: Vec<ZoneVector>,
        sun: Vec<SunVector>,
        #[serde(rename = "resolveLocation")]
        resolve_location: Vec<ResolveLocationVector>,
        schedule: Vec<ScheduleVector>,
    }

    #[derive(serde::Deserialize)]
    struct ZoneVector {
        /// Full `zone1970.tab`-style file content (one or more lines) fed
        /// to [`parse_zone_tab`].
        line: String,
        /// The zone name looked up in the resulting table.
        lookup: String,
        expected: Option<ZoneExpected>,
    }

    #[derive(serde::Deserialize, Debug)]
    struct ZoneExpected {
        lat: f64,
        lon: f64,
    }

    #[derive(serde::Deserialize)]
    struct SunVector {
        date: String,
        lat: f64,
        lon: f64,
        expected: SunExpected,
    }

    #[derive(serde::Deserialize)]
    struct SunExpected {
        #[serde(rename = "sunriseMinUtc")]
        sunrise_min_utc: Option<f64>,
        #[serde(rename = "sunsetMinUtc")]
        sunset_min_utc: Option<f64>,
        polar: Option<String>,
    }

    /// [`ThemeSchedule::manual_coordinates`]'s own vectors — see this file's
    /// `_shape.resolveLocation` for why this is deliberately narrower than
    /// [`resolve_location`] (no `auto_location`/filesystem access): the pure
    /// manual-vs-auto decision every implementation must agree on.
    #[derive(serde::Deserialize)]
    struct ResolveLocationVector {
        name: String,
        /// Fed through [`ScheduleLocation`]'s own deserialize (an
        /// unrecognized string degrades to `Auto`, exactly like a real
        /// `themeSchedule.location` value would).
        location: String,
        lat: Option<f64>,
        lon: Option<f64>,
        expected: ResolveLocationExpected,
    }

    #[derive(serde::Deserialize)]
    struct ResolveLocationExpected {
        manual: Option<LocationVector>,
    }

    #[derive(serde::Deserialize)]
    struct ScheduleVector {
        name: String,
        #[serde(rename = "nowUtc")]
        now_utc: String,
        #[serde(rename = "utcOffsetMinutes")]
        utc_offset_minutes: i64,
        schedule: ThemeSchedule,
        location: Option<LocationVector>,
        expected: ScheduleExpected,
    }

    #[derive(serde::Deserialize)]
    struct LocationVector {
        lat: f64,
        lon: f64,
    }

    #[derive(serde::Deserialize)]
    struct ScheduleExpected {
        dark: bool,
        #[serde(rename = "nextTransitionUtc")]
        next_transition_utc: Option<String>,
    }

    fn parse_date(date: &str) -> (i32, u32, u32) {
        let mut parts = date.split('-');
        let y: i32 = parts.next().unwrap().parse().unwrap();
        let m: u32 = parts.next().unwrap().parse().unwrap();
        let d: u32 = parts.next().unwrap().parse().unwrap();
        (y, m, d)
    }

    #[test]
    fn daynight_vectors_match_expected() {
        let text = include_str!("../../docs/daynight-vectors.json");
        let file: VectorsFile = serde_json::from_str(text).expect("vectors file is valid JSON");
        assert!(
            !file.zones.is_empty()
                && !file.sun.is_empty()
                && !file.resolve_location.is_empty()
                && !file.schedule.is_empty()
        );

        for vector in &file.zones {
            let table = parse_zone_tab(&vector.line);
            let found = table.get(&vector.lookup);
            match (&vector.expected, found) {
                (Some(expected), Some((lat, lon))) => {
                    assert_close(*lat, expected.lat, 1e-6, "zone lat");
                    assert_close(*lon, expected.lon, 1e-6, "zone lon");
                }
                (None, None) => {}
                (expected, actual) => panic!(
                    "zone vector lookup {:?}: expected {:?}, got {:?}",
                    vector.lookup, expected, actual
                ),
            }
        }

        for vector in &file.sun {
            let (y, m, d) = parse_date(&vector.date);
            let result = sun_times(y, m, d, vector.lat, vector.lon);
            match (&vector.expected.polar, result) {
                (Some(p), SunTimes::PolarDay) if p == "day" => {}
                (Some(p), SunTimes::PolarNight) if p == "night" => {}
                (
                    None,
                    SunTimes::Normal {
                        sunrise_min_utc,
                        sunset_min_utc,
                    },
                ) => {
                    assert_close(
                        sunrise_min_utc,
                        vector.expected.sunrise_min_utc.unwrap(),
                        1.0,
                        "sun vector sunrise",
                    );
                    assert_close(
                        sunset_min_utc,
                        vector.expected.sunset_min_utc.unwrap(),
                        1.0,
                        "sun vector sunset",
                    );
                }
                (expected, actual) => panic!(
                    "sun vector {}/{},{}: expected {:?}, got {:?}",
                    vector.date, vector.lat, vector.lon, expected, actual
                ),
            }
        }

        for vector in &file.resolve_location {
            let location: ScheduleLocation =
                serde_json::from_value(serde_json::Value::String(vector.location.clone()))
                    .expect("ScheduleLocation::deserialize never fails");
            let schedule = ThemeSchedule {
                location,
                lat: vector.lat,
                lon: vector.lon,
                ..ThemeSchedule::default()
            };
            let actual = schedule.manual_coordinates();
            let expected = vector
                .expected
                .manual
                .as_ref()
                .map(|loc| (loc.lat, loc.lon));
            assert_eq!(
                actual, expected,
                "resolveLocation vector {:?}: expected {:?}, got {:?}",
                vector.name, expected, actual
            );
        }

        for vector in &file.schedule {
            let now = parse_iso8601_utc_to_unix(&vector.now_utc)
                .unwrap_or_else(|| panic!("schedule vector {:?}: bad nowUtc", vector.name));
            let clock = FixedOffsetClock {
                offset_seconds: vector.utc_offset_minutes * 60,
            };
            let location = vector.location.as_ref().map(|loc| (loc.lat, loc.lon));
            let eval = evaluate(&vector.schedule, location, now, &clock);
            let expected_scheme = if vector.expected.dark {
                ColorScheme::Dark
            } else {
                ColorScheme::Light
            };
            assert_eq!(
                eval.scheme, expected_scheme,
                "schedule vector {:?}: scheme mismatch",
                vector.name
            );
            match (
                &vector.expected.next_transition_utc,
                eval.next_transition_unix,
            ) {
                (None, None) => {}
                (Some(expected_iso), Some(actual_unix)) => {
                    let expected_unix =
                        parse_iso8601_utc_to_unix(expected_iso).unwrap_or_else(|| {
                            panic!("schedule vector {:?}: bad nextTransitionUtc", vector.name)
                        });
                    assert!(
                        (actual_unix - expected_unix).abs() <= 60,
                        "schedule vector {:?}: next transition expected {}, got {} (unix)",
                        vector.name,
                        expected_unix,
                        actual_unix
                    );
                }
                (expected, actual) => panic!(
                    "schedule vector {:?}: next transition expected {:?}, got {:?}",
                    vector.name, expected, actual
                ),
            }
        }
    }
}
