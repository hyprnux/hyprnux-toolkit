//! The catalog rules of a `--check-locales`: what every app's catalogs
//! must pass, whatever reads them. [`check_catalog`] returns typed issues;
//! the report format, the walk over the app's own key uses (Settings'
//! manifests, the store's typed keys) and any app-only rule stay in the
//! app.
//!
//! Errors:
//! - `invalid-catalog`: a file that can't be loaded (a problem the
//!   [`Catalog`] recorded);
//! - `missing-key`: an English key a locale lacks (through its own
//!   fallback chain, so `fr-CA` may rely on `fr`), checked in the
//!   namespaces (`shell`, `settings`…) the locale translates at all, or
//!   no `en` catalog at all;
//! - `missing-plural`: a plural key without every CLDR category of the
//!   locale (`fr` needs one/many/other, `pl` one/few/many/other), English
//!   included; a key the app looks up with a count
//!   ([`CatalogRules::counted_keys`]) counts as plural as soon as it has
//!   one form;
//! - `placeholder`: `{{placeholders}}` differing from English (a plural
//!   form may leave out `{{count}}`);
//! - `nesting`: a `$t(key)` that resolves nowhere, or loops, or a key
//!   that expands past [`crate::resolver::MAX_EXPANSION`] bytes (it then
//!   shows its path);
//! - `duplicate-key`: a key defined twice for the same locale by files
//!   of one [`crate::catalog::Precedence`];
//! - `reserved-namespace`: a file the app doesn't own defining keys of
//!   its reserved namespace ([`CatalogRules::reserved`]).
//!
//! Warnings: `extra-key`, a key English doesn't have (likely stale),
//! `shadowed-key`, keys a file defines that a file of another precedence,
//! added first, also defines (one warning per pair of files), and
//! `legacy-plural`, an i18next v3 `K_plural` key (v4 uses `K_one`,
//! `K_other`…).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::catalog::Catalog;
use crate::locale::{fallback_chain, parse_tag};
use crate::plural::{plural_categories, PLURAL_CATEGORIES};
use crate::resolver::{tokens, I18n, Token, MAX_EXPANSION, MAX_NESTING};

const EN: &str = "en";

/// What an issue is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CatalogIssueKind {
    InvalidCatalog,
    MissingKey,
    MissingPlural,
    Placeholder,
    Nesting,
    DuplicateKey,
    ReservedNamespace,
    ExtraKey,
    /// Keys one file defines that a file of another precedence, added
    /// first, also defines: expected shadowing, not a bug (unlike
    /// [`Self::DuplicateKey`]).
    ShadowedKey,
    LegacyPlural,
}

impl CatalogIssueKind {
    /// The code a report prints (`missing-key`).
    pub fn slug(self) -> &'static str {
        match self {
            Self::InvalidCatalog => "invalid-catalog",
            Self::MissingKey => "missing-key",
            Self::MissingPlural => "missing-plural",
            Self::Placeholder => "placeholder",
            Self::Nesting => "nesting",
            Self::DuplicateKey => "duplicate-key",
            Self::ReservedNamespace => "reserved-namespace",
            Self::ExtraKey => "extra-key",
            Self::ShadowedKey => "shadowed-key",
            Self::LegacyPlural => "legacy-plural",
        }
    }

    /// Whether it fails the check (else it is a warning).
    pub fn is_error(self) -> bool {
        !matches!(
            self,
            Self::ExtraKey | Self::ShadowedKey | Self::LegacyPlural
        )
    }
}

/// One finding of [`check_catalog`]. Ordered by its fields in
/// declaration order: kind, location, message, path.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct CatalogIssue {
    pub kind: CatalogIssueKind,
    /// Where it is, as a report shows it: the path through
    /// [`CatalogRules::show_path`], or a label (`catalogs`,
    /// `fr catalogs`) when there is no file.
    pub location: String,
    pub message: String,
    /// The catalog file concerned (its [`crate::catalog::CatalogFile`]
    /// `source`), or `None` for an issue no file owns (no `en` catalog, a
    /// key no file of the locale defines).
    pub path: Option<PathBuf>,
}

/// A namespace only the app itself may define: keys under it in a file
/// that isn't [`crate::catalog::CatalogFile::app_owned`] are an error.
#[derive(Debug, Clone, Copy)]
pub struct Reserved<'a> {
    /// The key's first segment (`settings`).
    pub namespace: &'a str,
    /// Who it belongs to, as the message says it (`the settings app`).
    pub owner: &'a str,
}

/// The app's side of the rules.
#[derive(Clone, Copy)]
pub struct CatalogRules<'a> {
    /// Keys the app looks up with a count (Settings: the keys its
    /// manifests use as a `suffix`), so plural in every language even
    /// with a single form defined.
    pub counted_keys: &'a BTreeSet<String>,
    /// The app's reserved namespace, if it has one.
    pub reserved: Option<Reserved<'a>>,
    /// How a file path reads in a location or a message (Settings: the
    /// path relative to its working directory). This crate reads no
    /// environment, so the app decides.
    pub show_path: &'a dyn Fn(&Path) -> String,
}

