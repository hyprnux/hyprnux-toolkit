//! The identifiers and scalar values of the standard, each a newtype that
//! only holds a value of its grammar: built
//! with `parse`, read from JSON through the same check, written back as the
//! exact string it was read from.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest as _, Sha256};

/// A value that is not of its identifier's grammar.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{value:?} is not a valid {what}")]
pub struct InvalidId {
    /// What was expected ("app id", "digest"…).
    pub what: &'static str,
    /// The value refused.
    pub value: String,
}

/// Defines a string newtype checked by `$check`, with its serde, `Display`
/// and `as_str`.
macro_rules! checked_string {
    ($(#[$doc:meta])* $name:ident, $what:literal, $check:expr) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(String);

        impl $name {
            /// The value, when it is of this identifier's grammar.
            pub fn parse(value: &str) -> Result<Self, $crate::ids::InvalidId> {
                let check: fn(&str) -> bool = $check;
                if check(value) {
                    Ok(Self(value.to_owned()))
                } else {
                    Err($crate::ids::InvalidId {
                        what: $what,
                        value: value.to_owned(),
                    })
                }
            }

            /// The value as written.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl ::std::fmt::Display for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl ::serde::Serialize for $name {
            fn serialize<S: ::serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(&self.0)
            }
        }

        impl<'de> ::serde::Deserialize<'de> for $name {
            fn deserialize<D: ::serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let value = <String as ::serde::Deserialize>::deserialize(deserializer)?;
                Self::parse(&value).map_err(::serde::de::Error::custom)
            }
        }
    };
}
pub(crate) use checked_string;

checked_string!(
    /// An app id: reverse DNS, at least two labels, at most 128
    /// characters (`com.example.netbox`).
    AppId,
    "app id",
    is_app_id
);

checked_string!(
    /// A version 1 page id: `^[a-z0-9][a-z0-9_-]{0,63}$`, not
    /// `locales` and not one of Settings' built-in page ids (`builtin-…`,
    /// they name actions compiled into the root helper, never a page on
    /// disk).
    PageId,
    "page id",
    is_page_id
);

checked_string!(
    /// A lowercase hex SHA-256 (64 characters).
    Digest,
    "digest",
    |value| value.len() == 64
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
);

checked_string!(
    /// An OpenPGP fingerprint: uppercase hex, 40 characters (v4 key) or 64
    /// (v6 key).
    Fingerprint,
    "OpenPGP fingerprint",
    |value| {
        matches!(value.len(), 40 | 64)
            && value
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'A'..=b'F'))
    }
);

checked_string!(
    /// The app version an attestation was signed for:
    /// `^[A-Za-z0-9.+:~_-]{1,64}$`.
    AppVersion,
    "app version",
    |value| {
        (1..=64).contains(&value.len())
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".+:~_-".contains(&b))
    }
);

impl AppId {
    /// Whether `app` is this id or below it (`com.example` covers
    /// `com.example` and `com.example.netbox`, not `com.examples`).
    pub fn covers(&self, app: &str) -> bool {
        app == self.0
            || app
                .strip_prefix(self.0.as_str())
                .is_some_and(|rest| rest.starts_with('.'))
    }

    /// Whether the id is Hyprnux's own: `org.hyprnux` and below,
    /// and every id whose first label starts with `hyprnux`.
    pub fn is_reserved(&self) -> bool {
        is_reserved_app(&self.0)
    }
}

/// Whether `app` is reserved for Hyprnux, whatever its grammar.
pub fn is_reserved_app(app: &str) -> bool {
    app == "org.hyprnux" || app.starts_with("org.hyprnux.") || app.starts_with("hyprnux")
}

/// Whether the package folder `name` of a version 0 page (the part of
/// `folder:<name>` after the colon) is reserved for Hyprnux: exactly what
/// [`is_reserved_app`] reserves, so a folder named for a reserved app id
/// (`org.hyprnux.settings`) is reserved as well as one starting with
/// `hyprnux`.
pub fn is_reserved_folder(name: &str) -> bool {
    is_reserved_app(name)
}

