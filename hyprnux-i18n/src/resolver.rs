//! Turning a catalog key into display text, with i18next JSON v4 semantics.
//!
//! - **Fallback**: a key is looked up through the UI locale's fallback
//!   chain (`fr-CA` → `fr` → `en`); the first locale defining any
//!   candidate form wins. Missing everywhere, the key path itself is shown
//!   and logged once per process.
//! - **Plurals** (when a count is given): `K_<category>` (the CLDR
//!   cardinal category of the count, from the plural rules of the locale
//!   providing the string), then `K_other`, then `K`. `K_zero` comes first
//!   when the count is exactly zero. Ordinals use `K_ordinal_<category>`.
//! - **Context**: `K_<context>` before `K`, combining with plurals as
//!   `K_<context>_<category>`.
//! - **Interpolation**: `{{var}}`; `{{var, number}}` formats the number
//!   for the `i18n.region` formatting locale (`1 234,5` in fr-FR, `1,234.5`
//!   in en-US) — text follows `i18n.language`, but digits, separators and
//!   numbering system follow `i18n.region` regardless of which catalog the
//!   string came from; `{{count}}` is always formatted this way too.
//!   A date or a time argument (`DateArg`, `TimeArg`, `datetime` feature) is
//!   always formatted for that same region locale: `12 mars 2026` /
//!   `Mar 12, 2026`, `18:12` / `6:12 PM`.
//! - **Nesting**: `$t(other.key)` or `$t(other.key, {"count": 2})`,
//!   inheriting the caller's arguments (a `null` option unsets one instead
//!   of inheriting it), at most [`MAX_NESTING`] deep (which also stops
//!   cycles).
//! - **Budget**: one resolution expands at most [`MAX_EXPANSION`] bytes;
//!   past it, the key shows its path, as a key missing everywhere does.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

#[cfg(feature = "datetime")]
use icu_datetime::fieldsets::{T, YMD};
#[cfg(feature = "datetime")]
use icu_datetime::input::{Date, Time};
#[cfg(feature = "datetime")]
use icu_datetime::{DateTimeFormatter, NoCalendarFormatter};
use icu_decimal::input::Decimal;
use icu_decimal::DecimalFormatter;
use icu_locale::Locale;
use icu_plurals::{PluralCategory, PluralRules};
use serde_json::{Map, Value};

use crate::catalog::Catalog;
use crate::locale::{english, fallback_chain, plural_locale, prefers_12h};
use crate::plural::category_name;

/// Deepest `$t(…)` nesting followed before giving up (also stops cycles).
pub const MAX_NESTING: usize = 8;

/// The bytes one resolution may expand (16 KiB), so that a catalog
/// nesting `$t()` N times per level, up to [`MAX_NESTING`] levels, can't
/// expand N⁸ times its size. It counts the key's own string, every nested
/// string each time it is nested, every variable value inserted, and the
/// arguments each `$t(key, {…})` hands down. Past it, the whole key shows
/// its path, as a key missing everywhere does, and is logged once. The
/// largest value of the shipped catalogs resolves to 258 bytes, so no
/// real catalog comes near.
pub const MAX_EXPANSION: usize = 16 * 1024;

/// Problems already reported on stderr. Shared by the whole process, not
/// kept per [`I18n`]: the UI `I18n` is rebuilt on every language change
/// and the search index resolves English too, yet each problem is logged
/// once.
static LOGGED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

/// A number to format or to choose a plural form for. `decimals` fixes
/// how many fraction digits it shows, which also decides its plural form
/// (en "1 minute" but "1.0 minutes"); `None` shows as many as it needs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Num {
    value: f64,
    decimals: Option<usize>,
}

impl Num {
    pub fn new(value: f64) -> Self {
        Self {
            value,
            decimals: None,
        }
    }

    pub fn with_decimals(value: f64, decimals: usize) -> Self {
        Self {
            value,
            decimals: Some(decimals),
        }
    }

    /// `text` (`"4.2"`, `"7.0"`, `"12"`) as a number showing the decimals
    /// it is written with — what `{{v, number}}` reads a text value as.
    /// `None` when it isn't a finite number.
    pub fn parse(text: &str) -> Option<Self> {
        parse_number(text)
    }

    /// Plain ASCII digits (`1234.5`), no grouping, no locale.
    fn plain(&self) -> String {
        match self.decimals {
            Some(decimals) => format!("{:.*}", decimals, self.value),
            None => format!("{}", self.value),
        }
    }

    fn decimal(&self) -> Option<Decimal> {
        if !self.value.is_finite() {
            return None;
        }
        Decimal::try_from_str(&self.plain()).ok()
    }

    /// Exactly zero as shown (`0.004` with 2 decimals is `0.00`).
    fn is_zero(&self) -> bool {
        self.plain().parse::<f64>() == Ok(0.0)
    }
}

macro_rules! num_from {
    ($($ty:ty),*) => {$(
        impl From<$ty> for Num {
            fn from(value: $ty) -> Self {
                Num::new(value as f64)
            }
        }
        impl From<$ty> for Arg {
            fn from(value: $ty) -> Self {
                Arg::Number(Num::new(value as f64))
            }
        }
    )*};
}
num_from!(f64, f32, i32, i64, u32, u64, usize);

#[cfg(feature = "datetime")]
/// A calendar day (proleptic Gregorian), for a `{{variable}}` shown as a
/// date in the region's own format (e.g. « Dernière connexion »).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateArg {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

#[cfg(feature = "datetime")]
/// A time of day, for a `{{variable}}` shown as hours and minutes in the
/// region's own format (24h or 12h with its day period).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeArg {
    pub hour: u8,
    pub minute: u8,
}

/// A `{{variable}}` value.
#[derive(Debug, Clone, PartialEq)]
pub enum Arg {
    Text(String),
    Number(Num),
    #[cfg(feature = "datetime")]
    Date(DateArg),
    #[cfg(feature = "datetime")]
    Time(TimeArg),
}

#[cfg(feature = "datetime")]
impl From<DateArg> for Arg {
    fn from(value: DateArg) -> Self {
        Arg::Date(value)
    }
}

#[cfg(feature = "datetime")]
impl From<TimeArg> for Arg {
    fn from(value: TimeArg) -> Self {
        Arg::Time(value)
    }
}

impl From<&str> for Arg {
    fn from(value: &str) -> Self {
        Arg::Text(value.to_string())
    }
}

impl From<String> for Arg {
    fn from(value: String) -> Self {
        Arg::Text(value)
    }
}

impl From<Num> for Arg {
    fn from(value: Num) -> Self {
        Arg::Number(value)
    }
}

/// What a lookup is for: a count (plural forms and `{{count}}`), a
/// context, and `{{variables}}`. Built with chained calls:
/// `Args::new().count(3).var("name", "Ada")`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Args {
    count: Option<Num>,
    ordinal: bool,
    context: Option<String>,
    vars: Vec<(String, Arg)>,
}

impl Args {
    pub fn new() -> Self {
        Self::default()
    }

    /// Picks the cardinal plural form for `count`, and fills `{{count}}`.
    pub fn count(mut self, count: impl Into<Num>) -> Self {
        self.count = Some(count.into());
        self.ordinal = false;
        self
    }

    /// Picks the ordinal plural form (`K_ordinal_<category>`) for
    /// `position`, and fills `{{count}}`.
    // No renderer needs ordinals or contexts yet (catalog strings reach
    // them through `$t(key, {"ordinal": true, "context": …})`); kept as
    // the Rust-side API of the same rules.
    #[allow(dead_code)]
    pub fn ordinal(mut self, position: impl Into<Num>) -> Self {
        self.count = Some(position.into());
        self.ordinal = true;
        self
    }

