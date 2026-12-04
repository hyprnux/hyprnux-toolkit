//! The shared resolution vectors (`tests/vectors/resolution.json`), run
//! against this crate's public API: the answers every implementation of
//! the Hyprnux language rules must give.

use std::sync::Arc;

use hyprnux_i18n::baseline::Baseline;
use hyprnux_i18n::locale::{fallback_chain, parse_tag};
use hyprnux_i18n::plural::{plural_categories, PLURAL_CATEGORIES};
use hyprnux_i18n::resolve::{self, LanguageInputs};
use hyprnux_i18n::{Args, Catalog, I18n, Locale, Num};
use serde_json::Value;

fn vectors() -> Value {
    let text = include_str!("vectors/resolution.json");
    serde_json::from_str(text).expect("resolution.json is valid JSON")
}

fn cases<'a>(vectors: &'a Value, group: &str) -> &'a [Value] {
    let cases = vectors[group].as_array().expect("a group is an array");
    assert!(!cases.is_empty(), "{group} has cases");
    cases
}

fn text<'a>(case: &'a Value, field: &str) -> &'a str {
    case[field]
        .as_str()
        .unwrap_or_else(|| panic!("{field} is text in {case}"))
}

fn tags(chain: &[Locale]) -> Vec<String> {
    chain.iter().map(ToString::to_string).collect()
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("a list")
        .iter()
        .map(|v| v.as_str().expect("text").to_string())
        .collect()
}

fn tag(text: &str) -> Locale {
    parse_tag(text).unwrap_or_else(|| panic!("{text} is a tag"))
}

#[test]
fn language_vectors() {
    let vectors = vectors();
    for case in cases(&vectors, "language") {
        let name = text(case, "name");
        let baseline = Baseline::parse(text(case, "locale_conf"));
        let (locale, chain) = resolve::language(&LanguageInputs {
            language_override: case["override"].as_str(),
            language: text(case, "language"),
            account_language: text(case, "account_language"),
            baseline: &baseline,
        });
        assert_eq!(locale.to_string(), text(case, "locale"), "{name}");
        assert_eq!(tags(&chain), strings(&case["chain"]), "{name}");
    }
}

#[test]
fn region_vectors() {
    let vectors = vectors();
    for case in cases(&vectors, "region") {
        let name = text(case, "name");
        let baseline = Baseline::parse(text(case, "locale_conf"));
        let region = resolve::region(text(case, "setting"), &baseline, &tag(text(case, "ui")));
        assert_eq!(region.to_string(), text(case, "region"), "{name}");
    }
}

#[test]
fn chain_vectors() {
    let vectors = vectors();
    for case in cases(&vectors, "chains") {
        let from = text(case, "tag");
        assert_eq!(
            tags(&fallback_chain(&tag(from))),
            strings(&case["chain"]),
            "{from}"
        );
    }
}

#[test]
fn plural_category_vectors() {
    let vectors = vectors();
    for case in cases(&vectors, "plural_categories") {
        let language = text(case, "language");
        let ordinal = case["ordinal"].as_bool().expect("ordinal is a bool");
        assert_eq!(
            plural_categories(&tag(language), ordinal),
            strings(&case["categories"]),
            "{language} ordinal={ordinal}"
        );
    }
}

/// Through the whole resolver: a catalog whose `k_<form>` strings name
/// their form, looked up with the count (no `k_zero`, so an exact zero
/// still shows its CLDR form).
#[test]
fn plural_form_vectors() {
    let vectors = vectors();
    for case in cases(&vectors, "plural_forms") {
        let language = text(case, "language");
        let count = text(case, "count");
        let forms: serde_json::Map<String, Value> = PLURAL_CATEGORIES
            .iter()
            .filter(|form| **form != "zero")
            .map(|form| (format!("k_{form}"), Value::from(*form)))
            .collect();
        let mut catalog = Catalog::default();
        catalog.add_json(
            format!("vectors/{language}.json"),
            language,
            &Value::Object(forms).to_string(),
            false,
        );
        let i18n = I18n::new(Arc::new(catalog), &tag(language));
        let n = Num::parse(count).unwrap_or_else(|| panic!("{count} is a number"));
        assert_eq!(
            i18n.t("k", &Args::new().count(n)),
            text(case, "form"),
            "{language} {count}"
        );
    }
}
