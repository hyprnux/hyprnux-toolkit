//! What a page says about the live providers of other apps: the `uses`
//! field, the `technical` field and the `provider:<app>/<id>` source that
//! binds an imported provider.
//!
//! A technical page declares live providers and exports them
//! (`"exports": {"provider:<id>": 1}`); a page of another app lists one in
//! `uses` (`<app>/<id>` to a major version, or to `{"major": 1, "with":
//! {…}}`) and binds it with `"source": "provider:<app>/<id>"`.
//!
//! The checks here are the loader's, pure and over JSON values;
//! [`crate::capabilities::extract`] stays total and never calls them for
//! refusal. It only asks [`imported_providers`] which sources are imports,
//! and an import counts for no class in the page that uses it: the class of
//! a provider's actions is the declaring page's, attested on its own.

use std::collections::BTreeSet;
use std::ops::RangeInclusive;

use serde_json::{Map, Value};

use crate::ids::{is_provider_id, AppId};

/// The most entries a `with` has.
pub const WITH_MAX_KEYS: usize = 8;

/// The most characters a key of `with` has (a lowercase letter, then
/// lowercase letters, digits and `-`).
pub const WITH_KEY_MAX: usize = 32;

/// The characters a value of `with` has: 1 to 64.
pub const WITH_VALUE_CHARS: RangeInclusive<usize> = 1..=64;

/// The prefix of a live provider's source: `provider:<id>` for the page's
/// own, `provider:<app>/<id>` for another app's.
pub const PROVIDER_SOURCE_PREFIX: &str = "provider:";

/// The prefix of an `x-…` vendor field, which any page may hold.
pub const VENDOR_PREFIX: &str = "x-";

/// The fields a technical page (`"technical": true`) may hold, besides the
/// `x-…` ones: no name, no icon and no sections, only the providers it
/// declares and the ones it exports.
pub const TECHNICAL_FIELDS: &[&str] = &[
    "$schema",
    "schemaVersion",
    "requires",
    "app",
    "id",
    "technical",
    "providers",
    "exports",
];

/// Why a `uses` field is refused (the loader's check).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UsesError {
    /// `uses` is not an object.
    #[error("\"uses\" is not an object of \"<app>/<provider id>\" to major version")]
    NotAnObject,
    /// A key is not `<app id>/<provider id>`.
    #[error("{0:?} is not \"<app>/<provider id>\"")]
    Key(String),
    /// A key names a provider of the page's own app.
    #[error("{0:?} is a provider of the page's own app")]
    OwnApp(String),
    /// An entry is neither a major version nor an object.
    #[error(
        "uses.{0} is not a major version such as 1, nor an object with \"major\" and \"with\""
    )]
    Entry(String),
    /// An entry's object has a field other than `major` and `with`.
    #[error("uses.{key} has the field {field:?}, an entry has only \"major\" and \"with\"")]
    Field {
        /// The `uses` key.
        key: String,
        /// The field refused.
        field: String,
    },
    /// An entry's object has no `major` of 1 or more.
    #[error("uses.{0} needs a \"major\" version such as 1")]
    Major(String),
    /// `with` is not an object.
    #[error("uses.{0}.with is not an object of string values")]
    WithNotAnObject(String),
    /// `with` has more than [`WITH_MAX_KEYS`] entries.
    #[error("uses.{0}.with has more than 8 entries")]
    WithTooMany(String),
    /// A key of `with` is not of the grammar of [`is_with_key`].
    #[error("uses.{key}.with key {name:?} is not a key")]
    WithKey {
        /// The `uses` key.
        key: String,
        /// The `with` key refused.
        name: String,
    },
    /// A value of `with` is not a string of 1 to 64 characters.
    #[error("uses.{key}.with.{name} is not a string of 1 to 64 characters")]
    WithValue {
        /// The `uses` key.
        key: String,
        /// The `with` key whose value is refused.
        name: String,
    },
}

/// Why a technical page is refused (the loader's check).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TechnicalError {
    /// `technical` is there and is not `true`.
    #[error("\"technical\" is true, or the field is left out")]
    NotTrue,
    /// The page holds a field a technical page does not.
    #[error("a technical page can't set {0:?}")]
    Field(String),
    /// The page has no `id` string.
    #[error("a technical page needs an \"id\"")]
    NoId,
    /// The page declares no provider with a `live` object.
    #[error("a technical page declares at least one provider with a \"live\" object")]
    NoLiveProvider,
}