/// Every catalog rule over `catalog`, sorted by kind, then location, then
/// message, then path (the [`CatalogIssue`] order), duplicates dropped.
pub fn check_catalog(catalog: &Catalog, rules: &CatalogRules<'_>) -> Vec<CatalogIssue> {
    let mut report = Issues {
        issues: Vec::new(),
        show_path: rules.show_path,
    };
    for problem in catalog.problems() {
        report.push_at(
            CatalogIssueKind::InvalidCatalog,
            Path::new(&problem.source),
            &problem.message,
        );
    }
    let checker = Checker::new(catalog, rules.show_path);
    checker.check_catalog(rules, &mut report);
    checker.check_expansion(&mut report);
    let mut issues = report.issues;
    issues.sort();
    issues.dedup();
    issues
}

/// The issues found so far.
struct Issues<'a> {
    issues: Vec<CatalogIssue>,
    show_path: &'a dyn Fn(&Path) -> String,
}

impl Issues<'_> {
    /// An issue no file owns.
    fn push(
        &mut self,
        kind: CatalogIssueKind,
        location: impl Into<String>,
        message: impl Into<String>,
    ) {
        self.issues.push(CatalogIssue {
            kind,
            path: None,
            location: location.into(),
            message: message.into(),
        });
    }

    /// An issue about `path`.
    fn push_at(&mut self, kind: CatalogIssueKind, path: &Path, message: impl Into<String>) {
        self.issues.push(CatalogIssue {
            kind,
            path: Some(path.to_path_buf()),
            location: (self.show_path)(path),
            message: message.into(),
        });
    }
}

/// How a key relates to plural forms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Form {
    /// `K_one`, `K_other`…
    Cardinal,
    /// `K_ordinal_one`, `K_ordinal_other`…
    Ordinal,
}

/// `K_one` → `(K, Cardinal, "one")`, `K_ordinal_two` → `(K, Ordinal, "two")`.
pub fn split_plural(key: &str) -> Option<(&str, Form, &str)> {
    let (rest, category) = key.rsplit_once('_')?;
    if !PLURAL_CATEGORIES.contains(&category) || rest.is_empty() {
        return None;
    }
    Some(match rest.strip_suffix("_ordinal") {
        Some(base) if !base.is_empty() => (base, Form::Ordinal, category),
        _ => (rest, Form::Cardinal, category),
    })
}

/// The key of `base`'s `category` form: `K_one`, `K_ordinal_two`.
pub fn plural_key(base: &str, form: Form, category: &str) -> String {
    match form {
        Form::Cardinal => format!("{base}_{category}"),
        Form::Ordinal => format!("{base}_ordinal_{category}"),
    }
}

/// The `{{placeholder}}` names `value` uses.
pub fn placeholders(value: &str) -> BTreeSet<&str> {
    tokens(value)
        .into_iter()
        .filter_map(|token| match token {
            Token::Var { name, .. } => Some(name),
            _ => None,
        })
        .collect()
}

/// A key's first segment (`shell` of `shell.dock.title`).
pub fn namespace(key: &str) -> &str {
    key.split('.').next().unwrap_or(key)
}

struct Checker<'a> {
    catalog: &'a Catalog,
    /// How a path reads in a message (see [`CatalogRules::show_path`]).
    show_path: &'a dyn Fn(&Path) -> String,
    /// Each catalog locale's fallback chain, as tags.
    chains: HashMap<&'a str, Vec<String>>,
}

impl<'a> Checker<'a> {
    fn new(catalog: &'a Catalog, show_path: &'a dyn Fn(&Path) -> String) -> Self {
        let chains = catalog
            .locales()
            .into_iter()
            .map(|locale| {
                let chain = parse_tag(locale)
                    .map(|l| fallback_chain(&l).iter().map(ToString::to_string).collect())
                    .unwrap_or_else(|| vec![locale.to_string(), EN.to_string()]);
                (locale, chain)
            })
            .collect();
        Self {
            catalog,
            show_path,
            chains,
        }
    }

    /// Where catalog file `file` lives.
    fn file_path(&self, file: usize) -> &Path {
        Path::new(&self.catalog.files()[file].source)
    }

    /// Where catalog file `file` lives, as messages show it.
    fn file_source(&self, file: usize) -> String {
        (self.show_path)(self.file_path(file))
    }

    /// An issue about the catalog file defining `locale`'s `key`; with no
    /// such definition, a file-less one "at `locale` catalogs".
    fn push_for_key(
        &self,
        report: &mut Issues,
        kind: CatalogIssueKind,
        locale: &str,
        key: &str,
        message: String,
    ) {
        match self.catalog.entry(locale, key) {
            Some(entry) => report.push_at(kind, self.file_path(entry.file), message),
            None => report.push(kind, format!("{locale} catalogs"), message),
        }
    }

    /// Whether `locale` (a tag) has plural forms of `base`.
    fn plural_family(&self, locale: &str, base: &str, form: Form) -> bool {
        PLURAL_CATEGORIES.iter().any(|category| {
            self.catalog
                .contains(locale, &plural_key(base, form, category))
        })
    }

    /// Whether `key` resolves in `locale`'s chain: exactly, or, looked up
    /// with a count (`Some(form)`), through the one plural form any count
    /// falls back to (`K_other` or `K_ordinal_other`). A lone `K_one`
    /// (or an ordinal family used as a cardinal) leaves most counts
    /// showing the raw key.
    fn resolves(&self, locale: &str, key: &str, count: Option<Form>) -> bool {
        self.chain(locale).into_iter().any(|step| {
            self.catalog.contains(step, key)
                || count.is_some_and(|form| {
                    self.catalog.contains(step, &plural_key(key, form, "other"))
                })
        })
    }