    /// Picks the `K_<context>` form when it exists.
    #[allow(dead_code)]
    pub fn context(mut self, context: impl Into<String>) -> Self {
        self.context = Some(context.into());
        self
    }

    /// Fills `{{name}}`.
    pub fn var(mut self, name: impl Into<String>, value: impl Into<Arg>) -> Self {
        let name = name.into();
        let value = value.into();
        match self.vars.iter_mut().find(|(n, _)| *n == name) {
            Some(slot) => slot.1 = value,
            None => self.vars.push((name, value)),
        }
        self
    }

    /// Drops `{{name}}`, so it resolves as missing — a `$t(key, {"x":
    /// null})` option counts as unset rather than the literal text
    /// `"null"`, even when the caller (or an outer `$t()`) already set it.
    fn unset(mut self, name: &str) -> Self {
        self.vars.retain(|(n, _)| n != name);
        self
    }

    fn get(&self, name: &str) -> Option<&Arg> {
        self.vars.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    /// Roughly the bytes a clone of these arguments copies, charged to
    /// the [`Budget`] each time a `$t(key, {…})` hands them down.
    fn weight(&self) -> usize {
        let context = self.context.as_deref().map_or(0, str::len);
        let vars: usize = self
            .vars
            .iter()
            .map(|(name, value)| {
                name.len()
                    + match value {
                        Arg::Text(text) => text.len(),
                        _ => std::mem::size_of::<Arg>(),
                    }
            })
            .sum();
        std::mem::size_of::<Self>() + context + vars
    }

    fn selects_forms(&self) -> bool {
        self.count.is_some() || self.context.as_deref().is_some_and(|c| !c.is_empty())
    }

    /// These arguments overridden by the options of a `$t(key, {…})`.
    fn with_options(&self, options: &Map<String, Value>) -> Args {
        let mut args = self.clone();
        for (name, value) in options {
            match (name.as_str(), value) {
                ("count", Value::Number(n)) => {
                    args.count = n.as_f64().map(Num::new);
                }
                ("ordinal", Value::Bool(ordinal)) => args.ordinal = *ordinal,
                ("context", Value::String(context)) => args.context = Some(context.clone()),
                (_, Value::Null) => args = args.unset(name.as_str()),
                (_, Value::String(text)) => args = args.var(name.as_str(), text.as_str()),
                (_, Value::Number(n)) => {
                    if let Some(n) = n.as_f64() {
                        args = args.var(name.as_str(), n);
                    }
                }
                (_, other) => args = args.var(name.as_str(), other.to_string()),
            }
        }
        args
    }
}

/// A piece of a catalog string.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Token<'a> {
    Text(&'a str),
    /// `{{name}}` or `{{name, format}}`; `source` is the whole placeholder.
    Var {
        name: &'a str,
        format: Option<&'a str>,
        source: &'a str,
    },
    /// `$t(key)` or `$t(key, {…options})`.
    Nest {
        key: &'a str,
        options: Option<Map<String, Value>>,
    },
}

/// Splits a catalog string into text, placeholders and nested references.
/// Anything malformed (an unclosed `{{`, a `$t(` without its `)`) is text.
pub(crate) fn tokens(raw: &str) -> Vec<Token<'_>> {
    let mut out = Vec::new();
    let mut text_start = 0;
    let mut i = 0;
    while i < raw.len() {
        let rest = &raw[i..];
        let token = if rest.starts_with("{{") {
            parse_placeholder(rest)
        } else if let Some(after) = rest.strip_prefix("$t(") {
            parse_nesting(after).map(|(token, len)| (token, len + 3))
        } else {
            None
        };
        match token {
            Some((token, len)) => {
                if text_start < i {
                    out.push(Token::Text(&raw[text_start..i]));
                }
                out.push(token);
                i += len;
                text_start = i;
            }
            None => i += rest.chars().next().map_or(1, char::len_utf8),
        }
    }
    if text_start < raw.len() {
        out.push(Token::Text(&raw[text_start..]));
    }
    out
}

/// `{{name}}` / `{{name, format}}` at the start of `s`, and its length.
fn parse_placeholder(s: &str) -> Option<(Token<'_>, usize)> {
    let inner_len = s[2..].find("}}")?;
    let inner = &s[2..2 + inner_len];
    let (name, format) = match inner.split_once(',') {
        Some((name, format)) => (name.trim(), Some(format.trim()).filter(|f| !f.is_empty())),
        None => (inner.trim(), None),
    };
    if name.is_empty() || name.contains(char::is_whitespace) {
        return None;
    }
    let len = inner_len + 4;
    Some((
        Token::Var {
            name,
            format,
            source: &s[..len],
        },
        len,
    ))
}

/// The inside of a `$t(…)` (`s` starts right after `$t(`), and the length
/// consumed, closing parenthesis included.
fn parse_nesting(s: &str) -> Option<(Token<'_>, usize)> {
    let key_end = s.find([',', ')'])?;
    let key = s[..key_end].trim();
    if key.is_empty() {
        return None;
    }
    if s.as_bytes()[key_end] == b')' {
        return Some((Token::Nest { key, options: None }, key_end + 1));
    }
    let after_comma = &s[key_end + 1..];
    let json = after_comma.trim_start();
    let json_start = key_end + 1 + (after_comma.len() - json.len());
    let mut stream = serde_json::Deserializer::from_str(json).into_iter::<Value>();
    let Some(Ok(Value::Object(options))) = stream.next() else {
        return None;
    };
    let json_len = stream.byte_offset();
    let tail = &json[json_len..];
    let close = tail.len() - tail.trim_start().len();
    if !tail[close..].starts_with(')') {
        return None;
    }
    Some((
        Token::Nest {
            key,
            options: Some(options),
        },
        json_start + json_len + close + 1,
    ))
}

/// What one resolution may still expand (see [`MAX_EXPANSION`]).
struct Budget {
    left: usize,
}

/// A resolution that went past [`MAX_EXPANSION`].
#[derive(Debug)]
struct OverBudget;

impl Budget {
    fn new() -> Self {
        Self {
            left: MAX_EXPANSION,
        }
    }

    /// Takes `bytes` off the budget, or fails once it is spent.
    fn charge(&mut self, bytes: usize) -> Result<(), OverBudget> {
        self.left = self.left.checked_sub(bytes).ok_or(OverBudget)?;
        Ok(())
    }
}

/// What a resolution reports on stderr (each problem once per process).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Logging {
    /// Every problem: a missing key, a loop, a missing variable.
    All,
    /// All but missing variables: every key resolved up front, where
    /// strings meant for [`I18n::t`] have no variables yet.
    NoMissingVariables,
    /// Nothing: the catalog checker's budget probe, which reports through
    /// its own issues.
    Silent,
}

/// One step of the fallback chain, with its plural rules.
struct ChainLocale {
    tag: String,
    cardinal: Option<PluralRules>,
    ordinal: Option<PluralRules>,
}

impl ChainLocale {
    fn new(locale: &Locale) -> Self {
        // Plural rules are the *language*'s, script/region stripped and
        // deprecated aliases canonicalized — see [`plural_locale`].
        let rules_locale = plural_locale(locale);
        Self {
            tag: locale.to_string(),
            cardinal: PluralRules::try_new_cardinal((&rules_locale).into()).ok(),
            ordinal: PluralRules::try_new_ordinal((&rules_locale).into()).ok(),
        }
    }

