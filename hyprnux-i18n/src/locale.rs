//! Which language to show: the `i18n.language` setting, the POSIX locale
//! environment, and the fallback chain a lookup walks (`fr-CA` → `fr` → `en`).

use icu_locale::fallback::{LocaleFallbackConfig, LocaleFallbackerWithConfig};
pub use icu_locale::Locale;
use icu_locale::{DataLocale, LocaleFallbacker};

/// The source language: every catalog key exists in `en`, and every
/// fallback chain ends with it.
pub fn english() -> Locale {
    icu_locale::locale!("en")
}

/// Parses a BCP-47 tag (`"fr-CA"`, case-insensitive, `_` accepted as a
/// separator) into a normalized [`Locale`]. `None` for anything else,
/// including the undetermined `und`.
pub fn parse_tag(tag: &str) -> Option<Locale> {
    let tag = tag.trim().replace('_', "-");
    Locale::try_from_str(&tag)
        .ok()
        .filter(|locale| !locale.id.language.is_unknown())
}

/// Parses a POSIX locale name (`fr_FR.UTF-8@euro` → `fr-FR`): the codeset
/// and modifier are dropped, and `C`/`POSIX` mean English.
pub fn parse_posix_locale(value: &str) -> Option<Locale> {
    let name = value.split('@').next().unwrap_or_default();
    let name = name.split('.').next().unwrap_or_default().trim();
    match name {
        "C" | "POSIX" => Some(english()),
        _ => parse_tag(name),
    }
}

/// Whether a POSIX locale name (codeset/modifier already stripped, or not)
/// names the `C`/`POSIX` locale, i.e. "no locale set".
fn is_posix_c_locale(value: &str) -> bool {
    let name = value.split('@').next().unwrap_or_default();
    let name = name.split('.').next().unwrap_or_default().trim();
    matches!(name, "C" | "POSIX")
}

/// Deprecated ISO 639 codes CLDR/ICU4X canonicalize before a plural-rules
/// lookup (`tl`→`fil`, `mo`→`ro`, `iw`→`he`, `in`→`id`, `ji`→`yi`) — the
/// rest of the resolver (catalog fallback, display) never canonicalizes
/// these; only [`plural_locale`] does.
const PLURAL_ALIASES: &[(&str, &str)] = &[
    ("tl", "fil"),
    ("mo", "ro"),
    ("iw", "he"),
    ("in", "id"),
    ("ji", "yi"),
];

/// The locale a plural-rules lookup uses for `locale`: its language only,
/// with a deprecated code canonicalized (`PLURAL_ALIASES`) — script and
/// region never change plural rules, so `sr-Latn` gets `sr`'s rules and
/// `tl-PH` gets `fil`'s, instead of ICU4X finding no exact-tag data and
/// silently falling back to the catchall `other` category for every count.
/// A language ICU4X 2.3's compiled data doesn't ship at all (`an`, `ars`,
/// `ce`, `gsw`, `kl`, `se`, `yi`, `wa`…) still resolves to `other` this way
/// — a known gap, not something this function can paper over.
pub fn plural_locale(locale: &Locale) -> Locale {
    let language = locale.id.language.to_string();
    let language = PLURAL_ALIASES
        .iter()
        .find(|(from, _)| *from == language)
        .map_or(language.as_str(), |(_, to)| to);
    parse_tag(language).unwrap_or_else(english)
}

/// The system language: the first non-empty of `LC_ALL`, `LC_MESSAGES`
/// and `LANG` (read through `env`, so tests can inject one), English when
/// none is set or the value can't be parsed. Ignores `LANGUAGE`; see
/// [`resolve_language_and_chain`] for the full env-resolution order.
pub(crate) fn system_locale(env: impl Fn(&str) -> Option<String>) -> Locale {
    messages_locale(&env).unwrap_or_else(english)
}

/// `LC_ALL` → `LC_MESSAGES` → `LANG`, parsed (`C`/`POSIX` → English),
/// `None` when none of the three is set at all — distinct from "set to
/// `C`/`POSIX`", which parses to `Some(english())`: gettext's `LANGUAGE`
/// gating (see [`resolve_language_and_chain`]) needs to tell the two
/// apart, so this stays split from the POSIX-name parse instead of
/// collapsing straight to a `Locale`.
fn messages_locale(env: &impl Fn(&str) -> Option<String>) -> Option<Locale> {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|var| env(var).filter(|value| !value.trim().is_empty()))
        .and_then(|value| parse_posix_locale(&value))
}

/// Whether `LC_ALL` → `LC_MESSAGES` → `LANG` resolves to nothing or to
/// `C`/`POSIX` — gettext ignores `LANGUAGE` in that case.
fn no_messages_locale_set(env: &impl Fn(&str) -> Option<String>) -> bool {
    let raw = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|var| env(var).filter(|value| !value.trim().is_empty()));
    match raw {
        None => true,
        Some(value) => is_posix_c_locale(&value),
    }
}

