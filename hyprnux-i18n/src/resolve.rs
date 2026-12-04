//! The UI language and the formatting region, over already-read inputs:
//! `--lang` if given, else the Hyprnux-apps language (`i18n.language`),
//! else the account's (`i18n.accountLanguage`), else the computer's:
//! `"auto"` follows the next-login baseline (the account's `locale.conf`,
//! else `/etc/locale.conf`, read by [`crate::io::read_baseline`]), never
//! the process's own environment. The baseline is the only environment
//! there is: `LANGUAGE` → `LC_MESSAGES` → `LANG`.

use crate::baseline::Baseline;
use crate::locale::{self, Locale};

/// What the UI language is resolved from.
#[derive(Debug, Clone, Copy)]
pub struct LanguageInputs<'a> {
    /// `--lang`, when given.
    pub language_override: Option<&'a str>,
    /// The `i18n.language` value (`"auto"` or a tag).
    pub language: &'a str,
    /// The `i18n.accountLanguage` value (`"auto"` or a tag).
    pub account_language: &'a str,
    /// The next-login baseline.
    pub baseline: &'a Baseline,
}

/// The UI locale and the fallback chain a lookup walks for it.
pub fn language(inputs: &LanguageInputs<'_>) -> (Locale, Vec<Locale>) {
    let setting = match inputs.language_override {
        Some(language) => language,
        None if !locale::is_auto(inputs.language) => inputs.language,
        None => inputs.account_language,
    };
    locale::resolve_language_and_chain(setting, baseline_env(inputs.baseline))
}

/// The baseline read as an environment (only its own variables exist).
fn baseline_env(baseline: &Baseline) -> impl Fn(&str) -> Option<String> + '_ {
    |var| baseline.get(var).map(str::to_string)
}

/// The number-formatting region: the `i18n.region` setting (`"auto"` —
/// the default — follows the baseline's `LC_NUMERIC`/`LC_TIME`, then
/// `LANG`, then the resolved language `ui_locale`; see
/// [`locale::resolve_region`]).
pub fn region(setting: &str, baseline: &Baseline, ui_locale: &Locale) -> Locale {
    // The resolver asks for `LC_NUMERIC` (numbers); the baseline answers
    // with its own formats order, LC_NUMERIC → LC_TIME → LANG, so the
    // shell and the apps agree.
    let env = |var: &str| {
        (var == "LC_NUMERIC")
            .then(|| baseline.region_locale().map(str::to_string))
            .flatten()
    };
    locale::resolve_region(setting, env, ui_locale)
}

#[cfg(test)]
mod tests {
    use super::*;

    // -- "auto" follows the next-login baseline, never the process env --

    fn baseline(text: &str) -> Baseline {
        Baseline::parse(text)
    }

    fn language_of(over: Option<&str>, lang: &str, account: &str, conf: &str) -> String {
        let baseline = baseline(conf);
        language(&LanguageInputs {
            language_override: over,
            language: lang,
            account_language: account,
            baseline: &baseline,
        })
        .0
        .to_string()
    }

    fn region_of(setting: &str, conf: &str, ui: &str) -> String {
        region(setting, &baseline(conf), &locale::parse_tag(ui).unwrap()).to_string()
    }

    #[test]
    fn auto_language_reads_language_then_lc_messages_then_lang() {
        let all = "LANGUAGE=de:fr\nLC_MESSAGES=es_ES.UTF-8\nLANG=it_IT.UTF-8\n";
        assert_eq!(language_of(None, "auto", "auto", all), "de");
        let no_language = "LC_MESSAGES=es_ES.UTF-8\nLANG=it_IT.UTF-8\n";
        assert_eq!(language_of(None, "auto", "auto", no_language), "es-ES");
        assert_eq!(
            language_of(None, "auto", "auto", "LANG=it_IT.UTF-8\n"),
            "it-IT"
        );
        assert_eq!(language_of(None, "auto", "auto", ""), "en");
    }

    #[test]
    fn explicit_settings_and_the_flag_beat_the_baseline() {
        let conf = "LANG=fr_FR.UTF-8\n";
        assert_eq!(language_of(None, "de", "es", conf), "de");
        assert_eq!(language_of(None, "auto", "es", conf), "es");
        assert_eq!(language_of(Some("pl"), "de", "es", conf), "pl");
    }

    #[test]
    fn auto_region_reads_lc_numeric_then_lc_time_then_lang_then_the_language() {
        let all = "LC_NUMERIC=de_DE.UTF-8\nLC_TIME=es_ES.UTF-8\nLANG=it_IT.UTF-8\n";
        assert_eq!(region_of("auto", all, "en"), "de-DE");
        assert_eq!(
            region_of("auto", "LC_TIME=es_ES.UTF-8\nLANG=it_IT.UTF-8\n", "en"),
            "es-ES"
        );
        assert_eq!(region_of("auto", "LANG=it_IT.UTF-8\n", "en"), "it-IT");
        assert_eq!(region_of("auto", "", "fr"), "fr");
        assert_eq!(region_of("pt-BR", all, "en"), "pt-BR");
    }

    /// The process environment has no way in: the resolvers take only the
    /// baseline. A conflicting `LANG` in the process (read through an
    /// injected reader, not `set_var`) changes nothing.
    #[test]
    fn the_process_environment_is_ignored() {
        let process_env = |var: &str| (var == "LANG").then(|| "ja_JP.UTF-8".to_string());
        assert_eq!(process_env("LANG").as_deref(), Some("ja_JP.UTF-8"));
        let conf = "LANG=fr_FR.UTF-8\nLC_MESSAGES=en_US.UTF-8\n";
        assert_eq!(language_of(None, "auto", "auto", conf), "en-US");
        assert_eq!(region_of("auto", conf, "en-US"), "fr-FR");
    }

    /// An empty or capitalised `i18n.language` means "auto", as `locale`
    /// reads it: the account's language applies, not the baseline's
    /// language.
    #[test]
    fn an_empty_or_capitalised_auto_language_follows_the_account() {
        let conf = "LANG=fr_FR.UTF-8\n";
        for auto in ["", " ", "Auto", "AUTO", " auto "] {
            assert_eq!(language_of(None, auto, "de", conf), "de", "{auto:?}");
        }
        assert_eq!(language_of(None, "Auto", "auto", conf), "fr-FR");
    }

    /// French UI kept by an explicit `i18n.language`; "auto" everywhere
    /// would give English messages and French formats.
    #[test]
    fn an_explicit_language_beats_the_baseline_messages() {
        let conf = "LANG=fr_FR.UTF-8\nLC_MESSAGES=en_US.UTF-8\n";
        assert_eq!(language_of(None, "fr", "auto", conf), "fr");
        assert_eq!(language_of(None, "auto", "auto", conf), "en-US");
        assert_eq!(region_of("auto", conf, "en-US"), "fr-FR");
    }
}
