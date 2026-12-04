//! Translation catalogs: i18next JSON v4 files (nested objects, string
//! leaves) merged into one flat table per locale.
//!
//! `{"shell": {"dock": {"title": "Dock"}}}` and `{"shell.dock.title":
//! "Dock"}` define the same key, `shell.dock.title`. Every file added
//! merges into one tree: the first definition of a key wins, later ones
//! are recorded as [`Duplicate`]s for the checker. Which files to add, and
//! in which order, is the app's own discovery: this module reads no file.

use std::collections::HashMap;

use serde_json::Value;

use crate::locale::{canonical, parse_tag};

/// Where a file stands in the app's loading order, for the checker: two
/// definitions of a key in files of one precedence are a bug
/// (`duplicate-key`), across precedences the file added first simply
/// shadows the other (`shadowed-key`). Only equality matters; the app
/// maps its own folder tiers to ranks (Settings: `From<Tier>`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Precedence(pub u8);

/// One loaded catalog file.
#[derive(Debug, Clone)]
pub struct CatalogFile {
    /// Where it came from (a path, or `<built-in>/<tag>.json`), for messages.
    pub source: String,
    /// The locale, from the file name, in the [`canonical`] form lookups
    /// use (`fr_ca.json` → `fr-CA`, `zh-Hans.json` → `zh`).
    pub locale: String,
    /// Whether the file belongs to the app itself, the only owner allowed
    /// to define the app's reserved namespace (see
    /// [`crate::check::Reserved`]). Decided by the app's discovery.
    pub app_owned: bool,
    /// The [`Precedence`] it was added under.
    pub precedence: Precedence,
    /// Keys the file defines, flattened.
    pub keys: Vec<String>,
}

/// A translated string and the file (index into [`Catalog::files`]) it came from.
#[derive(Debug, Clone)]
pub struct Entry {
    pub value: String,
    pub file: usize,
}

/// A key defined again, for the same locale, after its first definition.
#[derive(Debug, Clone)]
pub struct Duplicate {
    pub locale: String,
    pub key: String,
    /// The file whose definition is used (index into [`Catalog::files`]).
    pub kept: usize,
    /// The file whose definition is ignored.
    pub ignored: usize,
}

/// A catalog file that couldn't be (fully) loaded.
#[derive(Debug, Clone)]
pub struct CatalogProblem {
    pub source: String,
    pub message: String,
}

/// Every loaded catalog, merged: canonical locale tag → flattened key → string.
///
/// `Clone`: a checker may build one [`crate::I18n`] per locale (which
/// takes an `Arc<Catalog>`) from a `&Catalog` it doesn't own.
#[derive(Debug, Default, Clone)]
pub struct Catalog {
    tables: HashMap<String, HashMap<String, Entry>>,
    files: Vec<CatalogFile>,
    duplicates: Vec<Duplicate>,
    problems: Vec<CatalogProblem>,
    /// The precedence the files added next belong to.
    precedence: Precedence,
}

impl Catalog {
    /// The [`Precedence`] the files added from now on belong to.
    pub fn set_precedence(&mut self, precedence: Precedence) {
        self.precedence = precedence;
    }

    /// Records a file the app couldn't read (it reports as
    /// `invalid-catalog`, like a file that doesn't parse).
    pub fn push_problem(&mut self, problem: CatalogProblem) {
        self.problems.push(problem);
    }

    /// Merges one catalog file (`tag` is its file stem, e.g. `fr-CA`),
    /// under the [`canonical`] form of its locale, so it meets the
    /// fallback chains however the file is named (`zh-Hans.json` serves a
    /// `zh-CN` UI).
    pub fn add_json(&mut self, source: String, tag: &str, content: &str, app_owned: bool) {
        let Some(locale) = parse_tag(tag) else {
            self.problems.push(CatalogProblem {
                source,
                message: format!(
                    "\"{tag}\" is not a BCP-47 language tag (expected e.g. fr.json, fr-CA.json)"
                ),
            });
            return;
        };
        let root: Value = match serde_json::from_str(content) {
            Ok(value) => value,
            Err(e) => {
                self.problems.push(CatalogProblem {
                    source,
                    message: format!("parse error: {e}"),
                });
                return;
            }
        };
        if !root.is_object() {
            self.problems.push(CatalogProblem {
                source,
                message: "expected a JSON object at the top level".to_string(),
            });
            return;
        }

        let mut leaves = Vec::new();
        let mut bad_leaves = Vec::new();
        flatten("", &root, &mut leaves, &mut bad_leaves);
        for key in bad_leaves {
            self.problems.push(CatalogProblem {
                source: source.clone(),
                message: format!("\"{key}\": expected a string or an object"),
            });
        }

        let locale = canonical(&locale).to_string();
        let file = self.files.len();
        let table = self.tables.entry(locale.clone()).or_default();
        let mut keys = Vec::with_capacity(leaves.len());
        for (key, value) in leaves {
            keys.push(key.clone());
            if let Some(existing) = table.get(&key) {
                self.duplicates.push(Duplicate {
                    locale: locale.clone(),
                    key,
                    kept: existing.file,
                    ignored: file,
                });
            } else {
                table.insert(key, Entry { value, file });
            }
        }
        self.files.push(CatalogFile {
            source,
            locale,
            app_owned,
            precedence: self.precedence,
            keys,
        });
    }

    /// The string `locale` (a canonical tag) defines for `key`, if any.
    pub fn get(&self, locale: &str, key: &str) -> Option<&str> {
        self.entry(locale, key).map(|e| e.value.as_str())
    }

    pub fn entry(&self, locale: &str, key: &str) -> Option<&Entry> {
        self.tables.get(locale)?.get(key)
    }