    fn category(&self, count: Num, ordinal: bool) -> PluralCategory {
        let rules = if ordinal {
            &self.ordinal
        } else {
            &self.cardinal
        };
        match (rules, count.decimal()) {
            (Some(rules), Some(decimal)) => rules.category_for(&decimal),
            _ => PluralCategory::Other,
        }
    }
}

/// The keys to try, in order, for `key` in `locale` (see the module doc).
fn candidates(key: &str, args: &Args, locale: &ChainLocale) -> Vec<String> {
    let mut bases = Vec::with_capacity(2);
    if let Some(context) = args.context.as_deref().filter(|c| !c.is_empty()) {
        bases.push(format!("{key}_{context}"));
    }
    bases.push(key.to_string());

    let mut out = Vec::new();
    for base in bases {
        if let Some(count) = args.count {
            let category = locale.category(count, args.ordinal);
            let infix = if args.ordinal { "_ordinal" } else { "" };
            if !args.ordinal && count.is_zero() {
                out.push(format!("{base}_zero"));
            }
            out.push(format!("{base}{infix}_{}", category_name(category)));
            if category != PluralCategory::Other {
                out.push(format!("{base}{infix}_other"));
            }
        }
        out.push(base);
    }
    out
}

/// Resolves catalog keys and manifest strings for one UI language.
///
/// Cheap to query from `view()`: plural rules and number formats are
/// built once, and every static string (no count, context or variables)
/// is resolved up front for [`I18n::tr`]. Rebuilt on a language change.
pub struct I18n {
    catalog: Arc<Catalog>,
    locale: Locale,
    /// Number format of the `i18n.region` formatting locale, `-u-nu-…`
    /// extensions included — never `locale`'s own formatter: see
    /// [`Self::with_region`].
    format_decimal: Option<DecimalFormatter>,
    /// The region locale's medium date (`12 mars 2026`) and hour:minute
    /// formats, for `Arg::Date`/`Arg::Time`.
    #[cfg(feature = "datetime")]
    format_date: Option<DateTimeFormatter<YMD>>,
    #[cfg(feature = "datetime")]
    format_time: Option<NoCalendarFormatter<T>>,
    /// Whether a `time` control shows a 12h clock (1-12 + AM/PM) for the
    /// `i18n.region` formatting locale — [`crate::locale::prefers_12h`], resolved
    /// once here rather than on every `render_time`/entry-scoped `time`
    /// call. See [`Self::hour12`].
    hour12: bool,
    /// The chain a lookup walks: `fallback_chain(locale)` for a plain
    /// `i18n.language` tag, or `LANGUAGE`'s own priority-list chain when
    /// the language came from there (see
    /// `locale::resolve_language_and_chain`). Never empty, ends with
    /// English.
    chain: Vec<ChainLocale>,
    /// Every key of the chain's catalogs, resolved without arguments.
    resolved: HashMap<String, String>,
}

impl I18n {
    /// `locale` for both text (via `fallback_chain(locale)`) and number
    /// formatting — the common case, and every existing call site's
    /// behavior before `i18n.region`/`LANGUAGE` existed. See
    /// [`Self::with_region`] for the general form.
    pub fn new(catalog: Arc<Catalog>, locale: &Locale) -> Self {
        Self::with_region(
            catalog,
            locale.clone(),
            fallback_chain(locale),
            locale.clone(),
        )
    }

    /// The source language, which every catalog key must exist in.
    pub fn english(catalog: Arc<Catalog>) -> Self {
        Self::new(catalog, &english())
    }

    /// `locale` (text, plural selection, `is_english`) with an explicit
    /// `chain` (see [`crate::locale::resolve_language_and_chain`] for when it
    /// differs from `fallback_chain(&locale)`) and a `region` locale used
    /// only for number formatting (`{{v, number}}`, `format_number`; see
    /// [`crate::locale::resolve_region`]).
    pub fn with_region(
        catalog: Arc<Catalog>,
        locale: Locale,
        chain: Vec<Locale>,
        region: Locale,
    ) -> Self {
        let mut i18n = Self::unresolved(catalog, locale, chain, region);
        i18n.resolved = i18n.resolve_all();
        i18n
    }

    /// `locale`'s [`I18n`] with nothing resolved up front and nothing
    /// logged: for [`Self::exceeds_budget`] alone (the catalog checker).
    pub(crate) fn probe(catalog: Arc<Catalog>, locale: &Locale) -> Self {
        Self::unresolved(
            catalog,
            locale.clone(),
            fallback_chain(locale),
            locale.clone(),
        )
    }

    /// [`Self::with_region`] before its keys are resolved.
    fn unresolved(
        catalog: Arc<Catalog>,
        locale: Locale,
        chain: Vec<Locale>,
        region: Locale,
    ) -> Self {
        Self {
            catalog,
            locale,
            hour12: prefers_12h(&region),
            format_decimal: DecimalFormatter::try_new((&region).into(), Default::default()).ok(),
            #[cfg(feature = "datetime")]
            format_date: DateTimeFormatter::try_new((&region).into(), YMD::medium()).ok(),
            #[cfg(feature = "datetime")]
            format_time: NoCalendarFormatter::try_new((&region).into(), T::hm()).ok(),
            chain: chain.iter().map(ChainLocale::new).collect(),
            resolved: HashMap::new(),
        }
    }

    /// Whether the UI language is English (any region).
    pub fn is_english(&self) -> bool {
        self.locale.id.language == english().id.language
    }

    /// Whether the UI language is French (any region).
    fn is_french(&self) -> bool {
        self.locale.id.language.as_str() == "fr"
    }

    /// The UI language's own BCP-47 fallback-chain tags (`["fr-CA",
    /// "fr"]` for a Canadian French UI), minus the trailing English
    /// fallback [`crate::locale::fallback_chain`] always appends: a consumer that
    /// wants "the language chain, else the source's own plain/default
    /// spelling" (`crate::apps::AppCatalog`'s `Name[<locale>]` lookup, design
    /// §7) already has that fallback for free — its own "no chain entry
    /// matched" case reads the source's un-suffixed default. Kept (not
    /// dropped) while the UI language *is* English, since `chain` is then
    /// just `["en", …]` with nothing spurious to strip.
    pub fn locale_chain_tags(&self) -> Vec<String> {
        let mut tags: Vec<String> = self.chain.iter().map(|c| c.tag.clone()).collect();
        if !self.is_english() && tags.last().map(String::as_str) == Some("en") {
            tags.pop();
        }
        tags
    }

    /// A static UI string: `key` resolved with no count, context or
    /// variables (nested `$t()` included), borrowed so it can feed widgets
    /// that keep a `&'a str`. Unknown keys show the key itself.
    pub fn tr<'a>(&'a self, key: &'a str) -> &'a str {
        match self.resolved.get(key) {
            Some(text) => {
                if text.contains("{{") {
                    for token in tokens(text) {
                        if let Token::Var { source, .. } = token {
                            log_once(format!("missing variable {source} in \"{key}\""));
                        }
                    }
                }
                text
            }
            None => {
                log_once(missing_key(key));
                key
            }
        }
    }

    /// `key` resolved for `args` (see the module doc).
    pub fn t(&self, key: &str, args: &Args) -> String {
        if *args == Args::default() {
            return self.tr(key).to_string();
        }
        self.resolve(key, args, Logging::All)
    }

    /// A literal template (not a catalog key) filled for `args`, the same
    /// way a catalog string is: `{{variables}}` and `$t()` nestings, then
    /// the French typography in a French UI. An app's own strings that
    /// carry variables (Settings' manifest literals with `values`) fill
    /// through this.
    pub fn fill(&self, literal: &str, args: &Args) -> String {
        let mut budget = Budget::new();
        let out = budget.charge(literal.len()).and_then(|()| {
            let stack = &mut Vec::new();
            self.interpolate_all(literal, literal, args, stack, &mut budget, Logging::All)
        });
        let Ok(out) = out else {
            log_once(literal_over_budget(literal));
            return literal.to_string();
        };
        if self.is_french() {
            french_typography(&out)
        } else {
            out
        }
    }

