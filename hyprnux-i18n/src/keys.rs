//! The keys of the shared shell config (`hyprnux-shell/config.json`) that
//! hold the language and region choices, read by every Hyprnux app.

/// The Hyprnux apps' UI language: `"auto"` or a BCP-47 tag. Changing it
/// re-localizes an app live.
pub const LANGUAGE_KEY: &str = "i18n.language";

/// The account's language (every app, next login), which the Hyprnux apps
/// follow while [`LANGUAGE_KEY`] is `"auto"`.
pub const ACCOUNT_LANGUAGE_KEY: &str = "i18n.accountLanguage";

/// The number/date formatting region: `"auto"` (the default) or a BCP-47
/// tag — see [`crate::locale::resolve_region`] for numbers and
/// [`crate::locale::resolve_region_dates`] for dates.
pub const REGION_KEY: &str = "i18n.region";