/// `LANGUAGE`'s colon-separated priority list (gettext syntax,
/// `LANGUAGE=de:fr` tries German then French), parsed in order with
/// unparsable entries dropped. Empty when `LANGUAGE` is unset or empty.
fn language_priority_entries(env: &impl Fn(&str) -> Option<String>) -> Vec<Locale> {
    env("LANGUAGE")
        .filter(|value| !value.trim().is_empty())
        .map(|value| value.split(':').filter_map(parse_tag).collect())
        .unwrap_or_default()
}

/// The fallback chain [`resolve_language_and_chain`] walks for a
/// `LANGUAGE` priority list: each entry's own [`fallback_chain`],
/// concatenated in priority order with duplicates dropped. The English a
/// non-English entry's chain ends on is a last resort, not a choice: it
/// moves to a single guaranteed trailing one, so `LANGUAGE=de:fr` yields
/// `[de, fr, en]` rather than `[de, en, fr]` (which would let English
/// strings win over French ones). English the list asks for, as an entry
/// or as an English entry's own parent, keeps its place: `LANGUAGE=en:fr`
/// yields `[en, fr]`, `LANGUAGE=en_US:fr` `[en-US, en, fr]`.
fn language_priority_chain(entries: &[Locale]) -> Vec<Locale> {
    let english = english();
    let mut chain: Vec<Locale> = Vec::new();
    for entry in entries {
        let asks_for_english = entry.id.language == english.id.language;
        for locale in fallback_chain(entry) {
            if (asks_for_english || locale != english) && !chain.contains(&locale) {
                chain.push(locale);
            }
        }
    }
    if !chain.contains(&english) {
        chain.push(english);
    }
    chain
}

/// The system language and the chain a lookup walks for it, for the
/// `i18n.language` `"auto"` setting: `LANGUAGE`'s priority list when it
/// applies, else `LC_ALL` → `LC_MESSAGES` → `LANG`, else English.
///
/// `LANGUAGE` is honored the gettext way: it's read only once `LC_ALL` /
/// `LC_MESSAGES` / `LANG` themselves resolve to an actual locale (not
/// unset, not `C`/`POSIX`) — a `LANG=fr_FR.UTF-8` system with no
/// `LC_MESSAGES` override still lets `LANGUAGE=de:fr` pick German, but a
/// bare `C` locale (a minimal container, a script) shows English
/// regardless of `LANGUAGE`.
fn system_locale_and_chain(env: impl Fn(&str) -> Option<String>) -> (Locale, Vec<Locale>) {
    if !no_messages_locale_set(&env) {
        let entries = language_priority_entries(&env);
        if let Some(primary) = entries.first().cloned() {
            return (primary, language_priority_chain(&entries));
        }
    }
    let locale = system_locale(env);
    let chain = fallback_chain(&locale);
    (locale, chain)
}

/// Whether an `i18n.language`, `i18n.accountLanguage` or `i18n.region`
/// setting means `"auto"`: empty, or `auto` in any letter case, spaces
/// around ignored. The one check every resolver makes.
pub fn is_auto(setting: &str) -> bool {
    let setting = setting.trim();
    setting.is_empty() || setting.eq_ignore_ascii_case("auto")
}

/// The language for the `i18n.language` setting: `"auto"` (or empty)
/// follows `system_locale`, anything else is a BCP-47 tag. An invalid
/// tag falls back to the system language, with a warning. See
/// [`resolve_language_and_chain`] for the fallback chain that goes with
/// this language (not always just `fallback_chain(&locale)` — see that
/// function's doc), which every current caller needs and so uses instead;
/// kept as the resolver's own minimal-surface API for a caller that only
/// wants the language itself (a diagnostic, a future CLI flag echoing it
/// back).
pub fn resolve_language(setting: &str, env: impl Fn(&str) -> Option<String>) -> Locale {
    resolve_language_and_chain(setting, env).0
}

/// [`resolve_language`], plus the chain a lookup should walk for it —
/// `fallback_chain(&locale)` for an explicit `i18n.language` tag, but
/// `LANGUAGE`'s own priority-list chain (`language_priority_chain`) when
/// the setting is `"auto"` and `LANGUAGE` applies (see
/// `system_locale_and_chain`): the resolution order is `i18n.language`
/// (when not `"auto"`) > `LANGUAGE` > `LC_ALL` > `LC_MESSAGES` > `LANG` >
/// `en`.
pub fn resolve_language_and_chain(
    setting: &str,
    env: impl Fn(&str) -> Option<String>,
) -> (Locale, Vec<Locale>) {
    let setting = setting.trim();
    if is_auto(setting) {
        return system_locale_and_chain(env);
    }
    match parse_tag(setting) {
        Some(locale) => {
            let chain = fallback_chain(&locale);
            (locale, chain)
        }
        None => {
            crate::log::warn(&format!(
                "\"{setting}\" is not a language tag, using the system language"
            ));
            system_locale_and_chain(env)
        }
    }
}