    /// `number` formatted for the `i18n.region` formatting locale
    /// (`1 234,5` in fr-FR).
    pub fn format_number(&self, number: impl Into<Num>) -> String {
        format_num(self.format_decimal.as_ref(), number.into())
    }

    /// The `i18n.region` formatting locale's decimal and digit-grouping
    /// separators — `(decimal, group)`, `group` being `None` when the
    /// locale doesn't group at all. For a renderer building its own
    /// locale-aware widget (`hyprnux_ui::primitives::NumberFormat`, for
    /// `number_input_with_format`) instead of a fully-formatted string
    /// from [`Self::format_number`]. Read off two formatted samples rather
    /// than a lower-level ICU4X accessor, so it stays in step with
    /// whatever [`Self::format_number`] itself would show; `char::is_numeric`
    /// (not `is_ascii_digit`) skips a locale's own native digits (Persian,
    /// Devanagari…), not just ASCII ones, so a separator search never
    /// mistakes a native digit for the separator.
    pub fn number_format(&self) -> (char, Option<char>) {
        let decimal = format_num(self.format_decimal.as_ref(), Num::with_decimals(0.5, 1))
            .chars()
            .find(|c| !c.is_numeric())
            .unwrap_or('.');
        let group = format_num(self.format_decimal.as_ref(), Num::new(1000.0))
            .chars()
            .find(|c| !c.is_numeric());
        (decimal, group)
    }

    /// Whether a `time` control shows a 12h clock (1-12 + AM/PM) rather
    /// than 24h (0-23) — [`crate::locale::prefers_12h`] for the `i18n.region`
    /// formatting locale, the same one [`Self::number_format`]/
    /// [`Self::format_number`] already follow (never `i18n.language`: see
    /// that function's own doc for why the two can differ).
    pub fn hour12(&self) -> bool {
        self.hour12
    }

    #[cfg(feature = "datetime")]
    /// `date` in the region locale's medium format (`12 mars 2026`),
    /// else ISO 8601 (`2026-03-12`) when it isn't a real day.
    pub fn format_date(&self, date: DateArg) -> String {
        let iso = || format!("{:04}-{:02}-{:02}", date.year, date.month, date.day);
        match (
            &self.format_date,
            Date::try_new_iso(date.year, date.month, date.day),
        ) {
            (Some(formatter), Ok(day)) => formatter.format(&day).to_string(),
            _ => iso(),
        }
    }

    #[cfg(feature = "datetime")]
    /// `time` in the region locale's hour:minute format (`18:12`,
    /// `6:12 PM`), else `18:12`.
    pub fn format_time(&self, time: TimeArg) -> String {
        let plain = || format!("{:02}:{:02}", time.hour, time.minute);
        match (
            &self.format_time,
            Time::try_new(time.hour, time.minute, 0, 0),
        ) {
            (Some(formatter), Ok(moment)) => formatter.format(&moment).to_string(),
            _ => plain(),
        }
    }

    fn resolve_all(&self) -> HashMap<String, String> {
        let mut keys: HashSet<&str> = HashSet::new();
        for step in &self.chain {
            if let Some(table) = self.catalog.table(&step.tag) {
                keys.extend(table.keys().map(String::as_str));
            }
        }
        keys.into_iter()
            .map(|key| {
                let text = self.resolve(key, &Args::default(), Logging::NoMissingVariables);
                (key.to_string(), text)
            })
            .collect()
    }

    /// `key` resolved for `args` within one [`Budget`]: its path, logged
    /// once, when it goes past [`MAX_EXPANSION`].
    fn resolve(&self, key: &str, args: &Args, logging: Logging) -> String {
        match self.expand(key, args, &mut Vec::new(), &mut Budget::new(), logging) {
            Ok(out) => out,
            Err(OverBudget) => {
                log_once(over_budget(key));
                key.to_string()
            }
        }
    }

    /// Whether `key`, resolved with no arguments as [`Self::tr`] has it,
    /// goes past [`MAX_EXPANSION`] (what the catalog checker reports).
    /// Logs nothing.
    pub(crate) fn exceeds_budget(&self, key: &str) -> bool {
        let (args, stack) = (&Args::default(), &mut Vec::new());
        self.expand(key, args, stack, &mut Budget::new(), Logging::Silent)
            .is_err()
    }

    /// One step of [`Self::resolve`]: `key`'s string, its nestings
    /// expanded on `stack`, charged to `budget`.
    fn expand(
        &self,
        key: &str,
        args: &Args,
        stack: &mut Vec<String>,
        budget: &mut Budget,
        logging: Logging,
    ) -> Result<String, OverBudget> {
        if stack.len() >= MAX_NESTING || stack.iter().any(|k| k == key) {
            if logging != Logging::Silent {
                log_once(too_deep(stack, key));
            }
            return Ok(key.to_string());
        }
        let Some(raw) = self.lookup(key, args) else {
            if logging != Logging::Silent {
                log_once(missing_key(key));
            }
            return Ok(key.to_string());
        };
        budget.charge(raw.len())?;
        stack.push(key.to_string());
        let out = self.interpolate_all(raw, key, args, stack, budget, logging);
        stack.pop();
        let out = out?;
        if stack.is_empty() && self.is_french() {
            return Ok(french_typography(&out));
        }
        Ok(out)
    }

    /// `raw`'s `{{variables}}` and `$t()` nestings filled for `args`
    /// (`key` names the string in messages): the one interpolation loop
    /// [`Self::expand`] (a catalog string) and [`Self::fill`] (a
    /// manifest literal) share. `raw` is already charged to `budget`; the
    /// variable values, the arguments a `$t(key, {…})` hands down and the
    /// nested strings are charged here.
    fn interpolate_all(
        &self,
        raw: &str,
        key: &str,
        args: &Args,
        stack: &mut Vec<String>,
        budget: &mut Budget,
        logging: Logging,
    ) -> Result<String, OverBudget> {
        let mut out = String::with_capacity(raw.len());
        for token in tokens(raw) {
            match token {
                Token::Text(text) => out.push_str(text),
                Token::Var {
                    name,
                    format,
                    source,
                } => match self.interpolate(name, format, args) {
                    Some(value) => {
                        budget.charge(value.len())?;
                        out.push_str(&value);
                    }
                    None => {
                        if logging == Logging::All {
                            log_once(format!("missing variable {source} in \"{key}\""));
                        }
                        out.push_str(source);
                    }
                },
                Token::Nest { key, options } => {
                    let nested = match options {
                        Some(options) => {
                            budget.charge(args.weight())?;
                            Some(args.with_options(&options))
                        }
                        None => None,
                    };
                    let nested = nested.as_ref().unwrap_or(args);
                    out.push_str(&self.expand(key, nested, stack, budget, logging)?);
                }
            }
        }
        Ok(out)
    }

    /// The string `key` resolves to.
    fn lookup(&self, key: &str, args: &Args) -> Option<&str> {
        for step in &self.chain {
            let Some(table) = self.catalog.table(&step.tag) else {
                continue;
            };
            if !args.selects_forms() {
                if let Some(entry) = table.get(key) {
                    return Some(&entry.value);
                }
                continue;
            }
            for candidate in candidates(key, args, step) {
                if let Some(entry) = table.get(&candidate) {
                    return Some(&entry.value);
                }
            }
        }
        None
    }