/// Whether `key` is a key of `with`: `^[a-z][a-z0-9-]{0,31}$`.
pub fn is_with_key(key: &str) -> bool {
    let mut chars = key.chars();
    chars.next().is_some_and(|first| first.is_ascii_lowercase())
        && key.len() <= WITH_KEY_MAX
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Whether `key` is `<app id>/<provider id>`, the key of a `uses` entry.
pub fn is_use_key(key: &str) -> bool {
    key.split_once('/')
        .is_some_and(|(app, id)| AppId::parse(app).is_ok() && is_provider_id(id))
}

/// The app of a `uses` key `<app>/<provider id>`.
fn app_of(key: &str) -> &str {
    key.split_once('/').map_or(key, |(app, _)| app)
}

/// Checks a page's `uses` (the value of the field): an object of
/// `<app>/<provider id>` of another app than `own_app` to a major version of
/// 1 or more, or to an object `{"major": <version>, "with": {…}}` whose
/// `with` is optional, at most [`WITH_MAX_KEYS`] entries, each key by
/// [`is_with_key`], each value a string of [`WITH_VALUE_CHARS`] characters.
/// Nothing else is accepted.
pub fn check_uses(uses: &Value, own_app: &str) -> Result<(), UsesError> {
    let Value::Object(uses) = uses else {
        return Err(UsesError::NotAnObject);
    };
    for (key, entry) in uses {
        if !is_use_key(key) {
            return Err(UsesError::Key(key.clone()));
        }
        if app_of(key) == own_app {
            return Err(UsesError::OwnApp(key.clone()));
        }
        check_use_entry(key, entry)?;
    }
    Ok(())
}

/// One `uses` entry: a major version, or `{"major", "with"}`.
fn check_use_entry(key: &str, entry: &Value) -> Result<(), UsesError> {
    let is_major = |value: &Value| value.as_u64().is_some_and(|major| major >= 1);
    let Value::Object(object) = entry else {
        return if is_major(entry) {
            Ok(())
        } else {
            Err(UsesError::Entry(key.to_owned()))
        };
    };
    if let Some(field) = object
        .keys()
        .find(|field| !matches!(field.as_str(), "major" | "with"))
    {
        return Err(UsesError::Field {
            key: key.to_owned(),
            field: field.clone(),
        });
    }
    if !object.get("major").is_some_and(is_major) {
        return Err(UsesError::Major(key.to_owned()));
    }
    match object.get("with") {
        None => Ok(()),
        Some(Value::Object(with)) => check_with(key, with),
        Some(_) => Err(UsesError::WithNotAnObject(key.to_owned())),
    }
}

/// The bounds of a `with` object.
fn check_with(key: &str, with: &Map<String, Value>) -> Result<(), UsesError> {
    if with.len() > WITH_MAX_KEYS {
        return Err(UsesError::WithTooMany(key.to_owned()));
    }
    for (name, value) in with {
        if !is_with_key(name) {
            return Err(UsesError::WithKey {
                key: key.to_owned(),
                name: name.clone(),
            });
        }
        let fits = value
            .as_str()
            .is_some_and(|text| WITH_VALUE_CHARS.contains(&text.chars().count()));
        if !fits {
            return Err(UsesError::WithValue {
                key: key.to_owned(),
                name: name.clone(),
            });
        }
    }
    Ok(())
}

/// The `<app>/<provider id>` keys of the valid `uses` entries of `manifest`,
/// when it is a version 1 page with an `app`: the providers whose source
/// `provider:<app>/<id>` is an import. A key whose entry the checks refuse
/// is not one (its source stays unknown, so it counts at the highest class);
/// neither is any key of a page without a version 1 `schemaVersion` or an
/// `app`.
pub fn imported_providers(manifest: &Value) -> BTreeSet<&str> {
    let v1 = manifest
        .get("schemaVersion")
        .and_then(Value::as_u64)
        .is_some_and(|version| version >= 1);
    let (true, Some(app), Some(Value::Object(uses))) = (
        v1,
        manifest.get("app").and_then(Value::as_str),
        manifest.get("uses"),
    ) else {
        return BTreeSet::new();
    };
    uses.iter()
        .filter(|(key, entry)| {
            is_use_key(key) && app_of(key) != app && check_use_entry(key, entry).is_ok()
        })
        .map(|(key, _)| key.as_str())
        .collect()
}

/// The `<app>/<provider id>` an import source names: `Some` for
/// `provider:<app>/<id>` (a `/` after the prefix), `None` for the page's own
/// `provider:<id>` and for any other source.
pub fn import_of(source: &str) -> Option<&str> {
    source
        .strip_prefix(PROVIDER_SOURCE_PREFIX)
        .filter(|rest| rest.contains('/'))
}

/// Whether `manifest` is a technical page: `"technical": true`.
pub fn is_technical(manifest: &Value) -> bool {
    manifest.get("technical") == Some(&Value::Bool(true))
}

/// Checks a page that has the field `technical`: it is `true`, the page
/// holds only [`TECHNICAL_FIELDS`] and `x-…` fields, it has an `id` string
/// and it declares at least one provider with a `live` object.
pub fn check_technical(manifest: &Map<String, Value>) -> Result<(), TechnicalError> {
    if manifest.get("technical") != Some(&Value::Bool(true)) {
        return Err(TechnicalError::NotTrue);
    }
    if let Some(field) = manifest.keys().find(|field| {
        !field.starts_with(VENDOR_PREFIX) && !TECHNICAL_FIELDS.contains(&field.as_str())
    }) {
        return Err(TechnicalError::Field(field.clone()));
    }
    if !manifest.get("id").is_some_and(Value::is_string) {
        return Err(TechnicalError::NoId);
    }
    let live = manifest
        .get("providers")
        .and_then(Value::as_object)
        .is_some_and(|providers| providers.values().any(|decl| decl.get("live").is_some()));
    if live {
        Ok(())
    } else {
        Err(TechnicalError::NoLiveProvider)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const OWN: &str = "com.example.shop";

    #[test]
    fn a_use_is_a_major_or_a_major_with_a_bounded_with() {
        for uses in [
            json!({}),
            json!({"com.example.store/activation": 1}),
            json!({"com.example.store/activation": {"major": 2}}),
            json!({"com.example.store/activation": {"major": 1, "with": {}}}),
            json!({"com.example.store/activation": {"major": 1, "with": {"entry": "demo"}}}),
            json!({
                "com.example.store/activation": {"major": 1, "with": {"entry": "demo", "a1-b": "x"}},
                "org.example.other/scan": 1
            }),
        ] {
            assert_eq!(check_uses(&uses, OWN), Ok(()), "{uses}");
        }
        let eight: Map<String, Value> = (0..WITH_MAX_KEYS)
            .map(|n| (format!("k{n}"), json!("v")))
            .collect();
        let uses = json!({"com.example.store/activation": {"major": 1, "with": eight}});
        assert_eq!(check_uses(&uses, OWN), Ok(()));
        let longest = json!({"com.example.store/activation": {"major": 1, "with": {
            "a23456789012345678901234567890ab": "x".repeat(64)
        }}});
        assert_eq!(check_uses(&longest, OWN), Ok(()));
    }

    #[test]
    fn a_use_outside_the_form_is_refused() {
        let store = "com.example.store/activation";
        let entry = |value: Value| json!({ store: value });
        let nine: Map<String, Value> = (0..=WITH_MAX_KEYS)
            .map(|n| (format!("k{n}"), json!("v")))
            .collect();
        let refused = [
            (json!([1]), UsesError::NotAnObject),
            (json!(null), UsesError::NotAnObject),
            (
                json!({"activation": 1}),
                UsesError::Key("activation".into()),
            ),
            (
                json!({"com.example.store/": 1}),
                UsesError::Key("com.example.store/".into()),
            ),
            (
                json!({"com.example.store/Act": 1}),
                UsesError::Key("com.example.store/Act".into()),
            ),
            (
                json!({"com.example.store/a/b": 1}),
                UsesError::Key("com.example.store/a/b".into()),
            ),
            (
                json!({"com.example.shop/activation": 1}),
                UsesError::OwnApp("com.example.shop/activation".into()),
            ),
            (entry(json!(0)), UsesError::Entry(store.into())),
            (entry(json!("1")), UsesError::Entry(store.into())),
            (entry(json!(null)), UsesError::Entry(store.into())),
            (entry(json!([1])), UsesError::Entry(store.into())),
            (entry(json!({})), UsesError::Major(store.into())),
            (entry(json!({"major": 0})), UsesError::Major(store.into())),
            (entry(json!({"major": "1"})), UsesError::Major(store.into())),
            (
                entry(json!({"major": 1, "extra": true})),
                UsesError::Field {
                    key: store.into(),
                    field: "extra".into(),
                },
            ),
            (
                entry(json!({"major": 1, "with": ["demo"]})),
                UsesError::WithNotAnObject(store.into()),
            ),
            (
                entry(json!({"major": 1, "with": null})),
                UsesError::WithNotAnObject(store.into()),
            ),
            (
                entry(json!({"major": 1, "with": nine})),
                UsesError::WithTooMany(store.into()),
            ),
        ];
        for (uses, error) in refused {
            assert_eq!(check_uses(&uses, OWN), Err(error), "{uses}");
        }
        for name in [
            "Entry",
            "1a",
            "a_b",
            "",
            "a23456789012345678901234567890abc",
        ] {
            let uses = entry(json!({"major": 1, "with": {name: "demo"}}));
            assert_eq!(
                check_uses(&uses, OWN),
                Err(UsesError::WithKey {
                    key: store.into(),
                    name: name.into()
                }),
                "{name:?}"
            );
        }
        for value in [
            json!(""),
            json!("x".repeat(65)),
            json!(1),
            json!(null),
            json!({}),
            json!([]),
            json!(true),
        ] {
            let uses = entry(json!({"major": 1, "with": {"entry": value}}));
            assert_eq!(
                check_uses(&uses, OWN),
                Err(UsesError::WithValue {
                    key: store.into(),
                    name: "entry".into()
                }),
                "{value}"
            );
        }
    }

    #[test]
    fn the_value_length_counts_characters() {
        let uses = |value: String| json!({"com.example.store/activation": {"major": 1, "with": {"entry": value}}});
        assert_eq!(check_uses(&uses("é".repeat(64)), OWN), Ok(()));
        assert!(check_uses(&uses("é".repeat(65)), OWN).is_err());
    }

    #[test]
    fn only_a_valid_use_of_a_version_1_page_is_an_import() {
        let page = json!({
            "schemaVersion": 1, "app": OWN, "id": "p",
            "uses": {
                "com.example.store/activation": {"major": 1, "with": {"entry": "demo"}},
                "org.example.other/scan": 1,
                "org.example.bad/scan": 0,
                "com.example.shop/own": 1,
                "nonsense": 1
            }
        });
        let imports: Vec<&str> = imported_providers(&page).into_iter().collect();
        assert_eq!(
            imports,
            ["com.example.store/activation", "org.example.other/scan"]
        );
        let mut old = page.clone();
        old["schemaVersion"] = json!(0);
        assert!(imported_providers(&old).is_empty());
        let mut no_app = page.clone();
        no_app.as_object_mut().unwrap().remove("app");
        assert!(imported_providers(&no_app).is_empty());
        assert!(imported_providers(&json!({"schemaVersion": 1, "app": OWN})).is_empty());
    }

    #[test]
    fn an_import_source_has_a_slash_after_the_prefix() {
        assert_eq!(
            import_of("provider:com.example.store/activation"),
            Some("com.example.store/activation")
        );
        assert_eq!(import_of("provider:activation"), None);
        assert_eq!(import_of("network"), None);
        assert_eq!(import_of("com.example.store/activation"), None);
    }

    #[test]
    fn a_technical_page_declares_and_exports_live_providers_only() {
        let page = json!({
            "$schema": "https://example.com/manifest-v1.schema.json",
            "schemaVersion": 1, "requires": ["exports@1", "live-source@1", "providers@1"],
            "app": "com.example.store", "id": "activation", "technical": true,
            "providers": {"activation": {"exec": "p", "sha256": "ab", "protocol": 1,
                                         "live": {"actions": {"apply": "user"}}}},
            "exports": {"provider:activation": 1},
            "x-note": "kept"
        });
        assert!(is_technical(&page));
        assert_eq!(check_technical(page.as_object().unwrap()), Ok(()));

        let with = |field: &str, value: Value| {
            let mut page = page.clone();
            page[field] = value;
            page
        };
        assert_eq!(
            check_technical(with("technical", json!(false)).as_object().unwrap()),
            Err(TechnicalError::NotTrue)
        );
        assert!(!is_technical(&with("technical", json!("true"))));
        assert_eq!(
            check_technical(with("name", json!("Store")).as_object().unwrap()),
            Err(TechnicalError::Field("name".into()))
        );
        assert_eq!(
            check_technical(with("sections", json!([])).as_object().unwrap()),
            Err(TechnicalError::Field("sections".into()))
        );
        assert_eq!(
            check_technical(with("id", json!(1)).as_object().unwrap()),
            Err(TechnicalError::NoId)
        );
        let format_only = with(
            "providers",
            json!({"fmt": {"exec": "p", "sha256": "ab", "protocol": 1}}),
        );
        assert_eq!(
            check_technical(format_only.as_object().unwrap()),
            Err(TechnicalError::NoLiveProvider)
        );
    }
}