fn fallbacker() -> LocaleFallbackerWithConfig<'static> {
    LocaleFallbacker::new().for_config(LocaleFallbackConfig::default())
}

/// The form catalogs are stored under and fallback chains start with:
/// CLDR's normalization, which drops a script the language (and region)
/// already implies, and extensions such as `-u-…`. `zh-Hans` → `zh`,
/// `sr-Cyrl` → `sr`, `zh-Hans-CN` → `zh-CN`, while `zh-Hant` and `sr-Latn`
/// stay. A `zh-Hans.json` catalog and a `zh-CN` or `zh-Hans` UI thus meet
/// on `zh`.
pub fn canonical(locale: &Locale) -> Locale {
    fallbacker()
        .fallback_for(DataLocale::from(locale))
        .get()
        .into_locale()
}

/// The locales a lookup for `locale` tries, most specific first, always
/// ending with English: `fr-CA` → `[fr-CA, fr, en]`, `en-GB` →
/// `[en-GB, en-001, en]`, `zh-TW` → `[zh-TW, zh-Hant, en]`. Follows CLDR's
/// parent locales (ICU4X `LocaleFallbacker`). Every step is in
/// [`canonical`] form, starting with `canonical(locale)` itself.
pub fn fallback_chain(locale: &Locale) -> Vec<Locale> {
    let fallbacker = fallbacker();
    let mut iter = fallbacker.fallback_for(DataLocale::from(locale));
    let mut chain: Vec<Locale> = Vec::new();
    loop {
        let current = *iter.get();
        if current.is_unknown() {
            break;
        }
        let step = current.into_locale();
        if !chain.contains(&step) {
            chain.push(step);
        }
        iter.step();
    }
    let english = english();
    if !chain.contains(&english) {
        chain.push(english);
    }
    chain
}

/// The first of `vars` that's set to a real locale (through `env`), parsed
/// (`C`/`POSIX` → English); `None` when every one of `vars` is unset.
fn first_env_locale(vars: &[&str], env: &impl Fn(&str) -> Option<String>) -> Option<Locale> {
    vars.iter()
        .find_map(|var| env(var).filter(|value| !value.trim().is_empty()))
        .and_then(|value| parse_posix_locale(&value))
}

/// `i18n.region`'s `"auto"` for NUMBERS: `LC_ALL` → `LC_NUMERIC` → `LANG`,
/// falling back to `ui_locale` (the resolved `i18n.language`) when none of
/// the three is set. An explicit `C`/`POSIX` value still means English,
/// same as `system_locale` — it's `unset`, not `C`/`POSIX`, that falls
/// back to the UI language.
pub fn auto_region_numbers(env: impl Fn(&str) -> Option<String>, ui_locale: &Locale) -> Locale {
    first_env_locale(&["LC_ALL", "LC_NUMERIC", "LANG"], &env).unwrap_or_else(|| ui_locale.clone())
}

/// `i18n.region`'s `"auto"` for DATES: `LC_ALL` → `LC_TIME` → `LANG`, same
/// fallback rule as [`auto_region_numbers`] with `LC_TIME` standing in for
/// `LC_NUMERIC` (the POSIX category glibc itself uses for date/time
/// formatting). Assembled into the full setting resolution by
/// [`resolve_region_dates`]. Not read by Settings today — no control
/// formats a date (see `docs/translations.md`) — kept as the resolver's own
/// half of the `i18n.region` contract for a future date-formatting control,
/// or another consumer wanting the same resolution rule for its own date
/// patterns; this function and [`resolve_region_dates`] are the whole
/// mechanism, tested to the same standard as the number half, only without
/// a caller yet.
pub fn auto_region_dates(env: impl Fn(&str) -> Option<String>, ui_locale: &Locale) -> Locale {
    first_env_locale(&["LC_ALL", "LC_TIME", "LANG"], &env).unwrap_or_else(|| ui_locale.clone())
}

/// The `i18n.region` setting resolved to the locale numbers are formatted
/// for: `"auto"` (or empty) follows [`auto_region_numbers`], anything else
/// is a BCP-47 tag used verbatim (script/region/`-u-nu-*` and all — unlike
/// `i18n.language`, a region tag isn't looked up in any catalog fallback
/// chain, so it needs no canonicalization). An invalid tag falls back to
/// `"auto"`, with a warning. `ui_locale` is the already-resolved
/// `i18n.language`, i.e. [`resolve_language`]'s result — never re-resolved
/// here, so region resolution can't itself go looking at `LC_MESSAGES`.
///
/// For dates, use [`resolve_region_dates`] instead: an explicit tag means
/// the same thing for both, but `"auto"` needs to read `LC_TIME`, not
/// `LC_NUMERIC` — this function is numbers-only, not a shared "any
/// formatting" resolver, precisely so a date consumer doesn't silently
/// inherit the wrong env var.
pub fn resolve_region(
    setting: &str,
    env: impl Fn(&str) -> Option<String>,
    ui_locale: &Locale,
) -> Locale {
    let setting = setting.trim();
    if is_auto(setting) {
        return auto_region_numbers(env, ui_locale);
    }
    parse_tag(setting).unwrap_or_else(|| {
        crate::log::warn(&format!(
            "\"{setting}\" is not a language tag for i18n.region, using automatic formats"
        ));
        auto_region_numbers(env, ui_locale)
    })
}