/// Whether a page key (`<app id>` or `folder:<name>`, as the trust files
/// and the root helper's argv write it) is reserved for Hyprnux:
/// never accepted for this computer and never pinned.
pub fn is_reserved_key(key: &str) -> bool {
    match key.strip_prefix("folder:") {
        Some(name) => is_reserved_folder(name),
        None => is_reserved_app(key),
    }
}

/// The prefix of Settings' built-in page ids: `builtin-<source>`,
/// the page id the root helper is called with for an action compiled into
/// it, always under the app `org.hyprnux.settings`. No page on disk may
/// carry one ([`PageId::parse`] refuses it).
pub const BUILTIN_PAGE_PREFIX: &str = "builtin-";

/// Whether `page` is in the namespace of built-in page ids.
pub fn is_builtin_page_id(page: &str) -> bool {
    page.starts_with(BUILTIN_PAGE_PREFIX)
}

/// The app every built-in page id belongs to.
pub const BUILTIN_APP: &str = "org.hyprnux.settings";

/// The longest action id.
pub const ACTION_ID_MAX: usize = 64;

/// An action id: `^[a-z][A-Za-z0-9]*([.-][A-Za-z0-9]+)*$`, at
/// most [`ACTION_ID_MAX`] characters.
pub fn is_action_id(id: &str) -> bool {
    let mut words = id.split(['.', '-']);
    id.len() <= ACTION_ID_MAX
        && id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && words.all(|word| !word.is_empty() && word.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// The longest provider id.
pub const PROVIDER_ID_MAX: usize = 32;

/// A provider id: `^[a-z][a-z0-9-]*$`, 1 to [`PROVIDER_ID_MAX`]
/// characters (a lowercase letter, then lowercase letters, digits and
/// hyphens).
pub fn is_provider_id(id: &str) -> bool {
    id.len() <= PROVIDER_ID_MAX
        && id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The page id of a built-in source's actions: the prefix and `source`
/// (a camelCase source name such as `loginScreen`) in kebab case
/// (`builtin-login-screen`). `None` when the result is not a valid
/// built-in page id.
pub fn builtin_page_id(source: &str) -> Option<String> {
    let mut id = String::from(BUILTIN_PAGE_PREFIX);
    for (at, c) in source.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if at > 0 {
                id.push('-');
            }
            id.push(c.to_ascii_lowercase());
        } else {
            id.push(c);
        }
    }
    is_run_page_id(BUILTIN_APP, &id).then_some(id)
}

/// Whether `page` is an id the root helper accepts in a run command line
/// under `app`: a version 1 page id, or a built-in page id under
/// [`BUILTIN_APP`].
pub fn is_run_page_id(app: &str, page: &str) -> bool {
    if is_builtin_page_id(page) {
        return app == BUILTIN_APP
            && page.len() > BUILTIN_PAGE_PREFIX.len()
            && page.len() <= 64
            && page
                .bytes()
                .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'));
    }
    PageId::parse(page).is_ok()
}

impl Digest {
    /// The SHA-256 of `bytes`.
    pub fn of(bytes: &[u8]) -> Self {
        let hash = Sha256::digest(bytes);
        let mut hex = String::with_capacity(64);
        for byte in hash {
            hex.push(char::from(HEX[usize::from(byte >> 4)]));
            hex.push(char::from(HEX[usize::from(byte & 0xf)]));
        }
        Digest(hex)
    }

    /// Its first 16 characters.
    pub fn short(&self) -> &str {
        &self.0[..16]
    }
}

const HEX: &[u8; 16] = b"0123456789abcdef";

/// One label of an app id: `[a-z0-9]+(-[a-z0-9]+)*`.
fn is_label(label: &str) -> bool {
    !label.is_empty()
        && !label.starts_with('-')
        && !label.ends_with('-')
        && !label.contains("--")
        && label
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
}

fn is_app_id(value: &str) -> bool {
    let mut labels = value.split('.');
    let first = labels.next().unwrap_or_default();
    value.len() <= 128
        && value.split('.').count() >= 2
        && first.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && is_label(first)
        && labels.all(is_label)
}

fn is_page_id(value: &str) -> bool {
    let bytes = value.as_bytes();
    !is_builtin_page_id(value)
        && (1..=64).contains(&bytes.len())
        && matches!(bytes[0], b'a'..=b'z' | b'0'..=b'9')
        && bytes
            .iter()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
        && value != "locales"
}

/// One segment of a bound or written path:
/// `^[A-Za-z0-9_+@][A-Za-z0-9._+@-]*$`.
fn is_segment(segment: &str) -> bool {
    let mut bytes = segment.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphanumeric() || b"_+@".contains(&b))
        && bytes.all(|b| b.is_ascii_alphanumeric() || b"._+@-".contains(&b))
}