    /// A `{{name}}` / `{{name, format}}` placeholder's value. Numbers
    /// always go through [`Self::format_number`] (the `i18n.region`
    /// formatting locale), whatever catalog the surrounding string itself
    /// came from — see the module doc's Interpolation section.
    fn interpolate(&self, name: &str, format: Option<&str>, args: &Args) -> Option<String> {
        if name == "count" {
            if let Some(count) = args.count {
                return Some(self.format_number(count));
            }
        }
        Some(match (args.get(name)?, format) {
            (Arg::Number(n), Some("number")) => self.format_number(*n),
            (Arg::Number(n), _) => n.plain(),
            (Arg::Text(text), Some("number")) => match parse_number(text) {
                Some(n) => self.format_number(n),
                None => text.clone(),
            },
            (Arg::Text(text), _) => text.clone(),
            #[cfg(feature = "datetime")]
            (Arg::Date(date), _) => self.format_date(*date),
            #[cfg(feature = "datetime")]
            (Arg::Time(time), _) => self.format_time(*time),
        })
    }
}

/// French typography on a final resolved text (after interpolation): an
/// existing regular space becomes a no-break space inside `« »` and before
/// `?`, `!`, `;`, `:`. Never inserts a space, so `19:00` and `http://` are
/// untouched. Run once per resolution (the static strings once, when the
/// `I18n` is built), as a single scan.
fn french_typography(text: &str) -> String {
    const NBSP: char = '\u{a0}';
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut prev: Option<char> = None;
    while let Some(c) = chars.next() {
        let next = chars.peek().copied();
        let no_break = c == ' '
            && (prev == Some('\u{ab}') || matches!(next, Some('\u{bb}' | '?' | '!' | ';' | ':')));
        out.push(if no_break { NBSP } else { c });
        prev = Some(c);
    }
    out
}

/// A key found in no catalog of the chain, which always ends with English:
/// the same message whatever the UI language, so it is logged once.
pub(crate) fn missing_key(key: &str) -> String {
    format!("missing key \"{key}\" (in no catalog)")
}

/// A `$t()` stopped by a loop or by [`MAX_NESTING`], `stack` being the
/// keys it was reached through.
pub(crate) fn too_deep(stack: &[String], key: &str) -> String {
    format!(
        "$t({key}) loops or nests deeper than {MAX_NESTING} levels ({} → {key})",
        stack.join(" → ")
    )
}

/// A resolution that went past [`MAX_EXPANSION`]: the same message
/// whatever the UI language or the arguments, so it is logged once.
fn over_budget(key: &str) -> String {
    format!("\"{key}\" expands past {MAX_EXPANSION} bytes (shown as its key)")
}

/// Characters of a literal a message quotes before cutting it short.
const QUOTED_CHARS: usize = 60;

/// [`I18n::fill`]'s literal that went past [`MAX_EXPANSION`]: quoted up
/// to [`QUOTED_CHARS`] characters, then its size.
fn literal_over_budget(literal: &str) -> String {
    let quoted = match literal.char_indices().nth(QUOTED_CHARS) {
        Some((cut, _)) => format!("{}… ({} bytes)", &literal[..cut], literal.len()),
        None => literal.to_string(),
    };
    format!("\"{quoted}\" expands past {MAX_EXPANSION} bytes (shown unfilled)")
}

/// Reports `message` on stderr unless this process already did, and
/// says whether it did now.
fn log_once(message: String) -> bool {
    let logged = LOGGED.get_or_init(Mutex::default);
    let mut logged = logged.lock().unwrap_or_else(|e| e.into_inner());
    let first = logged.insert(message.clone());
    if first {
        crate::log::warn(&message);
    }
    first
}

/// Whether this process already reported `message`.
#[cfg(test)]
pub(crate) fn logged(message: &str) -> bool {
    let logged = LOGGED.get_or_init(Mutex::default);
    let logged = logged.lock().unwrap_or_else(|e| e.into_inner());
    logged.contains(message)
}

fn format_num(formatter: Option<&DecimalFormatter>, number: Num) -> String {
    match (formatter, number.decimal()) {
        (Some(formatter), Some(decimal)) => formatter.format_to_string(&decimal),
        _ => number.plain(),
    }
}