    pub fn contains(&self, locale: &str, key: &str) -> bool {
        self.entry(locale, key).is_some()
    }

    /// Every key `locale` defines, with its entry.
    pub fn table(&self, locale: &str) -> Option<&HashMap<String, Entry>> {
        self.tables.get(locale)
    }

    /// Every locale with at least one catalog file (canonical tags), sorted.
    pub fn locales(&self) -> Vec<&str> {
        let mut locales: Vec<&str> = self.tables.keys().map(String::as_str).collect();
        locales.sort_unstable();
        locales
    }

    pub fn files(&self) -> &[CatalogFile] {
        &self.files
    }

    pub fn duplicates(&self) -> &[Duplicate] {
        &self.duplicates
    }

    pub fn problems(&self) -> &[CatalogProblem] {
        &self.problems
    }
}

/// Collects the string leaves of `value` as `(dotted key, string)`, and the
/// keys of leaves that aren't strings (numbers, arrays…) into `bad`.
fn flatten(prefix: &str, value: &Value, out: &mut Vec<(String, String)>, bad: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (name, child) in map {
                let key = if prefix.is_empty() {
                    name.clone()
                } else {
                    format!("{prefix}.{name}")
                };
                flatten(&key, child, out, bad);
            }
        }
        Value::String(text) => out.push((prefix.to_string(), text.clone())),
        _ => bad.push(prefix.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_and_dotted_keys_flatten_to_the_same_key() {
        let mut catalog = Catalog::default();
        catalog.add_json(
            "a/en.json".into(),
            "en",
            r#"{"shell": {"dock": {"title": "Dock"}}, "shell.bar.title": "Bar"}"#,
            false,
        );
        assert_eq!(catalog.get("en", "shell.dock.title"), Some("Dock"));
        assert_eq!(catalog.get("en", "shell.bar.title"), Some("Bar"));
    }

    #[test]
    fn file_names_are_normalized_locale_tags() {
        let mut catalog = Catalog::default();
        catalog.add_json("a/fr_ca.json".into(), "fr_ca", r#"{"k": "v"}"#, false);
        assert_eq!(catalog.locales(), ["fr-CA"]);
        catalog.add_json("a/klingon!.json".into(), "klingon!", r#"{"k": "v"}"#, false);
        assert_eq!(catalog.problems().len(), 1);
    }

    #[test]
    fn catalogs_are_stored_under_the_canonical_locale() {
        let mut catalog = Catalog::default();
        catalog.add_json(
            "a/zh-Hans.json".into(),
            "zh-Hans",
            r#"{"k": "你好"}"#,
            false,
        );
        catalog.add_json(
            "a/sr-Cyrl.json".into(),
            "sr-Cyrl",
            r#"{"k": "Здраво"}"#,
            false,
        );
        catalog.add_json(
            "a/zh-Hant.json".into(),
            "zh-Hant",
            r#"{"k": "妳好"}"#,
            false,
        );
        assert_eq!(catalog.locales(), ["sr", "zh", "zh-Hant"]);
        assert_eq!(catalog.get("zh", "k"), Some("你好"));
        assert_eq!(catalog.files()[0].locale, "zh");
    }

    #[test]
    fn the_first_definition_wins_and_later_ones_are_duplicates() {
        let mut catalog = Catalog::default();
        catalog.add_json("a/en.json".into(), "en", r#"{"k": "first"}"#, false);
        catalog.add_json("b/en.json".into(), "en", r#"{"k": "second"}"#, false);
        assert_eq!(catalog.get("en", "k"), Some("first"));
        assert_eq!(catalog.duplicates().len(), 1);
        assert_eq!(catalog.duplicates()[0].kept, 0);
        assert_eq!(catalog.duplicates()[0].ignored, 1);
    }

    #[test]
    fn non_string_leaves_are_reported_and_skipped() {
        let mut catalog = Catalog::default();
        catalog.add_json("a/en.json".into(), "en", r#"{"k": 3, "ok": "yes"}"#, false);
        assert_eq!(catalog.get("en", "k"), None);
        assert_eq!(catalog.get("en", "ok"), Some("yes"));
        assert_eq!(catalog.problems().len(), 1);
    }

    #[test]
    fn files_keep_the_precedence_and_owner_they_were_added_with() {
        let mut catalog = Catalog::default();
        catalog.add_json("a/en.json".into(), "en", r#"{"k": "v"}"#, true);
        catalog.set_precedence(Precedence(2));
        catalog.add_json("b/en.json".into(), "en", r#"{"j": "w"}"#, false);
        let files = catalog.files();
        assert_eq!(files[0].precedence, Precedence::default());
        assert!(files[0].app_owned);
        assert_eq!(files[1].precedence, Precedence(2));
        assert!(!files[1].app_owned);
        assert_eq!(files[1].keys, ["j"]);
    }

    #[test]
    fn a_problem_the_app_pushes_is_kept() {
        let mut catalog = Catalog::default();
        catalog.push_problem(CatalogProblem {
            source: "a/en.json".into(),
            message: "read error: denied".into(),
        });
        assert_eq!(catalog.problems().len(), 1);
        assert_eq!(catalog.problems()[0].message, "read error: denied");
    }

    #[test]
    fn a_file_that_is_not_a_json_object_is_a_problem() {
        let mut catalog = Catalog::default();
        catalog.add_json("a/en.json".into(), "en", "[]", false);
        catalog.add_json("b/en.json".into(), "en", "{", false);
        assert_eq!(catalog.problems().len(), 2);
        assert!(catalog.files().is_empty());
    }
}