/// [`resolve_region`]'s DATES counterpart: identical contract (an explicit
/// tag used verbatim, an invalid one falling back to `"auto"` with the same
/// warning), except `"auto"` follows [`auto_region_dates`] (`LC_ALL` →
/// `LC_TIME` → `LANG`) instead of [`auto_region_numbers`]. Not called by
/// Settings today, for the same reason as [`auto_region_dates`] — kept so
/// the day a control (here or in the shell) formats a date, the whole
/// `i18n.region` contract is already there, wired and tested, not just its
/// `auto` half.
pub fn resolve_region_dates(
    setting: &str,
    env: impl Fn(&str) -> Option<String>,
    ui_locale: &Locale,
) -> Locale {
    let setting = setting.trim();
    if is_auto(setting) {
        return auto_region_dates(env, ui_locale);
    }
    parse_tag(setting).unwrap_or_else(|| {
        crate::log::warn(&format!(
            "\"{setting}\" is not a language tag for i18n.region, using automatic formats"
        ));
        auto_region_dates(env, ui_locale)
    })
}

/// CLDR `supplemental/hourCycle`'s `h12` regions this app is likely to
/// actually see (`i18n.region`, or the system locale it defaults to) —
/// every region left out defaults to 24h, the common case worldwide. Not
/// exhaustive of CLDR's own full `h12` list; extend it here, rather than
/// inventing a second mechanism, if another region comes up. See
/// [`prefers_12h`] for how this table is used (and overridden).
const TWELVE_HOUR_REGIONS: &[&str] = &["US", "CA", "AU", "NZ", "IN", "PH", "PK", "EG", "SA"];

/// Whether a `time` control should show a 12-hour clock (1-12 + an AM/PM
/// segment) rather than 24-hour (0-23), for `region` — the resolved
/// [`resolve_region`] locale every other number format already follows,
/// **not** `i18n.language` (a French UI with `i18n.region` left on
/// `"auto"` in the US still reads a 12h clock, same as its numbers already
/// read `1,234.5` rather than `1 234,5`).
///
/// An explicit Unicode `-u-hc-` extension on `region` always wins over the
/// table below (`"en-US-u-hc-h23"` shows 24h despite `US`): only `h12`/
/// `h23` are recognized, matching the two values a manifest author or a
/// `LC_NUMERIC=…-u-hc-h23`-style override would actually write; any other
/// keyword (`h11`, `c12`, `c24`, a typo) is treated as "no override" and
/// falls through to the table, same as no `-u-hc-` at all.
///
/// ICU4X 2.3's crates already in this workspace (`icu_locale`,
/// `icu_decimal`, `icu_plurals`, `icu_normalizer` — see `Cargo.toml`) carry
/// no CLDR hourCycle-per-region data of their own — that lives in
/// `icu_datetime`'s compiled data, a crate this workspace doesn't depend
/// on and can't fetch without network access — so absent an explicit
/// `-u-hc-` extension this falls back to `TWELVE_HOUR_REGIONS`, hand-
/// maintained from CLDR's own `h12`/`h23` split instead.
///
/// `CA` is `h12` in CLDR, but only for its English form — Canadian French
/// (`fr-CA`) has always read 24h in this app, so the language is checked
/// for that one region before the table.
pub fn prefers_12h(region: &Locale) -> bool {
    if let Some(explicit) = hour_cycle_extension(region) {
        return explicit;
    }
    let Some(subtag) = region.id.region else {
        return false;
    };
    if subtag.as_str() == "CA" && region.id.language.as_str() == "fr" {
        return false;
    }
    TWELVE_HOUR_REGIONS.contains(&subtag.as_str())
}