/// A package folder name of a version 0 page (the `<name>` of
/// `folder:<name>`): one segment of the bound path grammar, so no leading
/// dot, no `/`, no `:`, at most 128 characters.
pub fn is_package_folder(name: &str) -> bool {
    name.len() <= 128 && is_segment(name)
}

/// A key of the trust files and of the root helper's verbs: an app id, or
/// `folder:<package folder>` for a version 0 page.
pub fn is_app_key(key: &str) -> bool {
    match key.strip_prefix("folder:") {
        Some(name) => is_package_folder(name),
        None => AppId::parse(key).is_ok(),
    }
}

/// The page id of an `<entry>` of the verbs `accept-page` and `pin-page`:
/// a version 1 page id, or a version 0 page's `id` (one segment of the
/// bound path grammar, at most 64 characters), never a built-in one and
/// never holding the `:` that frames the entry.
pub fn is_entry_page_id(page: &str) -> bool {
    (1..=64).contains(&page.len()) && is_segment(page) && !is_builtin_page_id(page)
}

/// `/`-separated segments, at least one, each of [`is_segment`] (so no
/// empty, `.` or `..` segment and no trailing `/`).
fn is_segments(rest: &str) -> bool {
    !rest.is_empty() && rest.split('/').all(is_segment)
}

/// Whether `path` is a bound path: relative to the package
/// folder (no leading `/`) or absolute, of the segment grammar. `~` is never
/// part of one.
pub fn is_bound_path(path: &str) -> bool {
    is_segments(path.strip_prefix('/').unwrap_or(path))
}

/// One segment of a written path: a bound path segment, or one with a
/// leading dot that is neither `.` nor `..` (`.config`: the canonical XDG
/// spelling needs it).
fn is_written_segment(segment: &str) -> bool {
    match segment.strip_prefix('.') {
        Some(rest) => !rest.is_empty() && rest != "." && is_segment(&format!("_{rest}")),
        None => is_segment(segment),
    }
}

/// Whether `path` is a written path as a delegation's
/// `writesWithin` holds them: absolute, or `~/` followed by segments; never
/// `/` or `~` alone. Unlike a bound path, a segment may start with a dot
/// (`~/.config/...`), never be `.` or `..`.
pub fn is_written_path(path: &str) -> bool {
    path.strip_prefix('/')
        .or_else(|| path.strip_prefix("~/"))
        .is_some_and(|rest| !rest.is_empty() && rest.split('/').all(is_written_segment))
}

/// A point in time, in whole seconds since 1970-01-01T00:00:00Z: what the
/// caller passes as `now` (this crate never reads a clock).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UnixTime(pub i64);

/// The clock skew allowed on `issued` dates: 300 seconds.
pub const SKEW_SECONDS: i64 = 300;
/// One day, in seconds.
pub const DAY_SECONDS: i64 = 86_400;

/// A date: UTC, RFC 3339, second precision, `Z`
/// suffix, no fraction (`2026-10-15T09:00:00Z`), a real calendar date. Leap
/// seconds (`:60`) are refused.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Timestamp {
    text: String,
    seconds: i64,
}

impl Timestamp {
    /// The date, when `text` is one.
    pub fn parse(text: &str) -> Result<Self, InvalidId> {
        parse_date(text)
            .map(|seconds| Timestamp {
                text: text.to_owned(),
                seconds,
            })
            .ok_or_else(|| InvalidId {
                what: "date",
                value: text.to_owned(),
            })
    }