    /// `locale`'s fallback chain (just `[locale, en]` for a locale without
    /// catalogs of its own).
    fn chain<'s>(&'s self, locale: &'s str) -> Vec<&'s str> {
        match self.chains.get(locale) {
            Some(chain) => chain.iter().map(String::as_str).collect(),
            None => vec![locale, EN],
        }
    }

    fn check_catalog(&self, rules: &CatalogRules<'_>, report: &mut Issues) {
        let suffixes = rules.counted_keys;
        let Some(en) = self.catalog.table(EN) else {
            if !self.catalog.locales().is_empty() {
                report.push(
                    CatalogIssueKind::MissingKey,
                    "catalogs",
                    "there is no en catalog: English is the source language",
                );
            }
            return;
        };

        // English plural families: bases with an `_other` (or `_ordinal_other`) form.
        let mut en_families: HashSet<(&str, Form)> = HashSet::new();
        for key in en.keys() {
            if let Some((base, form, "other")) = split_plural(key) {
                en_families.insert((base, form));
            }
        }
        let is_family_form = |key: &str| {
            split_plural(key).is_some_and(|(base, form, _)| en_families.contains(&(base, form)))
        };

        for locale in self.catalog.locales() {
            let Some(table) = self.catalog.table(locale) else {
                continue;
            };
            self.check_plural_forms(locale, table.keys(), suffixes, report);
            self.check_nesting(locale, report);
            if locale == EN {
                continue;
            }

            let namespaces: HashSet<&str> = table.keys().map(|k| namespace(k)).collect();
            let chain: Vec<&str> = self
                .chain(locale)
                .into_iter()
                .filter(|step| *step != EN)
                .collect();

            // Missing keys, through the locale's own chain.
            let mut missing: Vec<&str> = en
                .keys()
                .filter(|key| namespaces.contains(namespace(key)))
                .filter(|key| !is_family_form(key))
                .filter(|key| !chain.iter().any(|step| self.catalog.contains(step, key)))
                .map(String::as_str)
                .collect();
            for (base, form) in &en_families {
                if !namespaces.contains(namespace(base)) {
                    continue;
                }
                let provided = chain.iter().any(|step| {
                    self.catalog.contains(step, base) || self.plural_family(step, base, *form)
                });
                if !provided {
                    missing.push(base);
                }
            }
            missing.sort_unstable();
            missing.dedup();
            // Located at the English file defining the key (a family's
            // base: its `_other` form), so a folder scope judges it like
            // any other issue of that file.
            for key in missing {
                let defined = [
                    key.to_string(),
                    plural_key(key, Form::Cardinal, "other"),
                    plural_key(key, Form::Ordinal, "other"),
                ]
                .into_iter()
                .find(|candidate| self.catalog.contains(EN, candidate));
                self.push_for_key(
                    report,
                    CatalogIssueKind::MissingKey,
                    EN,
                    defined.as_deref().unwrap_or(key),
                    format!("{locale} has no translation for \"{key}\""),
                );
            }

            for (key, entry) in table {
                let source = self.file_path(entry.file);
                // A plural key English has as a family, but this locale as a plain string.
                if en_families.contains(&(key.as_str(), Form::Cardinal))
                    && !self.plural_family(locale, key, Form::Cardinal)
                {
                    report.push_at(
                        CatalogIssueKind::MissingPlural,
                        source,
                        format!(
                            "{locale} \"{key}\" is plural in en: define {}",
                            self.required_forms(locale, key, Form::Cardinal).join(", ")
                        ),
                    );
                }

                // The English string this one translates.
                let reference = match split_plural(key) {
                    Some((base, form, _)) if en_families.contains(&(base, form)) => en
                        .get(key)
                        .or_else(|| en.get(&plural_key(base, form, "other"))),
                    Some((base, _, _)) if en.contains_key(base) => {
                        en.get(key).or_else(|| en.get(base))
                    }
                    // A plain string for a key English only has plural forms of
                    // (reported as `missing-plural` above).
                    _ => en
                        .get(key)
                        .or_else(|| en.get(&plural_key(key, Form::Cardinal, "other"))),
                };
                let Some(reference) = reference else {
                    report.push_at(
                        CatalogIssueKind::ExtraKey,
                        source,
                        format!("{locale} \"{key}\" is not in en"),
                    );
                    continue;
                };

                let expected = placeholders(&reference.value);
                let found = placeholders(&entry.value);
                let plural_form = split_plural(key).is_some()
                    || en_families.contains(&(key.as_str(), Form::Cardinal));
                let lacking: Vec<&str> = expected
                    .difference(&found)
                    .copied()
                    .filter(|name| !(plural_form && *name == "count"))
                    .collect();
                let unexpected: Vec<&str> = found
                    .difference(&expected)
                    .copied()
                    .filter(|name| !(plural_form && *name == "count"))
                    .collect();
                if !lacking.is_empty() || !unexpected.is_empty() {
                    let mut parts = Vec::new();
                    if !lacking.is_empty() {
                        parts.push(format!("lacks {{{{{}}}}}", lacking.join("}}, {{")));
                    }
                    if !unexpected.is_empty() {
                        parts.push(format!("adds {{{{{}}}}}", unexpected.join("}}, {{")));
                    }
                    report.push_at(
                        CatalogIssueKind::Placeholder,
                        source,
                        format!("{locale} \"{key}\" {} compared to en", parts.join(" and ")),
                    );
                }
            }
        }

        // Same tier: a real bug. Another tier: the earlier one shadows the
        // later, counted per pair of files so a whole installed package
        // is one line, not one per key.
        let files = self.catalog.files();
        let mut shadowed: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        for duplicate in self.catalog.duplicates() {
            if files[duplicate.kept].precedence == files[duplicate.ignored].precedence {
                report.push_at(
                    CatalogIssueKind::DuplicateKey,
                    self.file_path(duplicate.ignored),
                    format!(
                        "{} \"{}\" is already defined in {} (this definition is ignored)",
                        duplicate.locale,
                        duplicate.key,
                        self.file_source(duplicate.kept)
                    ),
                );
            } else {
                *shadowed
                    .entry((duplicate.ignored, duplicate.kept))
                    .or_default() += 1;
            }
        }
        for ((ignored, kept), count) in shadowed {
            report.push_at(
                CatalogIssueKind::ShadowedKey,
                self.file_path(ignored),
                format!(
                    "{count} {} keys are overridden by {}, which loads first (these definitions are ignored)",
                    files[ignored].locale,
                    self.file_source(kept)
                ),
            );
        }

        for file in self.catalog.files() {
            for key in file.keys.iter().filter(|k| k.ends_with("_plural")) {
                report.push_at(
                    CatalogIssueKind::LegacyPlural,
                    Path::new(&file.source),
                    format!(
                        "{} \"{key}\" uses the i18next v3 _plural suffix: v4 names every CLDR form (_one, _other…)",
                        file.locale
                    ),
                );
            }
        }

        let Some(owned) = rules.reserved else {
            return;
        };
        for file in self.catalog.files().iter().filter(|f| !f.app_owned) {
            let reserved: Vec<&str> = file
                .keys
                .iter()
                .map(String::as_str)
                .filter(|k| namespace(k) == owned.namespace)
                .collect();
            if let Some(first) = reserved.first() {
                report.push_at(
                    CatalogIssueKind::ReservedNamespace,
                    Path::new(&file.source),
                    format!(
                        "defines {} {}.* key(s) (e.g. \"{first}\"): that namespace belongs to {}",
                        reserved.len(),
                        owned.namespace,
                        owned.owner
                    ),
                );
            }
        }
    }