/// `region`'s own `-u-hc-` extension, if any, as [`prefers_12h`]'s
/// `Some(true)`/`Some(false)` override — see that function's own doc for
/// which keywords are recognized.
fn hour_cycle_extension(region: &Locale) -> Option<bool> {
    use icu_locale::extensions::unicode::{key, value};

    let keyword = region.extensions.unicode.keywords.get(&key!("hc"))?;
    if keyword == &value!("h12") {
        Some(true)
    } else if keyword == &value!("h23") {
        Some(false)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(chain: &[Locale]) -> Vec<String> {
        chain.iter().map(ToString::to_string).collect()
    }

    fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        }
    }

    #[test]
    fn posix_locales_drop_codeset_and_modifier() {
        assert_eq!(
            parse_posix_locale("fr_FR.UTF-8@euro").map(|l| l.to_string()),
            Some("fr-FR".to_string())
        );
        assert_eq!(
            parse_posix_locale("de_DE.UTF-8").map(|l| l.to_string()),
            Some("de-DE".to_string())
        );
        assert_eq!(
            parse_posix_locale("pt_BR").map(|l| l.to_string()),
            Some("pt-BR".to_string())
        );
    }

    #[test]
    fn c_and_posix_locales_mean_english() {
        assert_eq!(parse_posix_locale("C"), Some(english()));
        assert_eq!(parse_posix_locale("C.UTF-8"), Some(english()));
        assert_eq!(parse_posix_locale("POSIX"), Some(english()));
    }

    #[test]
    fn tags_are_normalized_and_garbage_is_rejected() {
        assert_eq!(
            parse_tag("FR-ca").map(|l| l.to_string()),
            Some("fr-CA".to_string())
        );
        assert_eq!(parse_tag("not a tag"), None);
        assert_eq!(parse_tag("und"), None);
        assert_eq!(parse_tag(""), None);
    }

    #[test]
    fn system_locale_reads_lc_all_then_lc_messages_then_lang() {
        let all = [
            ("LC_ALL", "de_DE.UTF-8"),
            ("LC_MESSAGES", "es_ES.UTF-8"),
            ("LANG", "fr_FR.UTF-8"),
        ];
        assert_eq!(system_locale(env(&all)).to_string(), "de-DE");
        let messages = [("LC_ALL", ""), ("LC_MESSAGES", "es_ES"), ("LANG", "fr_FR")];
        assert_eq!(system_locale(env(&messages)).to_string(), "es-ES");
        let lang = [("LANG", "fr_FR.UTF-8@euro")];
        assert_eq!(system_locale(env(&lang)).to_string(), "fr-FR");
        assert_eq!(system_locale(env(&[])), english());
    }

    #[test]
    fn the_setting_picks_a_language_or_follows_the_system() {
        let lang = [("LANG", "fr_FR.UTF-8")];
        assert_eq!(resolve_language("auto", env(&lang)).to_string(), "fr-FR");
        assert_eq!(resolve_language("", env(&lang)).to_string(), "fr-FR");
        assert_eq!(resolve_language("en", env(&lang)).to_string(), "en");
        assert_eq!(
            resolve_language("!!invalid", env(&lang)).to_string(),
            "fr-FR"
        );
    }

    #[test]
    fn regional_locales_fall_back_to_their_language_then_english() {
        let fr_ca = parse_tag("fr-CA").unwrap();
        assert_eq!(tags(&fallback_chain(&fr_ca)), ["fr-CA", "fr", "en"]);
        assert_eq!(tags(&fallback_chain(&english())), ["en"]);
        let de = parse_tag("de").unwrap();
        assert_eq!(tags(&fallback_chain(&de)), ["de", "en"]);
    }

    #[test]
    fn canonical_forms_drop_implied_scripts_only() {
        let canonical = |tag: &str| canonical(&parse_tag(tag).unwrap()).to_string();
        assert_eq!(canonical("zh-Hans"), "zh");
        assert_eq!(canonical("zh-Hans-CN"), "zh-CN");
        assert_eq!(canonical("sr-Cyrl"), "sr");
        assert_eq!(canonical("az-Latn"), "az");
        assert_eq!(canonical("zh-Hant"), "zh-Hant");
        assert_eq!(canonical("sr-Latn"), "sr-Latn");
        assert_eq!(canonical("fr-CA"), "fr-CA");
        assert_eq!(canonical("de-DE-u-nu-latn"), "de-DE");
    }

    #[test]
    fn chains_start_with_the_canonical_form() {
        let chain = |tag: &str| tags(&fallback_chain(&parse_tag(tag).unwrap()));
        assert_eq!(chain("zh-Hans"), ["zh", "en"]);
        assert_eq!(chain("zh-CN"), ["zh-CN", "zh", "en"]);
        assert_eq!(chain("zh-TW"), ["zh-TW", "zh-Hant", "en"]);
        assert_eq!(chain("sr-Cyrl"), ["sr", "en"]);
        assert_eq!(chain("sr-RS"), ["sr-RS", "sr", "en"]);
        for tag in ["zh-Hans", "zh-TW", "sr-Latn", "fr-CA", "en-GB", "pt-BR"] {
            let locale = parse_tag(tag).unwrap();
            assert_eq!(
                fallback_chain(&locale)[0],
                canonical(&locale),
                "{tag}: the chain starts with the canonical form"
            );
        }
    }

    /// The exact examples `docs/translations.md` documents (spec point 1).
    #[test]
    fn documented_fallback_chains() {
        let chain = |tag: &str| tags(&fallback_chain(&parse_tag(tag).unwrap()));
        assert_eq!(chain("en-GB"), ["en-GB", "en-001", "en"]);
        assert_eq!(chain("es-MX"), ["es-MX", "es-419", "es", "en"]);
        assert_eq!(chain("pt-AO"), ["pt-AO", "pt-PT", "pt", "en"]);
        assert_eq!(chain("zh-TW"), ["zh-TW", "zh-Hant", "en"], "never zh");
        assert_eq!(chain("sr-Latn"), ["sr-Latn", "en"]);
        assert_eq!(chain("nb"), ["nb", "no", "en"]);
    }

    #[test]
    fn plural_locale_strips_script_and_region() {
        let sr = parse_tag("sr").unwrap();
        assert_eq!(plural_locale(&parse_tag("sr-Latn").unwrap()), sr);
        assert_eq!(plural_locale(&parse_tag("sr-RS").unwrap()), sr);
        assert_eq!(plural_locale(&sr), sr);
    }

    #[test]
    fn plural_locale_canonicalizes_deprecated_aliases() {
        assert_eq!(
            plural_locale(&parse_tag("tl").unwrap()),
            parse_tag("fil").unwrap()
        );
        assert_eq!(
            plural_locale(&parse_tag("mo").unwrap()),
            parse_tag("ro").unwrap()
        );
        assert_eq!(
            plural_locale(&parse_tag("iw").unwrap()),
            parse_tag("he").unwrap()
        );
        assert_eq!(
            plural_locale(&parse_tag("in").unwrap()),
            parse_tag("id").unwrap()
        );
        assert_eq!(
            plural_locale(&parse_tag("ji").unwrap()),
            parse_tag("yi").unwrap()
        );
        // An alias with a region still canonicalizes and drops it.
        assert_eq!(
            plural_locale(&parse_tag("tl-PH").unwrap()),
            parse_tag("fil").unwrap()
        );
    }

    #[test]
    fn language_priority_entries_are_parsed_in_order() {
        let entries = language_priority_entries(&env(&[("LANGUAGE", "de:fr:garbage:it")]));
        assert_eq!(tags(&entries), ["de", "fr", "it"]);
        assert!(language_priority_entries(&env(&[])).is_empty());
        assert!(language_priority_entries(&env(&[("LANGUAGE", "")])).is_empty());
    }

    #[test]
    fn language_priority_chain_orders_entries_before_a_single_trailing_english() {
        let entries: Vec<Locale> = ["de", "fr"].map(|t| parse_tag(t).unwrap()).into();
        assert_eq!(tags(&language_priority_chain(&entries)), ["de", "fr", "en"]);
        // A regional entry's own chain is kept, still before the next entry.
        let entries: Vec<Locale> = ["fr-CA", "de"].map(|t| parse_tag(t).unwrap()).into();
        assert_eq!(
            tags(&language_priority_chain(&entries)),
            ["fr-CA", "fr", "de", "en"]
        );
        // Repeats (even non-adjacent) collapse.
        let entries: Vec<Locale> = ["fr", "de", "fr"].map(|t| parse_tag(t).unwrap()).into();
        assert_eq!(tags(&language_priority_chain(&entries)), ["fr", "de", "en"]);
    }

    #[test]
    fn english_asked_for_in_language_keeps_its_place() {
        let chain = |list: &[&str]| {
            let entries: Vec<Locale> = list.iter().map(|t| parse_tag(t).unwrap()).collect();
            tags(&language_priority_chain(&entries))
        };
        assert_eq!(chain(&["en", "fr"]), ["en", "fr"]);
        assert_eq!(chain(&["fr", "en", "de"]), ["fr", "en", "de"]);
        // An English entry's own parents are English it asked for too.
        assert_eq!(chain(&["en-US", "fr"]), ["en-US", "en", "fr"]);
        assert_eq!(chain(&["en-GB", "fr"]), ["en-GB", "en-001", "en", "fr"]);
        assert_eq!(chain(&["en-US", "en"]), ["en-US", "en"]);
        // The English a French entry falls back to still waits at the end.
        assert_eq!(chain(&["fr-CA", "en-US"]), ["fr-CA", "fr", "en-US", "en"]);
    }

    #[test]
    fn a_french_system_asking_for_english_first_gets_english() {
        let vars = [("LANG", "fr_FR.UTF-8"), ("LANGUAGE", "en:fr")];
        let (locale, chain) = system_locale_and_chain(env(&vars));
        assert_eq!(locale.to_string(), "en");
        assert_eq!(tags(&chain), ["en", "fr"]);
    }

    #[test]
    fn language_is_ignored_once_lc_messages_resolves_to_c_or_posix() {
        // No LC_* at all: LANGUAGE is still ignored (nothing is "set").
        let (locale, chain) = system_locale_and_chain(env(&[("LANGUAGE", "de:fr")]));
        assert_eq!(locale.to_string(), "en");
        assert_eq!(tags(&chain), ["en"]);

        // LC_MESSAGES explicitly C: same, even though LANG is real.
        let vars = [
            ("LC_MESSAGES", "C"),
            ("LANG", "fr_FR.UTF-8"),
            ("LANGUAGE", "de"),
        ];
        let (locale, _) = system_locale_and_chain(env(&vars));
        assert_eq!(locale.to_string(), "en");
    }

    #[test]
    fn language_applies_once_any_lc_var_names_a_real_locale() {
        let vars = [("LANG", "fr_FR.UTF-8"), ("LANGUAGE", "de:fr")];
        let (locale, chain) = system_locale_and_chain(env(&vars));
        assert_eq!(locale.to_string(), "de");
        assert_eq!(tags(&chain), ["de", "fr", "en"]);
    }

    #[test]
    fn without_language_the_order_stays_lc_all_then_lc_messages_then_lang() {
        let vars = [
            ("LC_ALL", "de_DE.UTF-8"),
            ("LC_MESSAGES", "es_ES"),
            ("LANG", "fr_FR"),
        ];
        let (locale, chain) = system_locale_and_chain(env(&vars));
        assert_eq!(locale.to_string(), "de-DE");
        assert_eq!(tags(&chain), ["de-DE", "de", "en"]);
    }

    #[test]
    fn resolve_language_and_chain_prefers_the_explicit_setting_over_language() {
        let vars = [("LANGUAGE", "de:fr"), ("LANG", "fr_FR.UTF-8")];
        let (locale, chain) = resolve_language_and_chain("es", env(&vars));
        assert_eq!(locale.to_string(), "es");
        assert_eq!(tags(&chain), ["es", "en"]);

        // "auto" falls through to LANGUAGE.
        let (locale, chain) = resolve_language_and_chain("auto", env(&vars));
        assert_eq!(locale.to_string(), "de");
        assert_eq!(tags(&chain), ["de", "fr", "en"]);

        // An invalid setting falls back to the system language, LANGUAGE
        // included, with a warning (printed, not asserted here).
        let (locale, _) = resolve_language_and_chain("!!invalid", env(&vars));
        assert_eq!(locale.to_string(), "de");
    }

    #[test]
    fn auto_region_numbers_prefers_lc_all_then_lc_numeric_then_lang() {
        let en_us = parse_tag("en-US").unwrap();
        let vars = [
            ("LC_ALL", "de_DE.UTF-8"),
            ("LC_NUMERIC", "es_ES"),
            ("LANG", "fr_FR"),
        ];
        assert_eq!(auto_region_numbers(env(&vars), &en_us).to_string(), "de-DE");
        let vars = [("LC_NUMERIC", "es_ES"), ("LANG", "fr_FR")];
        assert_eq!(auto_region_numbers(env(&vars), &en_us).to_string(), "es-ES");
        let vars = [("LANG", "fr_FR.UTF-8")];
        assert_eq!(auto_region_numbers(env(&vars), &en_us).to_string(), "fr-FR");
    }

    #[test]
    fn auto_region_numbers_falls_back_to_the_ui_language_when_unset() {
        let fr = parse_tag("fr").unwrap();
        assert_eq!(auto_region_numbers(env(&[]), &fr), fr);
    }

    #[test]
    fn auto_region_numbers_treats_an_explicit_c_locale_as_english_not_the_ui_language() {
        let fr = parse_tag("fr").unwrap();
        let vars = [("LC_NUMERIC", "C")];
        assert_eq!(auto_region_numbers(env(&vars), &fr), english());
    }

    #[test]
    fn auto_region_dates_prefers_lc_all_then_lc_time_then_lang() {
        let en_us = parse_tag("en-US").unwrap();
        let vars = [
            ("LC_ALL", "de_DE.UTF-8"),
            ("LC_TIME", "ja_JP"),
            ("LANG", "fr_FR"),
        ];
        assert_eq!(auto_region_dates(env(&vars), &en_us).to_string(), "de-DE");
        let vars = [("LC_TIME", "ja_JP"), ("LANG", "fr_FR")];
        assert_eq!(auto_region_dates(env(&vars), &en_us).to_string(), "ja-JP");
        let vars = [("LANG", "fr_FR.UTF-8")];
        assert_eq!(auto_region_dates(env(&vars), &en_us).to_string(), "fr-FR");
    }

    #[test]
    fn auto_region_dates_falls_back_to_the_ui_language_when_unset() {
        let fr = parse_tag("fr").unwrap();
        assert_eq!(auto_region_dates(env(&[]), &fr), fr);
    }

    #[test]
    fn auto_region_dates_treats_an_explicit_c_locale_as_english_not_the_ui_language() {
        let fr = parse_tag("fr").unwrap();
        let vars = [("LC_TIME", "C")];
        assert_eq!(auto_region_dates(env(&vars), &fr), english());
    }

    #[test]
    fn resolve_region_picks_an_explicit_tag_or_follows_auto() {
        let en_us = parse_tag("en-US").unwrap();
        let fr_fr = parse_tag("fr-FR").unwrap();
        assert_eq!(resolve_region("fr-FR", env(&[]), &en_us), fr_fr);
        assert_eq!(resolve_region("auto", env(&[]), &en_us), en_us);
        assert_eq!(resolve_region("", env(&[]), &en_us), en_us);
        // An invalid tag falls back to automatic resolution, with a warning.
        assert_eq!(resolve_region("!!invalid", env(&[]), &en_us), en_us);
    }

    #[test]
    fn resolve_region_dates_picks_an_explicit_tag_or_follows_auto() {
        let en_us = parse_tag("en-US").unwrap();
        let fr_fr = parse_tag("fr-FR").unwrap();
        assert_eq!(resolve_region_dates("fr-FR", env(&[]), &en_us), fr_fr);
        assert_eq!(resolve_region_dates("auto", env(&[]), &en_us), en_us);
        assert_eq!(resolve_region_dates("", env(&[]), &en_us), en_us);
        // An invalid tag falls back to automatic resolution, with a warning.
        assert_eq!(resolve_region_dates("!!invalid", env(&[]), &en_us), en_us);
    }

    /// The `time` control: the four regions this test itself
    /// names — `en-US` reads 12h, `fr-FR`/`en-GB` read 24h (not in the
    /// table), and `fr-CA` reads 24h despite `CA` being a 12h region,
    /// because the language is French.
    #[test]
    fn prefers_12h_follows_the_documented_regions() {
        assert!(prefers_12h(&parse_tag("en-US").unwrap()), "en-US: 12h");
        assert!(!prefers_12h(&parse_tag("fr-FR").unwrap()), "fr-FR: 24h");
        assert!(!prefers_12h(&parse_tag("en-GB").unwrap()), "en-GB: 24h");
        assert!(
            !prefers_12h(&parse_tag("fr-CA").unwrap()),
            "fr-CA: 24h despite CA being a 12h region"
        );
    }

    #[test]
    fn prefers_12h_follows_english_canada_but_not_french_canada() {
        assert!(prefers_12h(&parse_tag("en-CA").unwrap()));
        assert!(!prefers_12h(&parse_tag("fr-CA").unwrap()));
    }

    #[test]
    fn prefers_12h_covers_every_documented_region() {
        for region in ["US", "CA", "AU", "NZ", "IN", "PH", "PK", "EG", "SA"] {
            let tag = format!("en-{region}");
            assert!(
                prefers_12h(&parse_tag(&tag).unwrap()),
                "{tag} should prefer a 12h clock"
            );
        }
    }

    #[test]
    fn prefers_12h_defaults_to_24h_for_an_unlisted_region() {
        assert!(!prefers_12h(&parse_tag("de-DE").unwrap()));
        assert!(!prefers_12h(&parse_tag("ja-JP").unwrap()));
        assert!(!prefers_12h(&english()), "no region at all: 24h");
    }

    #[test]
    fn prefers_12h_honors_an_explicit_hc_extension_over_the_region_table() {
        assert!(
            !prefers_12h(&parse_tag("en-US-u-hc-h23").unwrap()),
            "explicit h23 overrides a 12h region"
        );
        assert!(
            prefers_12h(&parse_tag("fr-FR-u-hc-h12").unwrap()),
            "explicit h12 overrides a 24h region"
        );
        assert!(
            prefers_12h(&parse_tag("fr-CA-u-hc-h12").unwrap()),
            "explicit h12 overrides the fr-CA language exception too"
        );
    }

    #[test]
    fn prefers_12h_ignores_an_unrecognized_hc_value_and_falls_back() {
        // `h11`/`c12`/`c24` aren't recognized (see `prefers_12h`'s own
        // doc) — same result as no `-u-hc-` extension at all.
        assert!(prefers_12h(&parse_tag("en-US-u-hc-h11").unwrap()));
        assert!(!prefers_12h(&parse_tag("fr-FR-u-hc-c12").unwrap()));
    }

    #[test]
    fn resolve_region_dates_auto_reads_lc_time_not_lc_numeric() {
        // The whole point of keeping the two resolvers separate: a
        // LC_NUMERIC-only override must not leak into date formatting, and
        // a LC_TIME-only override must not leak into number formatting.
        let en_us = parse_tag("en-US").unwrap();
        let vars = [("LC_NUMERIC", "es_ES"), ("LC_TIME", "ja_JP")];
        assert_eq!(
            resolve_region("auto", env(&vars), &en_us).to_string(),
            "es-ES"
        );
        assert_eq!(
            resolve_region_dates("auto", env(&vars), &en_us).to_string(),
            "ja-JP"
        );
    }
}