    /// The date `seconds` after 1970-01-01T00:00:00Z, written the
    /// standard's way. `None` for a point before year 0 or after year
    /// 9999, which the grammar can't write.
    pub fn from_unix_seconds(seconds: i64) -> Option<Self> {
        let days = seconds.div_euclid(DAY_SECONDS);
        let rest = seconds.rem_euclid(DAY_SECONDS);
        let (year, month, day) = civil_from_days(days);
        if !(0..=9999).contains(&year) {
            return None;
        }
        let text = format!(
            "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
            rest / 3600,
            rest % 3600 / 60,
            rest % 60
        );
        Timestamp::parse(&text).ok()
    }

    /// The date as written.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The same point as a [`UnixTime`].
    pub fn time(&self) -> UnixTime {
        UnixTime(self.seconds)
    }

    /// Seconds since 1970-01-01T00:00:00Z.
    pub fn seconds(&self) -> i64 {
        self.seconds
    }
}

impl PartialOrd for Timestamp {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Timestamp {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.seconds.cmp(&other.seconds)
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl Serialize for Timestamp {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.text)
    }
}

impl<'de> Deserialize<'de> for Timestamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Timestamp::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// `YYYY-MM-DDTHH:MM:SSZ` → seconds since the epoch.
fn parse_date(text: &str) -> Option<i64> {
    let b = text.as_bytes();
    if b.len() != 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'Z'
    {
        return None;
    }
    let number = |from: usize, to: usize| -> Option<i64> {
        b[from..to].iter().try_fold(0i64, |acc, d| {
            d.is_ascii_digit().then(|| acc * 10 + i64::from(d - b'0'))
        })
    };
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let month_days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if !(1..=month_days).contains(&day) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some(days_from_civil(year, month, day) * DAY_SECONDS + hour * 3600 + minute * 60 + second)
}