/// A `{{var, number}}` text value as a number, keeping its decimals.
fn parse_number(text: &str) -> Option<Num> {
    let text = text.trim();
    let value: f64 = text.parse().ok().filter(|v: &f64| v.is_finite())?;
    // Scientific notation ("1.5e3"): the digits after the literal `.`
    // aren't decimals of the *value* (1500, none), so counting them would
    // format "1.5e3" as "1,500.000" instead of the minimal "1,500".
    if text.contains(['e', 'E']) {
        return Some(Num::new(value));
    }
    Some(match text.split_once('.') {
        Some((_, fraction)) => Num::with_decimals(value, fraction.len()),
        None => Num::new(value),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locale::parse_tag;

    const EN: &str = r#"{
        "item_one": "{{count}} item",
        "item_other": "{{count}} items",
        "file_zero": "No files",
        "file_one": "One file",
        "file_other": "{{count}} files",
        "minute_other": "{{count}} minutes",
        "friend_one": "{{count}} friend",
        "friend_other": "{{count}} friends",
        "friend_male_one": "{{count}} boyfriend",
        "friend_male_other": "{{count}} boyfriends",
        "greeting": "Hello",
        "greeting_formal": "Good day",
        "place_ordinal_one": "{{count}}st",
        "place_ordinal_two": "{{count}}nd",
        "place_ordinal_few": "{{count}}rd",
        "place_ordinal_other": "{{count}}th",
        "hello": "Hello {{name}}",
        "keys_needed": "No shortcut here uses {{keys}}.",
        "size": "{{size, number}} px",
        "page": "Settings",
        "open": "Open $t(page)",
        "three_items": "$t(item, {\"count\": 3})",
        "hello_unset": "$t(hello, {\"name\": null})",
        "loop_a": "$t(loop_b)",
        "loop_b": "$t(loop_a)",
        "english_only": "Only in English"
    }"#;

    const FR: &str = r#"{
        "item_one": "{{count}} élément",
        "item_many": "{{count}} d’éléments",
        "item_other": "{{count}} éléments",
        "size": "{{size, number}} px",
        "page": "Réglages",
        "open": "Ouvrir les $t(page)",
        "hello": "Bonjour {{name}}",
        "keys_needed": "Aucun raccourci ici n’utilise {{keys}}."
    }"#;

    fn catalog() -> Arc<Catalog> {
        let mut catalog = Catalog::default();
        catalog.add_json("test/en.json".into(), "en", EN, false);
        catalog.add_json("test/fr.json".into(), "fr", FR, false);
        catalog.add_json(
            "test/fr-CA.json".into(),
            "fr-CA",
            r#"{"canada_only": "Juste au Canada"}"#,
            false,
        );
        assert!(catalog.problems().is_empty(), "{:?}", catalog.problems());
        Arc::new(catalog)
    }

    fn i18n(tag: &str) -> I18n {
        I18n::new(catalog(), &parse_tag(tag).expect("valid tag"))
    }

    fn count(i18n: &I18n, key: &str, n: impl Into<Num>) -> String {
        i18n.t(key, &Args::new().count(n))
    }

    fn fr_typo(_tag: &str, text: &str) -> String {
        french_typography(text)
    }

    #[test]
    fn french_typography_rules() {
        assert_eq!(fr_typo("fr", "Avec « X » ?"), "Avec «\u{a0}X\u{a0}»\u{a0}?");
        for mark in ["?", "!", ";", ":"] {
            assert_eq!(
                fr_typo("fr", &format!("a {mark}")),
                format!("a\u{a0}{mark}")
            );
            assert_eq!(fr_typo("fr", &format!("a{mark}")), format!("a{mark}"));
        }
        assert_eq!(fr_typo("fr", "«x»"), "«x»");
        assert_eq!(fr_typo("fr", "à 19:00 http://x"), "à 19:00 http://x");
        assert_eq!(fr_typo("fr", "un deux"), "un deux");
    }

    #[test]
    fn french_typography_applies_to_the_final_resolved_text() {
        let mut catalog = Catalog::default();
        catalog.add_json(
            "t/en.json".into(),
            "en",
            r#"{"k": "Only with « {{name}} »."}"#,
            false,
        );
        catalog.add_json(
            "t/fr.json".into(),
            "fr",
            r#"{"k": "Seulement avec « {{name}} ». Prêt ?"}"#,
            false,
        );
        let catalog = Arc::new(catalog);
        for tag in ["fr", "fr-CA"] {
            let i18n = I18n::new(catalog.clone(), &tag.parse().unwrap());
            assert_eq!(
                i18n.t("k", &Args::new().var("name", "A : B")),
                "Seulement avec «\u{a0}A\u{a0}: B\u{a0}». Prêt\u{a0}?"
            );
            assert_eq!(
                i18n.tr("k"),
                "Seulement avec «\u{a0}{{name}}\u{a0}». Prêt\u{a0}?"
            );
        }
        let en = I18n::new(catalog, &"en".parse().unwrap());
        assert_eq!(
            en.t("k", &Args::new().var("name", "A : B")),
            "Only with « A : B »."
        );
    }

    #[test]
    fn french_zero_and_one_are_singular() {
        let fr = i18n("fr");
        assert_eq!(count(&fr, "item", 0), "0 élément");
        assert_eq!(count(&fr, "item", 1), "1 élément");
        assert_eq!(count(&fr, "item", 2), "2 éléments");
    }

    #[test]
    fn french_one_and_a_half_is_singular() {
        assert_eq!(count(&i18n("fr"), "item", 1.5), "1,5 élément");
    }

    #[test]
    fn french_millions_use_the_many_form() {
        assert_eq!(
            count(&i18n("fr"), "item", 1_000_000),
            "1\u{202f}000\u{202f}000 d’éléments"
        );
    }

    #[test]
    fn english_zero_is_plural() {
        let en = i18n("en");
        assert_eq!(count(&en, "item", 0), "0 items");
        assert_eq!(count(&en, "item", 1), "1 item");
        assert_eq!(count(&en, "item", 1.5), "1.5 items");
    }

    #[test]
    fn shown_decimals_decide_the_form() {
        let en = i18n("en");
        assert_eq!(count(&en, "item", Num::with_decimals(1.0, 1)), "1.0 items");
        assert_eq!(count(&en, "item", Num::with_decimals(1.0, 0)), "1 item");
    }

    #[test]
    fn a_zero_form_wins_for_exactly_zero() {
        let en = i18n("en");
        assert_eq!(count(&en, "file", 0), "No files");
        assert_eq!(count(&en, "file", 1), "One file");
        assert_eq!(count(&en, "file", 0.5), "0.5 files");
        assert_eq!(count(&i18n("fr"), "file", 0), "No files");
    }

    #[test]
    fn a_missing_form_falls_back_to_other() {
        assert_eq!(count(&i18n("en"), "minute", 1), "1 minutes");
    }

    #[test]
    fn a_count_falls_back_to_the_bare_key() {
        assert_eq!(count(&i18n("en"), "greeting", 2), "Hello");
    }

    #[test]
    fn context_combines_with_plurals() {
        let en = i18n("en");
        let male = |n: i32| en.t("friend", &Args::new().count(n).context("male"));
        assert_eq!(male(1), "1 boyfriend");
        assert_eq!(male(2), "2 boyfriends");
        let unknown = en.t("friend", &Args::new().count(2).context("robot"));
        assert_eq!(unknown, "2 friends");
        assert_eq!(en.t("greeting", &Args::new().context("formal")), "Good day");
        assert_eq!(en.t("greeting", &Args::new().context("robot")), "Hello");
    }

    #[test]
    fn ordinals_use_ordinal_forms() {
        let en = i18n("en");
        let place = |n: i32| en.t("place", &Args::new().ordinal(n));
        assert_eq!(place(1), "1st");
        assert_eq!(place(2), "2nd");
        assert_eq!(place(3), "3rd");
        assert_eq!(place(11), "11th");
        assert_eq!(place(22), "22nd");
    }

    #[test]
    fn an_unknown_key_shows_its_path() {
        let en = i18n("en");
        assert_eq!(en.tr("does.not.exist"), "does.not.exist");
        assert_eq!(count(&en, "does.not.exist", 2), "does.not.exist");
    }

    #[test]
    fn nested_references_resolve_with_options() {
        let en = i18n("en");
        assert_eq!(en.tr("open"), "Open Settings");
        assert_eq!(en.tr("three_items"), "3 items");
        assert_eq!(i18n("fr").tr("open"), "Ouvrir les Réglages");
    }

    #[test]
    fn a_null_t_option_unsets_an_inherited_variable() {
        let en = i18n("en");
        // Without the option, the caller's own "name" comes through.
        assert_eq!(en.t("hello", &Args::new().var("name", "Ada")), "Hello Ada");
        // `{"name": null}` unsets it instead of inserting the text "null".
        assert_eq!(
            en.t("hello_unset", &Args::new().var("name", "Ada")),
            "Hello {{name}}"
        );
    }

    #[test]
    fn scientific_notation_in_a_number_placeholder_uses_minimal_decimals() {
        let en = i18n("en");
        // "1.5e3" is 1500, shown with no decimals ("1,500"), not the three
        // decimals a naive count of the digits after the literal "." would
        // produce ("1,500.000").
        assert_eq!(en.t("size", &Args::new().var("size", "1.5e3")), "1,500 px");
        assert_eq!(en.t("size", &Args::new().var("size", "2.5E2")), "250 px");
        // Plain decimal text still preserves its own written precision.
        assert_eq!(en.t("size", &Args::new().var("size", "2.50")), "2.50 px");
    }

    #[test]
    fn nesting_cycles_stop() {
        assert_eq!(i18n("en").tr("loop_a"), "loop_a");
        assert_eq!(i18n("en").t("loop_b", &Args::new().count(1)), "loop_b");
    }

    #[test]
    fn a_missing_variable_stays_visible() {
        let en = i18n("en");
        assert_eq!(
            en.t("hello", &Args::new().var("other", "x")),
            "Hello {{name}}"
        );
        assert_eq!(en.tr("hello"), "Hello {{name}}");
        assert_eq!(en.t("hello", &Args::new().var("name", "Ada")), "Hello Ada");
    }

    #[test]
    fn numbers_are_formatted_for_the_locale() {
        let (en, fr) = (i18n("en"), i18n("fr"));
        assert_eq!(fr.format_number(1234.5), "1\u{202f}234,5");
        assert_eq!(en.format_number(1234.5), "1,234.5");
        assert_eq!(fr.format_number(Num::with_decimals(0.5, 2)), "0,50");
        let size = |i18n: &I18n| i18n.t("size", &Args::new().var("size", 1234.5));
        assert_eq!(size(&fr), "1\u{202f}234,5 px");
        assert_eq!(size(&en), "1,234.5 px");
        assert_eq!(count(&en, "item", 1234), "1,234 items");
        let text_size = en.t("size", &Args::new().var("size", "2.50"));
        assert_eq!(text_size, "2.50 px");
    }

    #[test]
    fn plain_variables_are_not_formatted() {
        let en = i18n("en");
        assert_eq!(
            en.t("hello", &Args::new().var("name", 1234.5)),
            "Hello 1234.5"
        );
    }

    #[test]
    fn regional_locales_fall_back_to_their_language_then_english() {
        let fr_ca = i18n("fr-CA");
        assert_eq!(fr_ca.tr("canada_only"), "Juste au Canada");
        assert_eq!(count(&fr_ca, "item", 2), "2 éléments");
        assert_eq!(fr_ca.tr("english_only"), "Only in English");
        assert_eq!(i18n("fr").tr("canada_only"), "canada_only");
    }

    #[test]
    fn catalogs_named_with_a_default_script_serve_their_language() {
        let mut catalog = Catalog::default();
        catalog.add_json("t/en.json".into(), "en", r#"{"k": "Hello"}"#, false);
        catalog.add_json(
            "t/zh-Hans.json".into(),
            "zh-Hans",
            r#"{"k": "你好"}"#,
            false,
        );
        catalog.add_json(
            "t/zh-Hant.json".into(),
            "zh-Hant",
            r#"{"k": "妳好"}"#,
            false,
        );
        catalog.add_json(
            "t/sr-Cyrl.json".into(),
            "sr-Cyrl",
            r#"{"k": "Здраво"}"#,
            false,
        );
        let catalog = Arc::new(catalog);
        let tr = |tag: &str| {
            let i18n = I18n::new(catalog.clone(), &parse_tag(tag).expect("valid tag"));
            i18n.tr("k").to_string()
        };
        assert_eq!(tr("zh-Hans"), "你好");
        assert_eq!(tr("zh-CN"), "你好");
        assert_eq!(tr("zh"), "你好");
        assert_eq!(tr("zh-TW"), "妳好");
        assert_eq!(tr("sr-Cyrl"), "Здраво");
        assert_eq!(tr("sr-RS"), "Здраво");
        assert_eq!(tr("sr-Latn"), "Hello");
    }

    #[test]
    fn problems_are_logged_once_per_process() {
        let key = "logged.once.probe";
        assert!(log_once(missing_key(key)));
        // Another I18n, in another language, doesn't log it again.
        assert_eq!(i18n("fr").tr(key), key);
        assert_eq!(i18n("en").tr(key), key);
        assert!(!log_once(missing_key(key)));
    }

    #[test]
    fn numbers_follow_the_region_locale_even_in_an_english_fallback_string() {
        // "minute" only exists in en, but its number is still
        // region-formatted (fr, since `I18n::new` defaults the region to
        // the UI language) rather than keeping English digits — text
        // follows the catalog that provided it, numbers never do.
        let fr = i18n("fr");
        assert_eq!(count(&fr, "minute", 1234), "1\u{202f}234 minutes");
    }

    /// `i18n.region` (macOS-style Language/Region split): text follows the
    /// UI language, but digits/separators follow a *different* region.
    #[test]
    fn text_follows_the_ui_language_but_numbers_follow_a_different_region() {
        let en_ui_fr_region = I18n::with_region(
            catalog(),
            parse_tag("en").unwrap(),
            fallback_chain(&parse_tag("en").unwrap()),
            parse_tag("fr").unwrap(),
        );
        // Text: English, from the "en" chain.
        assert_eq!(count(&en_ui_fr_region, "item", 2), "2 items");
        // Numbers: French grouping/decimal separators.
        assert_eq!(
            en_ui_fr_region.format_number(1234.5),
            "1\u{202f}234,5".to_string()
        );
        let size = en_ui_fr_region.t("size", &Args::new().var("size", 1234.5));
        assert_eq!(size, "1\u{202f}234,5 px");
    }

    #[test]
    fn number_format_reads_off_the_region_locales_separators() {
        let en = i18n("en");
        assert_eq!(en.number_format(), ('.', Some(',')));
        let fr = i18n("fr");
        assert_eq!(fr.number_format(), (',', Some('\u{202f}')));
        let no_group = I18n::with_region(
            catalog(),
            parse_tag("en").unwrap(),
            fallback_chain(&parse_tag("en").unwrap()),
            parse_tag("es-ES").unwrap(),
        );
        // es-ES doesn't group four-digit numbers at all (verified against
        // ICU4X 2.3's compiled data): no separator to find.
        assert_eq!(no_group.number_format(), (',', None));
    }

    /// `hour12` follows the region formatting locale, same as
    /// `number_format` above — the exact case a French UI in the US would
    /// hit (`i18n.language: fr`, `i18n.region: auto` following `LANG=en_US`).
    #[test]
    fn hour12_follows_the_region_locale_not_the_ui_language() {
        assert!(i18n("en-US").hour12());
        assert!(!i18n("fr-FR").hour12());
        let fr_ui_us_region = I18n::with_region(
            catalog(),
            parse_tag("fr").unwrap(),
            fallback_chain(&parse_tag("fr").unwrap()),
            parse_tag("en-US").unwrap(),
        );
        assert!(
            fr_ui_us_region.hour12(),
            "French UI, US region: 12h, following the region not the language"
        );
    }

    #[test]
    fn tokens_split_text_placeholders_and_nesting() {
        let parsed = tokens("A {{x}} b {{ y , number }} $t(k) $t(k2, {\"count\": 2}) {{ bad");
        let summary: Vec<String> = parsed
            .iter()
            .map(|t| match t {
                Token::Text(text) => format!("T({text})"),
                Token::Var { name, format, .. } => format!("V({name},{format:?})"),
                Token::Nest { key, options } => {
                    format!("N({key},{})", options.is_some())
                }
            })
            .collect();
        assert_eq!(
            summary,
            [
                "T(A )",
                "V(x,None)",
                "T( b )",
                "V(y,Some(\"number\"))",
                "T( )",
                "N(k,false)",
                "T( )",
                "N(k2,true)",
                "T( {{ bad)"
            ]
        );
    }

    /// Batch 3: `crate::apps::AppCatalog`'s own `Name[<locale>]` lookup
    /// reads this — the chain minus its trailing English fallback, kept
    /// whole when the UI language is itself English.
    #[test]
    fn locale_chain_tags_drops_the_trailing_english_fallback() {
        assert_eq!(i18n("fr-CA").locale_chain_tags(), ["fr-CA", "fr"]);
        assert_eq!(i18n("fr").locale_chain_tags(), ["fr"]);
        assert_eq!(i18n("en").locale_chain_tags(), ["en"]);
    }

    /// A literal template fills like a catalog string, French typography
    /// included (what Settings' `text_filled` does with a manifest literal).
    #[test]
    fn fill_fills_a_literal_like_a_catalog_string() {
        let args = Args::new().var("name", "Ada");
        assert_eq!(
            i18n("en").fill("Hi {{name}}: $t(page)", &args),
            "Hi Ada: Settings"
        );
        assert_eq!(
            i18n("fr").fill("Salut {{name}} : $t(page)", &args),
            "Salut Ada\u{a0}: Réglages"
        );
        assert_eq!(i18n("en").fill("{{missing}}", &args), "{{missing}}");
    }

    /// An argument's value is copied verbatim and never scanned again: a
    /// value holding `$t(…)` or `{{…}}` (a network name, a file name)
    /// comes out as written, never resolved as a key or a variable.
    #[test]
    fn an_argument_value_is_never_rescanned() {
        let en = i18n("en");
        let args = Args::new()
            .var("name", "$t(page) {{other}}")
            .var("other", "X");
        assert_eq!(en.t("hello", &args), "Hello $t(page) {{other}}");
        assert_eq!(en.fill("{{name}}", &args), "$t(page) {{other}}");
        let size = en.t("size", &Args::new().var("size", "$t(page)"));
        assert_eq!(size, "$t(page) px");
    }

    /// `levels` keys `l0` … each nesting the next `fanout` times, the
    /// last one holding `leaf`: `l0` alone would expand to
    /// `fanout^(levels - 1)` leaves.
    fn fanned_out(fanout: usize, levels: usize, leaf: &str) -> Arc<Catalog> {
        let mut table = serde_json::Map::new();
        for level in 0..levels - 1 {
            let nested = format!("$t(l{})", level + 1).repeat(fanout);
            table.insert(format!("l{level}"), nested.into());
        }
        table.insert(format!("l{}", levels - 1), leaf.into());
        table.insert("small".into(), "$t(l6)".into());
        table.insert("big".into(), "$t(l0)".into());
        let mut catalog = Catalog::default();
        let json = Value::Object(table).to_string();
        catalog.add_json("t/en.json".into(), "en", &json, false);
        Arc::new(catalog)
    }

    /// S1: 16 references per level, 8 levels, would expand to 16⁷ leaves
    /// (gigabytes). The budget stops it: the keys over it show their
    /// path, the ones under it still resolve.
    #[test]
    fn a_nesting_past_the_budget_shows_its_key() {
        let i18n = I18n::english(fanned_out(16, 8, "xxxxxxxx"));
        assert_eq!(i18n.tr("l0"), "l0");
        assert_eq!(i18n.tr("big"), "big", "nesting an over-budget key");
        assert_eq!(i18n.t("l0", &Args::new().count(2)), "l0");
        assert_eq!(i18n.fill("A $t(l0)", &Args::new()), "A $t(l0)");
        // 16 × 8 bytes, under the budget.
        assert_eq!(i18n.tr("small"), "x".repeat(16 * 8));
        assert_eq!(i18n.tr("l7"), "xxxxxxxx");
        assert!(i18n.exceeds_budget("l0"));
        assert!(!i18n.exceeds_budget("small"));
    }

    /// Expanding to nothing still costs: the nested strings are counted
    /// each time they are nested, not only the output.
    #[test]
    fn a_nesting_that_expands_to_nothing_is_still_bounded() {
        let i18n = I18n::english(fanned_out(64, 8, ""));
        assert_eq!(i18n.tr("l0"), "l0");
        assert_eq!(i18n.tr("l7"), "");
    }

    /// The budget is exactly [`MAX_EXPANSION`] bytes: a string of that
    /// size resolves, one byte more shows its key.
    #[test]
    fn the_budget_is_max_expansion_bytes() {
        let mut catalog = Catalog::default();
        let half = "a".repeat(MAX_EXPANSION - "$t(half)".len());
        let json = serde_json::json!({
            "fits": "b".repeat(MAX_EXPANSION),
            "over": "b".repeat(MAX_EXPANSION + 1),
            "half": half,
            "nests": "$t(half)",
            "nests_over": "$t(half)!",
        });
        catalog.add_json("t/en.json".into(), "en", &json.to_string(), false);
        let i18n = I18n::english(Arc::new(catalog));
        assert_eq!(i18n.tr("fits").len(), MAX_EXPANSION);
        assert_eq!(i18n.tr("over"), "over");
        assert_eq!(i18n.tr("nests").len(), MAX_EXPANSION - "$t(half)".len());
        assert_eq!(i18n.tr("nests_over"), "nests_over");
    }

    /// Variable values count too, a `$t(key, {…})` option repeated by
    /// many `{{placeholders}}` included.
    #[test]
    fn variable_values_count_against_the_budget() {
        let mut catalog = Catalog::default();
        let json = serde_json::json!({
            "many": "{{x}}".repeat(1000),
            "fills": format!("$t(many, {{\"x\": \"{}\"}})", "y".repeat(100)),
            "few": "{{x}}".repeat(10),
        });
        catalog.add_json("t/en.json".into(), "en", &json.to_string(), false);
        let i18n = I18n::english(Arc::new(catalog));
        assert_eq!(i18n.tr("fills"), "fills");
        let long = "z".repeat(MAX_EXPANSION);
        assert_eq!(i18n.t("few", &Args::new().var("x", long.as_str())), "few");
        assert_eq!(i18n.t("few", &Args::new().var("x", "z")), "z".repeat(10));
    }

    /// A literal past the budget is logged quoted to its first 60
    /// characters (cut on a character, not a byte) and its size, and
    /// shown unfilled.
    #[test]
    fn a_literal_past_the_budget_is_quoted_short_and_shown_unfilled() {
        let short = "Short $t(l0)";
        assert_eq!(
            literal_over_budget(short),
            format!("\"{short}\" expands past {MAX_EXPANSION} bytes (shown unfilled)")
        );
        let long = format!("{} $t(l0)", "é".repeat(70));
        assert_eq!(
            literal_over_budget(&long),
            format!(
                "\"{}… (147 bytes)\" expands past {MAX_EXPANSION} bytes (shown unfilled)",
                "é".repeat(60)
            )
        );
        let i18n = I18n::english(fanned_out(16, 8, "xxxxxxxx"));
        assert_eq!(i18n.fill(&long, &Args::new()), long);
        assert!(logged(&literal_over_budget(&long)));
    }

    /// The checker's probe logs nothing, not even a `$t()` that resolves
    /// nowhere or loops; a real lookup of the same key still does.
    #[test]
    fn the_budget_probe_logs_nothing() {
        let mut catalog = Catalog::default();
        let json = r#"{"probe": {"broken": "$t(probe.nowhere)",
            "l1": "$t(probe.l2)", "l2": "$t(probe.l1)"}}"#;
        catalog.add_json("t/en.json".into(), "en", json, false);
        let i18n = I18n::probe(Arc::new(catalog), &english());
        for key in ["probe.broken", "probe.l1", "probe.l2"] {
            assert!(!i18n.exceeds_budget(key));
        }
        let looped = |path: [&str; 2]| too_deep(&path.map(String::from), path[0]);
        assert!(!logged(&missing_key("probe.nowhere")));
        assert!(!logged(&looped(["probe.l1", "probe.l2"])));
        assert!(!logged(&looped(["probe.l2", "probe.l1"])));
        assert_eq!(i18n.t("probe.l1", &Args::new().count(1)), "probe.l1");
        assert!(logged(&looped(["probe.l1", "probe.l2"])));
    }

    /// Dates and times follow the region locale; an impossible day or
    /// time falls back to ISO 8601 / `HH:MM`.
    #[cfg(feature = "datetime")]
    #[test]
    fn dates_and_times_follow_the_region_locale() {
        let date = DateArg {
            year: 2026,
            month: 3,
            day: 12,
        };
        assert_eq!(i18n("fr").format_date(date), "12 mars 2026");
        assert!(i18n("en").format_date(date).contains("2026"));
        let impossible = DateArg {
            day: 31,
            month: 2,
            ..date
        };
        assert_eq!(i18n("fr").format_date(impossible), "2026-02-31");
        let time = TimeArg {
            hour: 18,
            minute: 12,
        };
        assert_eq!(i18n("fr").format_time(time), "18:12");
        assert!(i18n("en-US").format_time(time).contains("PM"));
        assert_eq!(
            i18n("fr").format_time(TimeArg {
                hour: 25,
                minute: 0
            }),
            "25:00"
        );
        let args = Args::new().var("day", date);
        assert_eq!(i18n("fr").fill("le {{day}}", &args), "le 12 mars 2026");
    }
}