    fn required_forms(&self, locale: &str, base: &str, form: Form) -> Vec<String> {
        let categories = parse_tag(locale)
            .map(|l| plural_categories(&l, form == Form::Ordinal))
            .unwrap_or_else(|| vec!["other"]);
        categories
            .into_iter()
            .map(|category| plural_key(base, form, category))
            .collect()
    }

    /// Every plural family a locale defines must have all its CLDR categories.
    fn check_plural_forms<'k>(
        &self,
        locale: &str,
        keys: impl Iterator<Item = &'k String>,
        suffixes: &BTreeSet<String>,
        report: &mut Issues,
    ) {
        let families: BTreeSet<(&str, Form)> = keys
            .filter_map(|key| split_plural(key))
            .map(|(base, form, _)| (base, form))
            .collect();
        for (base, form) in families {
            let lacking: Vec<String> = self
                .required_forms(locale, base, form)
                .into_iter()
                .filter(|key| !self.catalog.contains(locale, key))
                .collect();
            // A lone `K_one`-like key without `K_other` is only a family
            // when English (or this locale) treats it as one, or when a
            // manifest uses `K` as a suffix (looked up with a count).
            let is_family = self
                .catalog
                .contains(locale, &plural_key(base, form, "other"))
                || self.catalog.contains(EN, &plural_key(base, form, "other"))
                || (form == Form::Cardinal && suffixes.contains(base));
            if is_family && !lacking.is_empty() {
                let any = plural_key(base, form, "other");
                self.push_for_key(
                    report,
                    CatalogIssueKind::MissingPlural,
                    locale,
                    &any,
                    format!(
                        "{locale} \"{base}\" lacks plural form(s) {}",
                        lacking.join(", ")
                    ),
                );
            }
        }
    }

    /// Every `$t(key)` must resolve in the locale's chain, without cycles.
    fn check_nesting(&self, locale: &str, report: &mut Issues) {
        let Some(table) = self.catalog.table(locale) else {
            return;
        };
        for (key, entry) in table {
            for token in tokens(&entry.value) {
                let Token::Nest {
                    key: target,
                    options,
                } = token
                else {
                    continue;
                };
                let count = options
                    .as_ref()
                    .filter(|o| o.contains_key("count"))
                    .map(|o| match o.get("ordinal") {
                        Some(serde_json::Value::Bool(true)) => Form::Ordinal,
                        _ => Form::Cardinal,
                    });
                if !self.resolves(locale, target, count) {
                    report.push_at(
                        CatalogIssueKind::Nesting,
                        self.file_path(entry.file),
                        format!("{locale} \"{key}\": $t({target}) doesn't resolve"),
                    );
                }
            }
            if let Some(cycle) = self.cycle(locale, key, &mut vec![key.clone()]) {
                report.push_at(
                    CatalogIssueKind::Nesting,
                    self.file_path(entry.file),
                    format!("{locale} \"{key}\": $t() loop {}", cycle.join(" → ")),
                );
            }
        }
    }

    /// Every key a locale's UI resolves past [`MAX_EXPANSION`], with the
    /// resolver's own silent probe (nothing on stderr). A key is reported
    /// once, for the first locale whose strings make it go over: a locale
    /// that doesn't define the key, and whose nearest parent with
    /// catalogs (`fr` for `fr-CA`, then `en`) is over too, only falls back
    /// to that parent's report.
    fn check_expansion(&self, report: &mut Issues) {
        let shared = Arc::new(self.catalog.clone());
        let mut over: HashMap<&str, HashSet<&str>> = HashMap::new();
        for locale in self.catalog.locales() {
            let Some(tag) = parse_tag(locale) else {
                continue;
            };
            let i18n = I18n::probe(shared.clone(), &tag);
            let keys: HashSet<&str> = self
                .chain(locale)
                .into_iter()
                .filter_map(|step| self.catalog.table(step))
                .flat_map(|table| table.keys().map(String::as_str))
                .filter(|key| i18n.exceeds_budget(key))
                .collect();
            over.insert(locale, keys);
        }
        for (locale, keys) in &over {
            for key in keys {
                let parent = self
                    .chain(locale)
                    .into_iter()
                    .skip(1)
                    .find_map(|step| over.get(step));
                let inherited = !self.catalog.contains(locale, key)
                    && parent.is_some_and(|over| over.contains(key));
                if !inherited {
                    self.push_for_key(
                        report,
                        CatalogIssueKind::Nesting,
                        locale,
                        key,
                        format!("{locale} \"{key}\": expands past {MAX_EXPANSION} bytes"),
                    );
                }
            }
        }
    }

    /// A `$t()` path from `stack`'s last key back to a key already on it.
    fn cycle(&self, locale: &str, key: &str, stack: &mut Vec<String>) -> Option<Vec<String>> {
        let value = self
            .chain(locale)
            .into_iter()
            .find_map(|step| self.catalog.get(step, key))?;
        for token in tokens(value) {
            let Token::Nest { key: target, .. } = token else {
                continue;
            };
            if stack.iter().any(|k| k == target) {
                let mut cycle = stack.clone();
                cycle.push(target.to_string());
                return Some(cycle);
            }
            if stack.len() >= MAX_NESTING {
                return None;
            }
            stack.push(target.to_string());
            let found = self.cycle(locale, target, stack);
            stack.pop();
            if found.is_some() {
                return found;
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Precedence;

    fn catalog(files: &[(&str, &str, &str)]) -> Catalog {
        let mut catalog = Catalog::default();
        for (source, tag, json) in files {
            catalog.add_json(source.to_string(), tag, json, false);
        }
        catalog
    }

    fn shown(path: &Path) -> String {
        path.display().to_string()
    }

    const SETTINGS: Reserved<'static> = Reserved {
        namespace: "settings",
        owner: "the settings app",
    };

    fn check_with(catalog: &Catalog, counted: &[&str]) -> Vec<CatalogIssue> {
        let counted_keys: BTreeSet<String> = counted.iter().map(|k| k.to_string()).collect();
        check_catalog(
            catalog,
            &CatalogRules {
                counted_keys: &counted_keys,
                reserved: Some(SETTINGS),
                show_path: &shown,
            },
        )
    }

    fn check(catalog: &Catalog) -> Vec<CatalogIssue> {
        check_with(catalog, &[])
    }

    fn errors(issues: &[CatalogIssue]) -> Vec<&CatalogIssue> {
        issues.iter().filter(|i| i.kind.is_error()).collect()
    }

    fn of_kind(issues: &[CatalogIssue], kind: CatalogIssueKind) -> Vec<&CatalogIssue> {
        issues.iter().filter(|i| i.kind == kind).collect()
    }

    const EN_OK: &str = r#"{"acme": {"name": "Acme", "label": "Size",
        "unit_one": " minute", "unit_other": " minutes"}}"#;
    const FR_OK: &str = r#"{"acme": {"name": "Acmé", "label": "Taille",
        "unit_one": " minute", "unit_many": " de minutes", "unit_other": " minutes"}}"#;

    #[test]
    fn a_consistent_catalog_passes() {
        let catalog = catalog(&[("en.json", "en", EN_OK), ("fr.json", "fr", FR_OK)]);
        assert_eq!(check_with(&catalog, &["acme.unit"]), []);
    }

    #[test]
    fn i18next_v3_plural_keys_are_warnings() {
        let en = r#"{"acme": {"x": "X", "unit_plural": " minutes"}}"#;
        let issues = check(&catalog(&[("en.json", "en", en)]));
        assert!(errors(&issues).is_empty(), "{issues:?}");
        assert_eq!(
            issues.first().map(|i| i.kind),
            Some(CatalogIssueKind::LegacyPlural)
        );
    }

    #[test]
    fn catalogs_named_with_a_default_script_are_checked_as_their_language() {
        let zh = r#"{"acme": {"name": "极致", "label": "大小", "unit_other": "分钟"}}"#;
        let catalog = catalog(&[("en.json", "en", EN_OK), ("zh-Hans.json", "zh-Hans", zh)]);
        assert_eq!(check_with(&catalog, &["acme.unit"]), []);
    }

    #[test]
    fn missing_translations_and_plural_forms_are_errors() {
        let fr = r#"{"acme": {"name": "Acmé", "unit_one": " minute", "unit_other": " minutes"}}"#;
        let catalog = catalog(&[("en.json", "en", EN_OK), ("fr.json", "fr", fr)]);
        let issues = check(&catalog);
        assert!(issues.iter().any(|i| i.kind == CatalogIssueKind::MissingKey
            && i.message == "fr has no translation for \"acme.label\""
            && i.location == "en.json"));
        assert!(issues
            .iter()
            .any(|i| i.kind == CatalogIssueKind::MissingPlural && i.message.contains("unit_many")));
    }

    #[test]
    fn a_counted_key_needs_every_form_even_with_one_defined() {
        let en = r#"{"acme": {"unit_one": " minute"}}"#;
        let catalog = catalog(&[("en.json", "en", en)]);
        assert!(check(&catalog).is_empty());
        let counted = check_with(&catalog, &["acme.unit"]);
        assert_eq!(
            counted.iter().map(|i| i.kind).collect::<Vec<_>>(),
            [CatalogIssueKind::MissingPlural],
            "{counted:?}"
        );
        assert!(counted[0].message.contains("unit_other"), "{counted:?}");
    }

    #[test]
    fn regional_locales_may_rely_on_their_parent() {
        let catalog = catalog(&[
            ("en.json", "en", EN_OK),
            ("fr.json", "fr", FR_OK),
            (
                "fr-CA.json",
                "fr-CA",
                r#"{"acme": {"name": "Acmé (Canada)"}}"#,
            ),
        ]);
        assert_eq!(check(&catalog), []);
    }

    #[test]
    fn locales_are_only_checked_in_the_namespaces_they_translate() {
        let catalog = catalog(&[
            ("en.json", "en", EN_OK),
            ("other/de.json", "de", r#"{"other": {"x": "X"}}"#),
            ("other/en.json", "en", r#"{"other": {"x": "X"}}"#),
        ]);
        let issues = check(&catalog);
        assert!(errors(&issues).is_empty(), "{issues:?}");
    }

    #[test]
    fn extra_keys_are_warnings() {
        let fr = r#"{"acme": {"name": "Acmé", "label": "Taille", "unit_one": " minute",
            "unit_many": " de minutes", "unit_other": " minutes", "stale": "Vieux"}}"#;
        let catalog = catalog(&[("en.json", "en", EN_OK), ("fr.json", "fr", fr)]);
        let issues = check(&catalog);
        assert!(errors(&issues).is_empty(), "{issues:?}");
        assert_eq!(issues[0].kind, CatalogIssueKind::ExtraKey);
    }

    #[test]
    fn placeholders_must_match_english() {
        let en = r#"{"a": {"hi": "Hello {{name}}", "n_one": "One", "n_other": "{{count}} items"}}"#;
        let fr = r#"{"a": {"hi": "Bonjour {{nom}}", "n_one": "Un", "n_many": "{{count}} d’éléments",
            "n_other": "{{count}} éléments"}}"#;
        let catalog = catalog(&[("en.json", "en", en), ("fr.json", "fr", fr)]);
        let issues = check(&catalog);
        let placeholder = of_kind(&issues, CatalogIssueKind::Placeholder);
        assert_eq!(placeholder.len(), 1, "{issues:?}");
        assert!(placeholder[0].message.contains("\"a.hi\""));
    }

    #[test]
    fn nesting_must_resolve_and_not_loop() {
        let en = r#"{"a": {"ok": "$t(a.target)", "target": "T", "broken": "$t(a.nowhere)",
            "loop1": "$t(a.loop2)", "loop2": "$t(a.loop1)"}}"#;
        let issues = check(&catalog(&[("en.json", "en", en)]));
        let nesting: Vec<&str> = of_kind(&issues, CatalogIssueKind::Nesting)
            .iter()
            .map(|i| i.message.as_str())
            .collect();
        assert!(
            nesting.iter().any(|m| m.contains("a.nowhere")),
            "{issues:?}"
        );
        assert!(nesting.iter().any(|m| m.contains("loop")), "{issues:?}");
        assert!(
            !nesting.iter().any(|m| m.contains("\"a.ok\"")),
            "{issues:?}"
        );
    }

    /// A key past the resolver's budget is a `nesting` error, once, for
    /// the locale whose strings make it go over: `fr` falling back to the
    /// English `a.wide` is not reported again, but `a.fr_wide` and `a.ok`,
    /// under the budget in English, are reported for `fr` (at `fr
    /// catalogs`: no `fr` file defines them), whose `a.part` makes them go
    /// over. `fr-CA`, over budget through `fr` for all four, adds
    /// nothing, `a.fr_wide` (an English key) included.
    #[test]
    fn a_key_past_the_expansion_budget_is_a_nesting_error() {
        let wide = "$t(a.leaf)".repeat(40);
        let leaf = "x".repeat(MAX_EXPANSION / 40);
        let en = serde_json::json!({"a": {"leaf": leaf, "wide": wide,
            "fr_wide": "$t(a.part)", "part": "p", "ok": "$t(a.part)"}});
        let fr = serde_json::json!({"a": {"part": wide}});
        let fr_ca = serde_json::json!({"a": {"ca": "Canada"}});
        let issues = check(&catalog(&[
            ("en.json", "en", &en.to_string()),
            ("fr.json", "fr", &fr.to_string()),
            ("fr-CA.json", "fr-CA", &fr_ca.to_string()),
        ]));
        let over: Vec<(&str, Option<&Path>)> = of_kind(&issues, CatalogIssueKind::Nesting)
            .iter()
            .filter(|i| i.message.contains("expands past"))
            .map(|i| (i.message.as_str(), i.path.as_deref()))
            .collect();
        let message = |locale: &str, key: &str| {
            format!("{locale} \"{key}\": expands past {MAX_EXPANSION} bytes")
        };
        assert_eq!(
            over,
            [
                (message("en", "a.wide").as_str(), Some(Path::new("en.json"))),
                (message("fr", "a.fr_wide").as_str(), None),
                (message("fr", "a.ok").as_str(), None),
                (message("fr", "a.part").as_str(), Some(Path::new("fr.json"))),
            ],
            "{issues:?}"
        );
    }

    /// The checker writes nothing on stderr: its budget probe stays
    /// silent on a `$t()` that resolves nowhere or loops, which it reports
    /// as issues instead.
    #[test]
    fn the_checker_logs_nothing() {
        use crate::resolver::{logged, missing_key, too_deep};
        let en = r#"{"chk": {"broken": "$t(chk.nowhere)", "l1": "$t(chk.l2)",
            "l2": "$t(chk.l1)"}}"#;
        let issues = check(&catalog(&[("en.json", "en", en)]));
        assert_eq!(
            of_kind(&issues, CatalogIssueKind::Nesting).len(),
            3,
            "{issues:?}"
        );
        let looped = |path: [&str; 2]| too_deep(&path.map(String::from), path[0]);
        assert!(!logged(&missing_key("chk.nowhere")));
        assert!(!logged(&looped(["chk.l1", "chk.l2"])));
        assert!(!logged(&looped(["chk.l2", "chk.l1"])));
    }

    #[test]
    fn duplicates_and_reserved_keys_are_errors() {
        let catalog = catalog(&[
            ("a/en.json", "en", r#"{"acme": {"x": "X"}}"#),
            (
                "b/en.json",
                "en",
                r#"{"acme": {"x": "Y"}, "settings": {"y": "Z"}}"#,
            ),
        ]);
        let issues = check(&catalog);
        let kinds: Vec<CatalogIssueKind> = errors(&issues).iter().map(|i| i.kind).collect();
        assert!(
            kinds.contains(&CatalogIssueKind::DuplicateKey),
            "{issues:?}"
        );
        let reserved = of_kind(&issues, CatalogIssueKind::ReservedNamespace);
        assert_eq!(reserved.len(), 1, "{issues:?}");
        assert_eq!(
            reserved[0].message,
            "defines 1 settings.* key(s) (e.g. \"settings.y\"): that namespace belongs to the settings app"
        );
        assert_eq!(reserved[0].path.as_deref(), Some(Path::new("b/en.json")));
    }

    #[test]
    fn the_reserved_namespace_is_the_apps_own_and_optional() {
        let mut catalog = Catalog::default();
        catalog.add_json(
            "own/en.json".into(),
            "en",
            r#"{"settings": {"y": "Z"}}"#,
            true,
        );
        let counted = BTreeSet::new();
        let rules = |reserved| CatalogRules {
            counted_keys: &counted,
            reserved,
            show_path: &shown,
        };
        assert_eq!(check_catalog(&catalog, &rules(Some(SETTINGS))), []);
        catalog.add_json(
            "pkg/en.json".into(),
            "en",
            r#"{"store": {"y": "Z"}}"#,
            false,
        );
        let store = Reserved {
            namespace: "store",
            owner: "the store",
        };
        let issues = check_catalog(&catalog, &rules(Some(store)));
        assert_eq!(
            issues[0].message,
            "defines 1 store.* key(s) (e.g. \"store.y\"): that namespace belongs to the store"
        );
        assert_eq!(check_catalog(&catalog, &rules(None)), []);
    }

    #[test]
    fn a_key_shadowed_by_an_earlier_precedence_is_one_warning_per_file() {
        let json = r#"{"acme": {"a": "A", "b": "B", "c": "C"}}"#;
        let mut catalog = Catalog::default();
        catalog.set_precedence(Precedence(1));
        catalog.add_json("dev/en.json".into(), "en", json, false);
        catalog.set_precedence(Precedence(2));
        catalog.add_json("system/en.json".into(), "en", json, false);
        let issues = check(&catalog);
        assert!(errors(&issues).is_empty(), "{issues:?}");
        let shadowed = of_kind(&issues, CatalogIssueKind::ShadowedKey);
        assert_eq!(shadowed.len(), 1, "{issues:?}");
        assert_eq!(
            shadowed[0].message,
            "3 en keys are overridden by dev/en.json, which loads first (these definitions are ignored)"
        );
        assert_eq!(shadowed[0].location, "system/en.json");
    }

    #[test]
    fn a_key_defined_twice_in_one_precedence_is_still_an_error() {
        let issues = check(&catalog(&[
            ("one/en.json", "en", r#"{"acme": {"a": "A"}}"#),
            ("two/en.json", "en", r#"{"acme": {"a": "B"}}"#),
        ]));
        let duplicate = of_kind(&issues, CatalogIssueKind::DuplicateKey);
        assert_eq!(duplicate.len(), 1, "{issues:?}");
        assert_eq!(
            duplicate[0].message,
            "en \"acme.a\" is already defined in one/en.json (this definition is ignored)"
        );
        assert!(of_kind(&issues, CatalogIssueKind::ShadowedKey).is_empty());
    }

    #[test]
    fn without_an_english_catalog_one_file_less_error_is_reported() {
        let issues = check(&catalog(&[("fr.json", "fr", r#"{"a": "A"}"#)]));
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(issues[0].kind, CatalogIssueKind::MissingKey);
        assert_eq!(issues[0].path, None);
        assert_eq!(issues[0].location, "catalogs");
        assert!(check(&Catalog::default()).is_empty());
    }

    #[test]
    fn unloadable_files_are_invalid_catalogs_and_paths_show_the_apps_way() {
        let mut catalog = catalog(&[("/abs/en.json", "en", "[]")]);
        catalog.push_problem(crate::catalog::CatalogProblem {
            source: "/abs/fr.json".into(),
            message: "read error: denied".into(),
        });
        let relative = |path: &Path| {
            path.strip_prefix("/abs")
                .unwrap_or(path)
                .display()
                .to_string()
        };
        let counted = BTreeSet::new();
        let issues = check_catalog(
            &catalog,
            &CatalogRules {
                counted_keys: &counted,
                reserved: None,
                show_path: &relative,
            },
        );
        let invalid = of_kind(&issues, CatalogIssueKind::InvalidCatalog);
        assert_eq!(invalid.len(), 2, "{issues:?}");
        assert_eq!(invalid[0].location, "en.json");
        assert_eq!(invalid[0].path.as_deref(), Some(Path::new("/abs/en.json")));
        assert_eq!(invalid[1].message, "read error: denied");
    }

    #[test]
    fn slugs_and_severities() {
        let all = [
            (CatalogIssueKind::InvalidCatalog, "invalid-catalog", true),
            (CatalogIssueKind::MissingKey, "missing-key", true),
            (CatalogIssueKind::MissingPlural, "missing-plural", true),
            (CatalogIssueKind::Placeholder, "placeholder", true),
            (CatalogIssueKind::Nesting, "nesting", true),
            (CatalogIssueKind::DuplicateKey, "duplicate-key", true),
            (
                CatalogIssueKind::ReservedNamespace,
                "reserved-namespace",
                true,
            ),
            (CatalogIssueKind::ExtraKey, "extra-key", false),
            (CatalogIssueKind::ShadowedKey, "shadowed-key", false),
            (CatalogIssueKind::LegacyPlural, "legacy-plural", false),
        ];
        for (kind, slug, error) in all {
            assert_eq!(kind.slug(), slug);
            assert_eq!(kind.is_error(), error, "{slug}");
        }
    }

    #[test]
    fn plural_helpers_split_and_join_keys() {
        assert_eq!(
            split_plural("a.b_one"),
            Some(("a.b", Form::Cardinal, "one"))
        );
        assert_eq!(
            split_plural("a.b_ordinal_two"),
            Some(("a.b", Form::Ordinal, "two"))
        );
        assert_eq!(split_plural("a.b_plural"), None);
        assert_eq!(split_plural("_one"), None);
        assert_eq!(plural_key("a", Form::Ordinal, "few"), "a_ordinal_few");
        assert_eq!(plural_key("a", Form::Cardinal, "few"), "a_few");
        assert_eq!(
            placeholders("{{a}} {{ b , number }} $t(c)"),
            BTreeSet::from(["a", "b"])
        );
        assert_eq!(namespace("shell.dock.title"), "shell");
    }

    /// Within one kind, the location decides before the file: a file's
    /// issue at `en.json` comes before a file-less one at `fr catalogs`,
    /// although `None` (no file) would sort first if the path came before
    /// the location.
    #[test]
    fn issues_sort_by_kind_then_location_then_message_then_path() {
        let en = r#"{"acme": {"unit_one": " minute", "unit_other": " minutes",
            "place_ordinal_other": "th"}}"#;
        let fr = r#"{"acme": {"unit_one": " minute"}}"#;
        let issues = check(&catalog(&[("en.json", "en", en), ("fr.json", "fr", fr)]));
        let plural: Vec<(&str, Option<&Path>)> = of_kind(&issues, CatalogIssueKind::MissingPlural)
            .iter()
            .map(|i| (i.location.as_str(), i.path.as_deref()))
            .collect();
        assert_eq!(
            plural,
            [
                ("en.json", Some(Path::new("en.json"))),
                ("fr catalogs", None)
            ],
            "{issues:?}"
        );

        // Same kind, location and message: the path breaks the tie.
        let issue = |path: &str| CatalogIssue {
            kind: CatalogIssueKind::MissingKey,
            location: "here".into(),
            message: "m".into(),
            path: Some(PathBuf::from(path)),
        };
        let mut sorted = vec![issue("b.json"), issue("a.json")];
        sorted.sort();
        assert_eq!(sorted, [issue("a.json"), issue("b.json")]);
    }
}