/// Days from 1970-01-01 to a proleptic Gregorian date (H. Hinnant's
/// `days_from_civil`). Settings' own calendar days use it too.
pub fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month_from_march = (month + 9) % 12;
    let day_of_year = (153 * month_from_march + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// A proleptic Gregorian date from days since 1970-01-01 (H. Hinnant's
/// `civil_from_days`), the inverse of [`days_from_civil`].
pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_ids() {
        for ok in [
            "com.example",
            "com.example.netbox",
            "org.hyprnux.settings",
            "a1.b-2.c3",
        ] {
            assert!(AppId::parse(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "com",
            "Com.example",
            "1com.example",
            "com..example",
            "com.example.",
            "com.-x",
            "com.x-",
            "com.x--y",
            "com.ex_ample",
            "com.exämple",
            "folder:my-pages",
        ] {
            assert!(AppId::parse(bad).is_err(), "{bad}");
        }
        let long = format!("a.{}", "b".repeat(126));
        assert!(AppId::parse(&long).is_ok());
        assert!(AppId::parse(&format!("{long}b")).is_err());
    }

    #[test]
    fn app_id_cover_is_by_label() {
        let ns = AppId::parse("com.example").unwrap();
        assert!(ns.covers("com.example"));
        assert!(ns.covers("com.example.netbox"));
        assert!(!ns.covers("com.examples"));
        assert!(!ns.covers("com.exampl"));
        assert!(!ns.covers("org.example"));
    }

    #[test]
    fn reserved_apps() {
        for app in [
            "org.hyprnux",
            "org.hyprnux.settings",
            "hyprnux.x",
            "hyprnuxfoo.bar",
        ] {
            assert!(is_reserved_app(app), "{app}");
        }
        for app in ["org.hyprnuxx", "com.hyprnux", "org.example"] {
            assert!(!is_reserved_app(app), "{app}");
        }
    }

    #[test]
    fn page_ids() {
        for ok in ["wifi", "0", "net-box_2", "builtin", &"a".repeat(64)] {
            assert!(PageId::parse(ok).is_ok(), "{ok}");
        }
        for bad in ["", "-a", "_a", "Wifi", "a.b", "locales", &"a".repeat(65)] {
            assert!(PageId::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn built_in_page_ids_are_reserved() {
        // No page on disk carries one, whatever its tail.
        for bad in ["builtin-avahi", "builtin-", "builtin-x_y"] {
            assert!(PageId::parse(bad).is_err(), "{bad}");
            assert!(is_builtin_page_id(bad), "{bad}");
        }
        assert!(!is_builtin_page_id("builtins"));
        assert!(!is_builtin_page_id("my-builtin-avahi"));
        assert_eq!(builtin_page_id("avahi").as_deref(), Some("builtin-avahi"));
        assert_eq!(
            builtin_page_id("loginScreen").as_deref(),
            Some("builtin-login-screen")
        );
        assert_eq!(builtin_page_id(""), None);
        assert_eq!(builtin_page_id("a b"), None);
        // The run command line takes one only under Settings' own app.
        assert!(is_run_page_id("org.hyprnux.settings", "builtin-avahi"));
        assert!(!is_run_page_id("com.example.app", "builtin-avahi"));
        assert!(!is_run_page_id("org.hyprnux.settings", "builtin-"));
        assert!(!is_run_page_id("org.hyprnux.settings", "builtin-A"));
        assert!(is_run_page_id("com.example.app", "wifi"));
        assert!(!is_run_page_id("com.example.app", "locales"));
        assert!(!is_run_page_id("com.example.app", "../x"));
    }

    #[test]
    fn reserved_keys_cover_apps_and_folders() {
        for key in [
            "org.hyprnux.settings",
            "hyprnux.x",
            "folder:hyprnux-pets",
            "folder:hyprnux",
            "folder:org.hyprnux",
            "folder:org.hyprnux.settings",
        ] {
            assert!(is_reserved_key(key), "{key}");
        }
        for key in [
            "com.example.app",
            "folder:my-pages",
            "folder:myhyprnux",
            "folder:org.hyprnuxs",
            "folder:com.org.hyprnux",
        ] {
            assert!(!is_reserved_key(key), "{key}");
        }
        assert!(is_reserved_folder("hyprnux-login"));
        assert!(!is_reserved_folder("login-hyprnux"));
        // The app id forms, like is_reserved_app.
        assert!(is_reserved_folder("org.hyprnux"));
        assert!(is_reserved_folder("org.hyprnux.settings"));
        assert!(!is_reserved_folder("org.hyprnuxs"));
        assert!(!is_reserved_folder("org.hypr"));
    }

    #[test]
    fn keys_folders_and_entry_pages() {
        for ok in [
            "com.example.app",
            "folder:my-pages",
            "folder:a.b_c+d@e",
            "org.hyprnux.settings",
        ] {
            assert!(is_app_key(ok), "{ok}");
        }
        for bad in [
            "",
            "folder:",
            "folder:.hidden",
            "folder:a/b",
            "folder:..",
            "folder:a:b",
            "Folder:a",
            "com",
            "com.Example",
            "folder:folder:a",
            "../x",
        ] {
            assert!(!is_app_key(bad), "{bad}");
        }
        assert!(!is_package_folder(&"a".repeat(129)));
        for ok in ["wifi", "Keyboard.Layout", "a", "a+b@c"] {
            assert!(is_entry_page_id(ok), "{ok}");
        }
        for bad in [
            "",
            "builtin-avahi",
            "a:b",
            "a b",
            ".a",
            "a/b",
            &"a".repeat(65),
        ] {
            assert!(!is_entry_page_id(bad), "{bad}");
        }
    }

    #[test]
    fn action_ids() {
        for ok in [
            "a",
            "turnOn",
            "hostName.apply",
            "trash.empty-all",
            "a1.b2-c3",
        ] {
            assert!(is_action_id(ok), "{ok}");
        }
        for bad in [
            "",
            "A",
            "1a",
            "a.",
            ".a",
            "a..b",
            "a-",
            "a_b",
            "a b",
            "a.B_",
            &format!("a{}", "b".repeat(64)),
        ] {
            assert!(!is_action_id(bad), "{bad}");
        }
        assert!(is_action_id(&format!("a{}", "b".repeat(63))));
    }

    #[test]
    fn dates_from_unix_seconds_round_trip() {
        for text in [
            "1970-01-01T00:00:00Z",
            "2026-10-15T09:00:00Z",
            "2024-02-29T23:59:59Z",
            "1969-12-31T23:59:59Z",
            "2000-02-29T12:30:45Z",
            "1900-03-01T00:00:00Z",
            "9999-12-31T23:59:59Z",
            "0000-01-01T00:00:00Z",
        ] {
            let parsed = Timestamp::parse(text).unwrap();
            let made = Timestamp::from_unix_seconds(parsed.seconds()).unwrap();
            assert_eq!(made.as_str(), text);
            assert_eq!(made, parsed);
        }
        assert_eq!(
            Timestamp::from_unix_seconds(1_792_054_800)
                .unwrap()
                .as_str(),
            "2026-10-15T09:00:00Z"
        );
        assert!(Timestamp::from_unix_seconds(i64::MAX / 2).is_none());
        assert!(Timestamp::from_unix_seconds(-62_167_219_201).is_none());
    }

    #[test]
    fn digests_and_fingerprints() {
        let empty = Digest::of(b"");
        assert_eq!(
            empty.as_str(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(empty.short(), "e3b0c44298fc1c14");
        assert!(Digest::parse(&empty.as_str().to_uppercase()).is_err());
        assert!(Digest::parse(&empty.as_str()[..63]).is_err());
        assert!(Fingerprint::parse(&"A".repeat(40)).is_ok());
        assert!(Fingerprint::parse(&"0".repeat(64)).is_ok());
        assert!(Fingerprint::parse(&"a".repeat(40)).is_err());
        assert!(Fingerprint::parse(&"A".repeat(41)).is_err());
    }

    #[test]
    fn dates() {
        let epoch = Timestamp::parse("1970-01-01T00:00:00Z").unwrap();
        assert_eq!(epoch.seconds(), 0);
        assert_eq!(
            Timestamp::parse("2026-10-15T09:00:00Z").unwrap().seconds(),
            1_792_054_800
        );
        assert_eq!(
            Timestamp::parse("2024-02-29T23:59:59Z").unwrap().seconds(),
            1_709_251_199
        );
        assert!(Timestamp::parse("1969-12-31T23:59:59Z").unwrap().seconds() == -1);
        for bad in [
            "2026-10-15T09:00:00",
            "2026-10-15T09:00:00.0Z",
            "2026-10-15 09:00:00Z",
            "2026-10-15T09:00:00+00:00",
            "2025-02-29T00:00:00Z",
            "1900-02-29T00:00:00Z",
            "2026-13-01T00:00:00Z",
            "2026-04-31T00:00:00Z",
            "2026-10-15T24:00:00Z",
            "2026-10-15T23:60:00Z",
            "2026-12-31T23:59:60Z",
            "2026-1-15T09:00:00Z",
            "２026-10-15T09:00:00Z",
        ] {
            assert!(Timestamp::parse(bad).is_err(), "{bad}");
        }
        assert!(Timestamp::parse("2000-02-29T00:00:00Z").is_ok());
    }

    #[test]
    fn paths() {
        for ok in [
            "locales/en.json",
            "/usr/lib/x/run",
            "a",
            "@x/_y+z.sh",
            "bin/a-b.c",
        ] {
            assert!(is_bound_path(ok), "{ok}");
        }
        for bad in [
            "", "/", "a/", "a//b", "./a", "a/../b", ".hidden", "a/.b", "~/x", "a b", "é",
        ] {
            assert!(!is_bound_path(bad), "{bad}");
        }
        for ok in ["/etc/netbox", "~/.config/x", "~/x/y.json", "/etc/.d/x"] {
            assert!(is_written_path(ok), "{ok}");
        }
        for bad in [
            "/",
            "~",
            "~/",
            "relative/x",
            "~x",
            "/etc/",
            "/etc/../x",
            "/etc/./x",
            "~/.",
            "/a/..",
            "/a/.",
        ] {
            assert!(!is_written_path(bad), "{bad}");
        }
    }
}
