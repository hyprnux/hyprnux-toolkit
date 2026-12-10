//! The capability extraction: `extract(M) → Capabilities`, every
//! thing a page can do, derived from the manifest's JSON value alone and the
//! tables of [`crate::tables`].
//!
//! Pure (no file, environment, installed state or clock), total (defined for
//! every JSON value, so a manifest the loader refuses still has one, for
//! `--check-manifests` reports) and conservative: what a table cannot tell
//! apart takes the higher class. It does not validate: the loader does.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::ids::{is_action_id, is_provider_id};
use crate::imports::{import_of, imported_providers};
use crate::tables;

/// What a capability changes, in order: `readOnly` < `user` <
/// `system` < `root`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Class {
    /// Reads only; changes nothing anywhere.
    ReadOnly,
    /// Changes things under the person's account only.
    User,
    /// Changes the computer through a system daemon that applies its own
    /// polkit.
    System,
    /// Runs as root through Settings' helper.
    Root,
}

impl Class {
    /// The name the standard writes (`readOnly`, `user`, `system`, `root`).
    pub fn name(self) -> &'static str {
        match self {
            Class::ReadOnly => "readOnly",
            Class::User => "user",
            Class::System => "system",
            Class::Root => "root",
        }
    }

    /// The class named `name`.
    pub fn from_name(name: &str) -> Option<Class> {
        [Class::ReadOnly, Class::User, Class::System, Class::Root]
            .into_iter()
            .find(|class| class.name() == name)
    }

    /// `system` or `root`: the classes behind an administrator.
    pub fn is_admin(self) -> bool {
        self >= Class::System
    }
}

/// One of the ten named rights: what must be granted for a
/// capability to work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Right {
    /// The page's own JSON file; binding live sources that write nothing.
    Own,
    /// Other files under the account, writing live sources, request files…
    Account,
    /// Writing a shared store.
    Shared,
    /// The closed elevated targets and root verbs (see [`tables`]).
    Elevated,
    /// Declared actions with `"as": "root"`.
    Root,
    /// Items of class `system`.
    System,
    /// Running code under the account.
    Exec,
    /// `policyFile` (administrator locks).
    Policy,
    /// A slider `preview`, a declared `shellIpc` action.
    ShellIpc,
    /// `extends` of a page of another app.
    Extend,
}

impl Right {
    /// How hard the right is to get, to pick one when two executors of one
    /// action have the same class (the action's item holds one right): in
    /// the rights matrix, `exec` is granted only where `account`
    /// and `shellIpc` are, `system` and `root` more rarely still.
    fn strictness(self) -> u8 {
        match self {
            Right::Own => 0,
            Right::Extend => 1,
            Right::Account => 2,
            Right::ShellIpc => 3,
            Right::Shared => 4,
            Right::Policy => 5,
            Right::Exec => 6,
            Right::System => 7,
            Right::Elevated => 8,
            Right::Root => 9,
        }
    }
}

/// A flag of an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Flag {
    /// Every place that runs it asks first.
    Confirm,
    /// A deep link may run it.
    DeepLink,
    /// A destructive action (red confirm button).
    Destructive,
    /// It runs when its list is shown.
    OnShow,
}

/// One capability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    /// Its class.
    pub class: Class,
    /// Its flags, sorted.
    pub flags: Vec<Flag>,
    /// What it is, as a `kind:value` reference such as `extends:<page>`
    /// or `source:<name>`.
    #[serde(rename = "ref")]
    pub reference: String,
    /// The right it needs.
    pub right: Right,
}

/// The output of [`extract`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capabilities {
    /// The highest class of `items`; `readOnly` when there is none.
    pub class: Class,
    /// Every capability, sorted by `ref`, one per `ref`.
    pub items: Vec<Item>,
    /// The derived capability names, sorted.
    pub requires: Vec<String>,
    /// Every path the page can cause to be written, sorted, no duplicates.
    pub writes: Vec<String>,
}

/// Derives the capabilities of `manifest`.
pub fn extract(manifest: &Value) -> Capabilities {
    let mut extractor = Extractor {
        v1: manifest
            .get("schemaVersion")
            .and_then(Value::as_u64)
            .is_some_and(|version| version >= 1),
        items: BTreeMap::new(),
        writes: BTreeSet::new(),
        references: Vec::new(),
        any_reference: false,
        any_video: false,
        any_provider_choices: false,
        live_providers: BTreeSet::new(),
        imported: imported_providers(manifest),
    };
    extractor.manifest(manifest);
    extractor.finish(manifest)
}

/// Which part of a page a control is in: inside forms and
/// records, keys are fields, never a store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Area {
    Page,
    Form,
    Record,
    Entry,
    Widget,
}

/// The store a control writes when it names none.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Store<'a> {
    /// The page's own `configFile` (counted by `fileItem`).
    File,
    Named(&'a str),
}

#[derive(Debug, Clone)]
struct Ctx<'a> {
    store: Store<'a>,
    elevated: bool,
}

/// Where an action reference was made, for its flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin {
    Plain,
    OnShow,
    DeepLink,
}

/// An item's flags while it is built: `confirm` stays only when every
/// occurrence has it, the others when any does.
#[derive(Debug, Clone, Copy)]
struct Entry {
    right: Right,
    class: Class,
    confirm: bool,
    deep_link: bool,
    destructive: bool,
    on_show: bool,
}

struct Extractor<'a> {
    v1: bool,
    items: BTreeMap<String, Entry>,
    writes: BTreeSet<String>,
    /// The `@` references (version 1), by declared action id.
    references: Vec<(&'a str, Origin)>,
    /// Whether any `@` reference exists, declared or not.
    any_reference: bool,
    /// Whether a `video` control exists (`video@1`).
    any_video: bool,
    /// Whether an `optionsFrom` names the `provider` source (see
    /// `provider-choices@1`).
    any_provider_choices: bool,
    /// The ids of the providers whose declaration has a `live` object
    /// (version 1): their capabilities come from the declaration, so a
    /// control bound to `provider:<id>` adds nothing of its own.
    live_providers: BTreeSet<&'a str>,
    /// The `<app>/<provider id>` of the valid `uses` entries of a version 1
    /// page: a control bound to `provider:<app>/<id>` of one counts for no
    /// capability and no class here. The provider runs with the rights of
    /// the page that declares it, which is attested on its own, so the page
    /// that uses it never gets a class from it, higher or lower.
    imported: BTreeSet<&'a str>,
}

fn text<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    value.get(field).and_then(Value::as_str)
}

fn is_true(value: &Value, field: &str) -> bool {
    value.get(field).and_then(Value::as_bool) == Some(true)
}

/// A field that is there and not `null` (`confirm`).
fn present(value: &Value, field: &str) -> bool {
    value.get(field).is_some_and(|it| !it.is_null())
}

fn array<'a>(value: &'a Value, field: &str) -> &'a [Value] {
    value
        .get(field)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn object<'a>(value: &'a Value, field: &str) -> Option<&'a Map<String, Value>> {
    value.get(field).and_then(Value::as_object)
}

fn strings<'a>(value: &'a Value, field: &str) -> impl Iterator<Item = &'a str> {
    array(value, field).iter().filter_map(Value::as_str)
}

impl<'a> Extractor<'a> {
    fn add(&mut self, reference: String, right: Right, class: Class, flags: &[Flag]) {
        let has = |flag| flags.contains(&flag);
        let new = Entry {
            right,
            class,
            confirm: has(Flag::Confirm),
            deep_link: has(Flag::DeepLink),
            destructive: has(Flag::Destructive),
            on_show: has(Flag::OnShow),
        };
        self.items
            .entry(reference)
            .and_modify(|old| {
                // Equal by construction (tables); were they not, the
                // stronger one would hold.
                if new.class > old.class {
                    old.class = new.class;
                }
                if new.right.strictness() > old.right.strictness() {
                    old.right = new.right;
                }
                old.confirm &= new.confirm;
                old.deep_link |= new.deep_link;
                old.destructive |= new.destructive;
                old.on_show |= new.on_show;
            })
            .or_insert(new);
    }

    fn write(&mut self, path: &str) {
        self.writes.insert(path.to_owned());
    }

    /// Records what the page's own declarations need: `extends`, its config
    /// file, its policy files, its sections and, for a version 1 page, its
    /// declared actions.
    fn manifest(&mut self, m: &'a Value) {
        if self.v1 {
            if let Some(providers) = object(m, "providers") {
                for (id, provider) in providers {
                    if object(provider, "live").is_some() {
                        self.live_providers.insert(id.as_str());
                    }
                }
            }
        }
        if let Some(extends) = text(m, "extends") {
            self.add(
                format!("extends:{extends}"),
                Right::Extend,
                Class::ReadOnly,
                &[],
            );
            let ctx = Ctx {
                store: Store::Named(text(m, "store").unwrap_or("shell")),
                elevated: false,
            };
            for entry in array(m, "sections") {
                self.section(entry, &ctx);
            }
        } else {
            let file = text(m, "configFile");
            let store = match (text(m, "store"), file) {
                (Some(store), _) => Store::Named(store),
                (None, Some(_)) => Store::File,
                (None, None) => Store::Named("shell"),
            };
            let ctx = Ctx {
                store,
                elevated: is_true(m, "elevated"),
            };
            if let Some(path) = file {
                self.file_item(m, path);
            }
            for path in strings(m, "policyFile") {
                self.add(
                    format!("policy:{path}"),
                    Right::Policy,
                    Class::ReadOnly,
                    &[],
                );
            }
            for section in array(m, "sections") {
                self.section(section, &ctx);
            }
        }
        if self.v1 {
            self.declared(m);
        }
    }

    /// Records the page's own `configFile`: an elevated file, the page's own
    /// file under `~/.config/hyprnux`, or any other file under the account.
    fn file_item(&mut self, m: &Value, path: &str) {
        let format = m.get("configFormat").map_or(Some("json"), Value::as_str);
        if is_true(m, "elevated") && tables::ELEVATED_FILES.contains(&path) {
            self.add(
                format!("elevated:file:{path}"),
                Right::Elevated,
                Class::Root,
                &[],
            );
        } else if format == Some("json") && own_file_shape(path, text(m, "id").unwrap_or("")) {
            self.add(format!("file:{path}"), Right::Own, Class::User, &[]);
        } else {
            self.add(format!("file:{path}"), Right::Account, Class::User, &[]);
        }
        self.write(path);
    }

    /// Walks one section: its store and its `elevated` flag apply to its
    /// controls.
    fn section(&mut self, s: &'a Value, ctx: &Ctx<'a>) {
        let ctx = Ctx {
            store: text(s, "store").map_or_else(|| ctx.store.clone(), Store::Named),
            elevated: ctx.elevated || is_true(s, "elevated"),
        };
        for control in array(s, "controls") {
            self.control(control, &ctx, Area::Page);
        }
    }

    /// Records what one control needs: its store, its live source and its
    /// actions.
    fn control(&mut self, c: &'a Value, ctx: &Ctx<'a>, area: Area) {
        let kind = text(c, "type").unwrap_or("");
        let store = text(c, "store").map_or_else(|| ctx.store.clone(), Store::Named);
        let elevated =
            ctx.elevated || (is_true(c, "elevated") && !matches!(kind, "action" | "button"));
        let source = text(c, "source");
        if self.v1 {
            self.collect_references(c, kind);
        }
        if c.get("optionsFrom").and_then(|from| text(from, "source")) == Some("provider") {
            self.any_provider_choices = true;
        }
        if let Some(source) = source {
            self.bind(c, kind, source);
        }
        if kind == "info" {
            if let Some(action) = c.get("action").filter(|it| it.is_object()) {
                self.info_action(c, action);
            }
        }
        if kind == "slider" {
            if let Some(target) = text(c, "preview") {
                self.add(
                    format!("preview:{target}"),
                    Right::ShellIpc,
                    Class::User,
                    &[],
                );
            }
        }
        let writing = tables::WRITING_TYPES.contains(&kind)
            && (kind != "accel_curve" || is_true(c, "editor"));
        if writing && source.is_none() && matches!(area, Area::Page | Area::Entry | Area::Widget) {
            self.store_item(&store, elevated);
        }
        if kind == "image_import" {
            if let Some(into) = text(c, "into") {
                self.add(
                    format!("elevated:image:{into}"),
                    Right::Elevated,
                    Class::Root,
                    &[],
                );
                self.write(into);
            }
        }

        let inner = Ctx { store, elevated };
        for child in array(c, "controls") {
            self.control(child, &inner, area);
        }
        for section in array(c, "sections") {
            self.section(section, &inner);
        }
        for widget in array(c, "widgets") {
            for child in array(widget, "config") {
                self.control(child, &inner, Area::Widget);
            }
        }
        for child in array(c, "subControls") {
            self.control(child, &inner, Area::Entry);
        }
        if let Some(forms) = object(c, "forms") {
            for form in forms.values() {
                for child in array(form, "controls") {
                    self.control(child, &inner, Area::Form);
                }
            }
        }
        for section in array(c, "detailSections") {
            for child in array(section, "controls") {
                self.control(child, &inner, Area::Record);
            }
        }
    }

    /// Records the item that writing a named store adds.
    fn store_item(&mut self, store: &Store<'_>, elevated: bool) {
        let Store::Named(name) = *store else {
            return; // the page's own file: `file_item` counted it
        };
        // A store the table lacks is a load error; it adds nothing here.
        let Some(row) = tables::store(name) else {
            return;
        };
        let Some((item, right, class)) = row.item else {
            return; // read-only
        };
        let elevated_tier = match name {
            "shell" if elevated => Some(tables::SHELL_SYSTEM),
            "appearance" if elevated => Some(tables::APPEARANCE_SYSTEM),
            _ => None,
        };
        if let Some((item, path)) = elevated_tier {
            self.add(item.to_owned(), Right::Elevated, Class::Root, &[]);
            self.write(path);
        } else {
            self.add(item.to_owned(), right, class, &[]);
            if let Some(path) = row.writes {
                self.write(path);
            }
        }
    }

    /// Records the item that binding a control to a live source adds.
    fn bind(&mut self, c: &'a Value, kind: &str, source: &str) {
        if self.is_live_provider(source) || self.is_imported(source) {
            return; // the provider's declaration: `live_provider`, or an import
        }
        let row = tables::source(source);
        self.add(format!("source:{source}"), row.bind.0, row.bind.1, &[]);
        for (id, confirmed, origin) in source_actions(c, kind) {
            if self.v1 && id.starts_with('@') {
                continue; // a declared action: `collect_references`
            }
            self.action_item(row, source, id, confirmed, origin);
        }
    }

    /// Records the action of an `info` control.
    fn info_action(&mut self, c: &Value, action: &Value) {
        let Some(id) = text(action, "id").filter(|id| !id.is_empty()) else {
            return;
        };
        if self.v1 && id.starts_with('@') {
            return; // `collect_references`
        }
        let Some(source) = text(action, "source").or_else(|| text(c, "source")) else {
            return;
        };
        if self.is_live_provider(source) || self.is_imported(source) {
            return; // the provider's declaration: `live_provider`, or an import
        }
        let row = tables::source(source);
        self.add(format!("source:{source}"), row.bind.0, row.bind.1, &[]);
        self.action_item(row, source, id, false, Origin::Plain);
    }

    /// Whether `source` is `provider:<app>/<id>` of a provider the page
    /// lists in a valid `uses` entry. One that it does not list is an
    /// unknown source, at the highest class.
    fn is_imported(&self, source: &str) -> bool {
        import_of(source).is_some_and(|key| self.imported.contains(key))
    }

    /// Whether `source` is `provider:<id>` of a provider whose declaration
    /// has a `live` object.
    fn is_live_provider(&self, source: &str) -> bool {
        source
            .strip_prefix("provider:")
            .is_some_and(|id| self.live_providers.contains(id))
    }

    /// Records a live provider's declaration: `source:provider:<id>` (right
    /// `exec`, class `readOnly`) and `source:provider:<id>/<action id>` for
    /// each entry of `live.actions`, with the class it gives (`user` when
    /// `null`). `readOnly` and `user` need `exec`: the provider runs code
    /// under the account. A class the standard refuses
    /// ([`check_live_declaration`]) is
    /// kept as written, so the page's class shows it, and one that is no class
    /// at all is read as `root` (conservative). `live.access` derives
    /// nothing: the page's signature covers it.
    fn live_provider(&mut self, id: &str, live: &Map<String, Value>) {
        self.add(
            format!("source:provider:{id}"),
            Right::Exec,
            Class::ReadOnly,
            &[],
        );
        let Some(actions) = live.get("actions").and_then(Value::as_object) else {
            return;
        };
        for (action, class) in actions {
            let class = match class {
                Value::Null => Class::User,
                Value::String(name) => Class::from_name(name).unwrap_or(Class::Root),
                _ => Class::Root,
            };
            let right = match class {
                Class::ReadOnly | Class::User => Right::Exec,
                Class::System => Right::System,
                Class::Root => Right::Root,
            };
            self.add(format!("source:provider:{id}/{action}"), right, class, &[]);
        }
    }

    /// Records one action of a live source, with its class and its flags.
    fn action_item(
        &mut self,
        row: &tables::SourceRow,
        source: &str,
        id: &str,
        confirmed: bool,
        origin: Origin,
    ) {
        let class = row.action_class(id);
        let mut flags = Vec::new();
        if confirmed {
            flags.push(Flag::Confirm);
        }
        match origin {
            Origin::OnShow => flags.push(Flag::OnShow),
            Origin::DeepLink => flags.push(Flag::DeepLink),
            Origin::Plain => {}
        }
        self.add(
            format!("source:{source}/{id}"),
            row.action_right(class),
            class,
            &flags,
        );
    }

    /// Records every `@` reference of `c` (version 1), wherever it stands,
    /// with or without a `source`.
    fn collect_references(&mut self, c: &'a Value, kind: &str) {
        let mut found: Vec<(&'a str, Origin)> = source_actions(c, kind)
            .into_iter()
            .map(|(id, _, origin)| (id, origin))
            .collect();
        if kind == "info" {
            if let Some(id) = c.get("action").and_then(|action| text(action, "id")) {
                found.push((id, Origin::Plain));
            }
        }
        if kind == "video" {
            self.any_video = true;
            if let Some(id) = text(c, "run") {
                found.push((id, Origin::Plain));
            }
        }
        for (id, origin) in found {
            if let Some(id) = id.strip_prefix('@') {
                self.references.push((id, origin));
                self.any_reference = true;
            }
        }
    }

    /// Records the declared actions of a version 1 page.
    fn declared(&mut self, m: &'a Value) {
        let providers = object(m, "providers");
        if let Some(actions) = object(m, "actions") {
            for (id, action) in actions {
                let (class, right) = action_class(action, providers);
                let mut flags = Vec::new();
                if present(action, "confirm") {
                    flags.push(Flag::Confirm);
                }
                if is_true(action, "destructive") {
                    flags.push(Flag::Destructive);
                }
                self.add(format!("action:{id}"), right, class, &flags);
                for executor in executors(action) {
                    for path in strings(executor, "writes") {
                        self.write(path);
                    }
                    match text(executor, "kind") {
                        Some("requestFile") => {
                            if let Some(path) = text(executor, "path") {
                                self.write(path);
                            }
                        }
                        Some("provider") => {
                            if let Some(path) = text(executor, "target") {
                                self.write(path);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        for (id, origin) in std::mem::take(&mut self.references) {
            let Some(entry) = self.items.get_mut(&format!("action:{id}")) else {
                continue; // no such action: a load error, ignored here
            };
            match origin {
                Origin::OnShow => entry.on_show = true,
                Origin::DeepLink => entry.deep_link = true,
                Origin::Plain => {}
            }
        }
        if let Some(exports) = object(m, "exports") {
            for (id, major) in exports {
                let major = major
                    .as_u64()
                    .map_or_else(|| major.to_string(), |n| n.to_string());
                self.add(
                    format!("export:{id}@{major}"),
                    Right::Own,
                    Class::ReadOnly,
                    &[],
                );
            }
        }
        if let Some(providers) = providers {
            for (id, declaration) in providers {
                match object(declaration, "live") {
                    Some(live) => self.live_provider(id, live),
                    None => self.add(format!("provider:{id}"), Right::Exec, Class::User, &[]),
                }
            }
        }
        for path in strings(m, "shortcutCatalogs") {
            self.add(format!("shortcuts:{path}"), Right::Exec, Class::User, &[]);
        }
    }

    /// Sorts the items and derives the capability names and `requires`.
    fn finish(self, m: &Value) -> Capabilities {
        let requires = if self.v1 {
            derived_requires(
                m,
                self.any_reference,
                self.any_video,
                self.any_provider_choices,
            )
        } else {
            Vec::new()
        };
        let items: Vec<Item> = self
            .items
            .into_iter()
            .map(|(reference, entry)| {
                let mut flags = Vec::new();
                for (on, flag) in [
                    (entry.confirm, Flag::Confirm),
                    (entry.deep_link, Flag::DeepLink),
                    (entry.destructive, Flag::Destructive),
                    (entry.on_show, Flag::OnShow),
                ] {
                    if on {
                        flags.push(flag);
                    }
                }
                Item {
                    class: entry.class,
                    flags,
                    reference,
                    right: entry.right,
                }
            })
            .collect();
        Capabilities {
            class: items
                .iter()
                .map(|item| item.class)
                .max()
                .unwrap_or(Class::ReadOnly),
            items,
            requires,
            writes: self.writes.into_iter().collect(),
        }
    }
}

/// `Control::source_actions` of the engine, without the
/// `info` button: `(id, confirmed, origin)`.
fn source_actions<'a>(c: &'a Value, kind: &str) -> Vec<(&'a str, bool, Origin)> {
    let mut found = Vec::new();
    if kind == "action" && !present(c, "set") {
        if let Some(id) = text(c, "id") {
            found.push((id, present(c, "confirm"), Origin::Plain));
        }
    }
    for action in array(c, "itemActions")
        .iter()
        .chain(array(c, "detailActions"))
    {
        if let Some(id) = text(action, "id") {
            let origin = if is_true(action, "deepLink") {
                Origin::DeepLink
            } else {
                Origin::Plain
            };
            found.push((id, present(action, "confirm"), origin));
        }
    }
    for field in ["itemToggle", "itemShortcut", "itemSelect", "attention"] {
        if let Some(id) = c.get(field).and_then(|it| text(it, "action")) {
            found.push((id, false, Origin::Plain));
        }
    }
    if let Some(id) = text(c, "onSelect") {
        found.push((id, false, Origin::Plain));
    }
    if let Some(id) = text(c, "onShow") {
        found.push((id, false, Origin::OnShow));
    }
    for row in array(c, "footer") {
        if let Some(id) = text(row, "action") {
            found.push((id, false, Origin::Plain));
        }
    }
    if let Some(forms) = object(c, "forms") {
        found.extend(forms.keys().map(|id| (id.as_str(), false, Origin::Plain)));
    }
    found
}

/// Folders under `~/.config/hyprnux` Hyprnux reads that a page id could
/// otherwise name (the app's whole-language files); every other one has a
/// `.` in its name, which a page folder never has ([`is_page_folder`]).
pub const RESERVED_PAGE_FOLDERS: [&str; 1] = ["locales"];

/// Whether the page id `id` can name its own folder under
/// `~/.config/hyprnux`: letters, digits, `-` and `_`,
/// starting with a letter or a digit, and none of
/// [`RESERVED_PAGE_FOLDERS`]. Never `.`, `..`, a `/` or a dotted name such
/// as `settings.d`. The one grammar of the engine and of this verifier.
pub fn is_page_folder(id: &str) -> bool {
    let plain = id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    let starts = id.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric());
    plain && starts && !RESERVED_PAGE_FOLDERS.contains(&id)
}

/// The Settings engine's own-file rule, without its symbolic-link part
/// (checked when saving).
pub fn own_file_shape(path: &str, id: &str) -> bool {
    let Some(rest) = path.strip_prefix("~/") else {
        return false;
    };
    let parts: Vec<&str> = rest.split('/').collect();
    if !is_page_folder(id) || parts.iter().any(|part| matches!(*part, "" | "." | "..")) {
        return false;
    }
    let Some((name, folders)) = parts.split_last() else {
        return false;
    };
    folders.starts_with(&[".config", "hyprnux", id])
        && name.len() > ".json".len()
        && name.ends_with(".json")
}

/// Why the `live` object of a provider declaration is refused (the loader's
/// check; [`extract`] stays total and never refuses).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LiveDeclError {
    /// The provider id is not 1 to 32 characters, a lowercase letter, then
    /// lowercase letters, digits and hyphens.
    #[error("{0:?} is not a provider id")]
    ProviderId(String),
    /// `live` is not an object.
    #[error("provider {provider:?}: \"live\" is not an object")]
    NotAnObject {
        /// The provider's id.
        provider: String,
    },
    /// `live.actions` is not an object.
    #[error("provider {provider:?}: \"live.actions\" is not an object")]
    ActionsNotAnObject {
        /// The provider's id.
        provider: String,
    },
    /// An entry of `live.actions` is named with something that is no action
    /// id.
    #[error("provider {provider:?}: {action:?} is not an action id")]
    ActionId {
        /// The provider's id.
        provider: String,
        /// The entry's name.
        action: String,
    },
    /// An action's class is not `readOnly` or `user` (a provider action is
    /// never `system` or `root`), or is no class at all.
    #[error("provider {provider:?}: action {action:?} has class {class}, only readOnly or user")]
    ActionClass {
        /// The provider's id.
        provider: String,
        /// The action's id.
        action: String,
        /// The class as written (JSON text when it is not a string).
        class: String,
    },
}

/// Checks the `live` object of the declaration of provider `id`
/// (`providers.<id>`): the id's grammar, `live` and `live.actions` being
/// objects, action ids, and each class `readOnly` or `user` (`null` reads as
/// the default, `user`). A declaration without `live` is a format provider
/// and passes.
pub fn check_live_declaration(id: &str, declaration: &Value) -> Result<(), LiveDeclError> {
    let Some(live) = declaration.get("live") else {
        return Ok(());
    };
    let provider = || id.to_owned();
    if !is_provider_id(id) {
        return Err(LiveDeclError::ProviderId(provider()));
    }
    let Some(live) = live.as_object() else {
        return Err(LiveDeclError::NotAnObject {
            provider: provider(),
        });
    };
    let Some(actions) = live.get("actions") else {
        return Ok(());
    };
    let Some(actions) = actions.as_object() else {
        return Err(LiveDeclError::ActionsNotAnObject {
            provider: provider(),
        });
    };
    for (action, class) in actions {
        if !is_action_id(action) {
            return Err(LiveDeclError::ActionId {
                provider: provider(),
                action: action.clone(),
            });
        }
        let refused = match class {
            Value::Null => None,
            Value::String(name) => match Class::from_name(name) {
                Some(Class::ReadOnly | Class::User) => None,
                _ => Some(name.clone()),
            },
            other => Some(other.to_string()),
        };
        if let Some(class) = refused {
            return Err(LiveDeclError::ActionClass {
                provider: provider(),
                action: action.clone(),
                class,
            });
        }
    }
    Ok(())
}

/// An action's `run` and `after` executors.
fn executors(action: &Value) -> impl Iterator<Item = &Value> {
    action
        .get("run")
        .filter(|run| run.is_object())
        .into_iter()
        .chain(array(action, "after"))
}

/// The class and right of a declared action: for
/// `uses`, its stated `class`; else the highest of its executors, the
/// stricter right on a tie. `providers` is the page's `providers` object,
/// which tells a built-in provider id from a declared one.
pub fn action_class(action: &Value, providers: Option<&Map<String, Value>>) -> (Class, Right) {
    if action.get("uses").is_some() {
        let class = text(action, "class")
            .and_then(Class::from_name)
            .unwrap_or(Class::Root);
        let right = match class {
            Class::ReadOnly => Right::Account,
            Class::User => Right::Exec,
            Class::System => Right::System,
            Class::Root => Right::Root,
        };
        return (class, right);
    }
    if !action.get("run").is_some_and(Value::is_object) {
        return (Class::Root, Right::Root);
    }
    let as_root = text(action, "as") == Some("root");
    let run = action
        .get("run")
        .map(|run| executor_class(run, as_root, providers));
    let after = array(action, "after")
        .iter()
        .map(|executor| executor_class(executor, false, providers));
    run.into_iter()
        .chain(after)
        .max_by_key(|(class, right)| (*class, right.strictness()))
        .unwrap_or((Class::Root, Right::Root))
}

/// The class and right of one executor, run as root
/// when `as_root` (the action's `"as": "root"`, which only its `run`
/// executor takes).
pub fn executor_class(
    executor: &Value,
    as_root: bool,
    providers: Option<&Map<String, Value>>,
) -> (Class, Right) {
    let kind = text(executor, "kind").unwrap_or("");
    if as_root && !matches!(kind, "script" | "systemdUnit" | "provider") {
        return (Class::Root, Right::Root); // a load error; conservative
    }
    match kind {
        "script" if as_root => (Class::Root, Right::Root),
        "script" if is_true(executor, "system") => (Class::System, Right::System),
        "script" => (Class::User, Right::Exec),
        "program" if is_true(executor, "system") || is_system_program(executor) => {
            (Class::System, Right::System)
        }
        "program" if is_true(executor, "readOnly") => (Class::ReadOnly, Right::Exec),
        "program" => (Class::User, Right::Exec),
        "dbus" => match text(executor, "bus") {
            Some("session") => (Class::User, Right::Exec),
            Some("system") if is_read_only_dbus(executor) => (Class::ReadOnly, Right::Account),
            _ => (Class::System, Right::System),
        },
        "systemdUnit" if text(executor, "op") == Some("status") => {
            (Class::ReadOnly, Right::Account)
        }
        "systemdUnit" if text(executor, "scope") == Some("user") => (Class::User, Right::Exec),
        "systemdUnit" => (Class::Root, Right::Root),
        "requestFile" => (Class::User, Right::Account),
        "provider" => {
            let id = text(executor, "provider").unwrap_or("");
            let built_in = tables::BUILT_IN_PROVIDERS.contains(&id)
                && !providers.is_some_and(|declared| declared.contains_key(id));
            match (as_root, built_in) {
                (true, _) => (Class::Root, Right::Root),
                (false, true) => (Class::User, Right::Account),
                (false, false) => (Class::User, Right::Exec),
            }
        }
        "compositor" => (Class::User, Right::Exec),
        "shellIpc" => (Class::User, Right::ShellIpc),
        "stream" => (Class::User, Right::Exec),
        "component" => {
            let (class, right) = tables::component(text(executor, "component").unwrap_or(""));
            (class, right)
        }
        _ => (Class::Root, Right::Root),
    }
}

/// A whole `{input}` element of an `argv` (never a literal).
fn is_input_element(element: &str) -> bool {
    element
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
        .is_some_and(|name| {
            name.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
                && name.bytes().all(|b| b.is_ascii_alphanumeric())
        })
}

/// Whether a `program`'s `exec` or literal `argv`
/// reaches the system side. What an input could hold counts against it.
fn is_system_program(executor: &Value) -> bool {
    let argv: Vec<&str> = strings(executor, "argv").collect();
    let any_input = argv.iter().any(|element| is_input_element(element));
    let literals: Vec<&str> = text(executor, "exec")
        .into_iter()
        .chain(
            argv.iter()
                .copied()
                .filter(|element| !is_input_element(element)),
        )
        .collect();
    let base = |element: &str| element.rsplit('/').next().unwrap_or(element).to_owned();
    let has = |flag: &str| literals.contains(&flag);
    for (i, element) in literals.iter().enumerate() {
        let name = base(element);
        if tables::SYSTEM_TOKENS.contains(&name.as_str()) {
            return true;
        }
        match name.as_str() {
            "systemctl" if !has("--user") => return true,
            "busctl" if !has("--user") => {
                let verb = literals[i + 1..].iter().find(|arg| !arg.starts_with('-'));
                if !verb.is_some_and(|verb| tables::BUSCTL_READ_VERBS.contains(verb)) {
                    return true;
                }
            }
            "dbus-send" | "gdbus" if has("--system") || any_input => return true,
            _ => {}
        }
    }
    false
}

fn is_read_only_dbus(executor: &Value) -> bool {
    let (Some(interface), Some(member)) = (text(executor, "interface"), text(executor, "member"))
    else {
        return false;
    };
    !is_true(executor, "interactive") && tables::READ_ONLY_DBUS.contains(&(interface, member))
}

/// The capability names a version 1 manifest's declarations
/// use, sorted, without duplicates.
fn derived_requires(
    m: &Value,
    any_reference: bool,
    any_video: bool,
    any_provider_choices: bool,
) -> Vec<String> {
    let mut found = BTreeSet::new();
    if any_video {
        found.insert("video@1".to_owned());
    }
    if any_provider_choices {
        found.insert("provider-choices@1".to_owned());
    }
    let non_empty = |field| object(m, field).is_some_and(|map| !map.is_empty());
    if non_empty("actions") || any_reference {
        found.insert("actions@1".to_owned());
    }
    if non_empty("providers") {
        found.insert("providers@1".to_owned());
    }
    let any_live = object(m, "providers")
        .is_some_and(|map| map.values().any(|decl| object(decl, "live").is_some()));
    if any_live {
        found.insert("live-source@1".to_owned());
    }
    if non_empty("exports") || non_empty("uses") {
        found.insert("exports@1".to_owned());
    }
    for action in object(m, "actions").into_iter().flat_map(Map::values) {
        if text(action, "as") == Some("root") {
            found.insert("root@1".to_owned());
        }
        if action.get("uses").is_some() {
            found.insert("exports@1".to_owned());
        }
        for executor in executors(action) {
            match text(executor, "kind") {
                Some("script") => {
                    found.insert("scripts@1".to_owned());
                }
                Some("component") => {
                    if let Some(name) = text(executor, "component") {
                        found.insert(format!("component:{name}"));
                    }
                }
                Some("stream") => {
                    found.insert("video@1".to_owned());
                }
                _ => {}
            }
        }
    }
    found.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn refs(caps: &Capabilities) -> Vec<String> {
        caps.items
            .iter()
            .map(|item| {
                let flags: Vec<&str> = item
                    .flags
                    .iter()
                    .map(|flag| match flag {
                        Flag::Confirm => "confirm",
                        Flag::DeepLink => "deepLink",
                        Flag::Destructive => "destructive",
                        Flag::OnShow => "onShow",
                    })
                    .collect();
                format!(
                    "{} {:?}/{:?} [{}]",
                    item.reference,
                    item.right,
                    item.class,
                    flags.join(",")
                )
            })
            .collect()
    }

    #[test]
    fn the_minimal_page_is_its_own_file() {
        let caps = extract(&json!({
            "id": "hello", "name": "Hello", "icon": "x", "category": "Y", "order": 1,
            "configFile": "~/.config/hyprnux/hello/hello.json",
            "sections": [{"title": "S", "controls": [{"type": "toggle", "key": "on", "label": "On"}]}]
        }));
        assert_eq!(
            serde_json::to_value(&caps).unwrap(),
            json!({"class":"user","items":[{"class":"user","flags":[],"ref":"file:~/.config/hyprnux/hello/hello.json","right":"own"}],"requires":[],"writes":["~/.config/hyprnux/hello/hello.json"]})
        );
    }

    #[test]
    fn the_elevated_avahi_button_is_root() {
        let caps = extract(&json!({
            "id": "pets", "sections": [{"controls": [
                {"type": "action", "source": "avahi", "id": "turnOn", "elevated": true,
                 "confirm": {"title": "t", "body": "b", "confirmLabel": "c"}}
            ]}]
        }));
        assert_eq!(caps.class, Class::Root);
        assert_eq!(
            refs(&caps),
            [
                "source:avahi Account/Root []",
                "source:avahi/turnOn Elevated/Root [confirm]"
            ]
        );
        assert!(caps.writes.is_empty());
    }

    #[test]
    fn the_face_service_switch_and_its_actions_are_root() {
        let row = tables::source("face");
        for id in ["on", "turnOn", "turnOff"] {
            assert_eq!(row.action_class(id), Class::Root, "{id}");
            assert_eq!(row.action_right(row.action_class(id)), Right::Elevated);
        }
        assert_eq!(row.action_class("show"), Class::ReadOnly);
        assert_eq!(row.action_class("retry-service"), Class::ReadOnly);
        assert_eq!(row.action_class("delete"), Class::System);
        let caps = extract(&json!({
            "id": "face", "sections": [{"controls": [
                {"type": "action", "source": "face", "id": "turnOn", "elevated": true}
            ]}]
        }));
        assert_eq!(caps.class, Class::Root);
        assert_eq!(
            refs(&caps),
            [
                "source:face Account/User []",
                "source:face/turnOn Elevated/Root []"
            ]
        );
    }

    #[test]
    fn a_page_without_a_file_writes_the_shell_store() {
        let caps = extract(&json!({
            "id": "bar", "sections": [{"controls": [
                {"type": "toggle", "key": "a"},
                {"type": "info", "key": "b"},
                {"type": "slider", "key": "c", "preview": "bar"}
            ]}]
        }));
        assert_eq!(
            refs(&caps),
            ["preview:bar ShellIpc/User []", "store:shell Shared/User []"]
        );
        assert_eq!(caps.writes, ["~/.config/hyprnux-shell/config.json"]);
    }

    #[test]
    fn elevated_shell_and_appearance_reach_their_system_files() {
        let caps = extract(&json!({
            "id": "x", "elevated": true, "sections": [
                {"controls": [{"type": "toggle", "key": "a"}]},
                {"store": "appearance", "controls": [{"type": "toggle", "key": "b"}]},
                {"store": "time-servers", "controls": [{"type": "list", "key": "c"}]},
                {"store": "system", "controls": [{"type": "toggle", "key": "d"}]}
            ]
        }));
        assert_eq!(
            refs(&caps),
            [
                "elevated:appearance-system Elevated/Root []",
                "elevated:shell-system Elevated/Root []",
                "elevated:store:time-servers Elevated/Root []"
            ]
        );
        assert_eq!(
            caps.writes,
            [
                "/etc/hyprnux-shell/config.json",
                "/etc/hyprnux/appearance.json",
                "/etc/hyprnux/chrony.d/sources.conf"
            ]
        );
    }

    /// The two sleep stores, on elevated sections, each reach their
    /// own drop-in: a page naming both writes both files, nothing else.
    #[test]
    fn elevated_sleep_stores_reach_their_own_drop_ins() {
        let caps = extract(&json!({
            "id": "x", "sections": [
                {"store": "sleep-operation", "elevated": true,
                 "controls": [{"type": "segmented", "key": "operation"}]},
                {"store": "sleep-delay", "elevated": true,
                 "controls": [{"type": "number", "key": "hibernateDelayMinutes"}]}
            ]
        }));
        assert_eq!(
            refs(&caps),
            [
                "elevated:store:sleep-delay Elevated/Root []",
                "elevated:store:sleep-operation Elevated/Root []"
            ]
        );
        assert_eq!(
            caps.writes,
            [
                "/etc/systemd/logind.conf.d/80-hyprnux-settings.conf",
                "/etc/systemd/sleep.conf.d/80-hyprnux-settings.conf"
            ]
        );
    }

    /// The `login` store, on an elevated section, reaches the
    /// login screen's file alone.
    #[test]
    fn elevated_login_store_reaches_the_login_screen_s_file() {
        let caps = extract(&json!({
            "id": "x", "sections": [
                {"store": "login", "elevated": true,
                 "controls": [{"type": "toggle", "key": "auth.faceUsers", "member": "account"}]}
            ]
        }));
        assert_eq!(refs(&caps), ["elevated:store:login Elevated/Root []"]);
        assert_eq!(caps.writes, ["/etc/hyprnux-login/login.json"]);
    }

    #[test]
    fn form_and_record_fields_write_no_store() {
        let caps = extract(&json!({
            "id": "x", "sections": [{"controls": [{
                "type": "list", "source": "network", "key": "networks",
                "forms": {"join": {"controls": [{"type": "password", "key": "psk"}]}},
                "detailSections": [{"controls": [{"type": "toggle", "key": "auto"}]}],
                "itemActions": [{"id": "details", "label": "D"}, {"id": "forget", "label": "F",
                                 "confirm": {}, "deepLink": true}],
                "onShow": "scan"
            }]}]
        }));
        assert_eq!(
            refs(&caps),
            [
                "source:network Account/System []",
                "source:network/details Account/ReadOnly []",
                "source:network/forget System/System [confirm,deepLink]",
                "source:network/join System/System []",
                "source:network/scan Account/ReadOnly [onShow]",
            ]
        );
        assert!(caps.writes.is_empty());
    }

    #[test]
    fn confirm_stays_only_when_every_occurrence_has_it() {
        let caps = extract(&json!({
            "id": "x", "sections": [{"controls": [
                {"type": "action", "source": "users", "id": "lock", "confirm": {}},
                {"type": "action", "source": "users", "id": "lock"},
                {"type": "action", "source": "users", "id": "wipe", "confirm": {}},
                {"type": "action", "source": "users", "id": "wipe", "confirm": {}}
            ]}]
        }));
        assert_eq!(
            refs(&caps),
            [
                "source:users Account/System []",
                "source:users/lock Elevated/Root []",
                "source:users/wipe Elevated/Root [confirm]"
            ]
        );
    }

    #[test]
    fn a_v0_page_ignores_declarations() {
        let caps = extract(&json!({
            "id": "x", "configFile": "~/.config/hyprnux/x/x.json",
            "actions": {"a": {"label": "A", "run": {"kind": "script", "inline": "true"}}},
            "sections": [{"controls": [{"type": "action", "id": "@a"}]}]
        }));
        assert_eq!(refs(&caps), ["file:~/.config/hyprnux/x/x.json Own/User []"]);
        assert!(caps.requires.is_empty());
    }

    #[test]
    fn a_v1_page_lists_its_declarations() {
        let caps = extract(&json!({
            "schemaVersion": 1, "app": "com.example.a", "id": "a",
            "configFile": "~/.config/hyprnux/a/a.json",
            "actions": {
                "apply": {"as": "root", "confirm": {}, "destructive": true,
                          "run": {"kind": "script", "path": "x", "sha256": "0", "writes": ["/etc/a.conf"]}},
                "ask": {"run": {"kind": "requestFile", "path": "~/.local/state/com.example.a/r.json"}},
                "scan": {"run": {"kind": "dbus", "bus": "system", "interface": "org.freedesktop.DBus.Properties", "member": "Get"}},
                "join": {"run": {"kind": "component", "component": "network.join@1"}},
                "reload": {"run": {"kind": "requestFile", "path": "~/.local/state/com.example.a/q.json"},
                           "after": [{"kind": "compositor", "op": "reload"}]},
                "other": {"uses": "com.example.b:x@1", "class": "user"}
            },
            "exports": {"apply": 1},
            "providers": {"myfmt": {"exec": "p", "sha256": "0", "protocol": 1}},
            "shortcutCatalogs": ["/usr/share/hyprnux/shortcuts.d/a.json"],
            "sections": [{"controls": [
                {"type": "action", "id": "@apply"},
                {"type": "list", "source": "network", "key": "n", "onShow": "@scan",
                 "itemActions": [{"id": "@join", "label": "J", "deepLink": true}]}
            ]}]
        }));
        assert_eq!(
            refs(&caps),
            [
                "action:apply Root/Root [confirm,destructive]",
                "action:ask Account/User []",
                "action:join System/System [deepLink]",
                "action:other Exec/User []",
                "action:reload Exec/User []",
                "action:scan Account/ReadOnly [onShow]",
                "export:apply@1 Own/ReadOnly []",
                "file:~/.config/hyprnux/a/a.json Own/User []",
                "provider:myfmt Exec/User []",
                "shortcuts:/usr/share/hyprnux/shortcuts.d/a.json Exec/User []",
                "source:network Account/System []",
            ]
        );
        assert_eq!(
            caps.requires,
            [
                "actions@1",
                "component:network.join@1",
                "exports@1",
                "providers@1",
                "root@1",
                "scripts@1"
            ]
        );
        assert_eq!(
            caps.writes,
            [
                "/etc/a.conf",
                "~/.config/hyprnux/a/a.json",
                "~/.local/state/com.example.a/q.json",
                "~/.local/state/com.example.a/r.json"
            ]
        );
    }

    #[test]
    fn a_video_control_s_stream_is_a_user_exec_action_and_requires_video() {
        let caps = extract(&json!({
            "schemaVersion": 1, "id": "cam",
            "actions": {"preview": {"label": "P", "run": {"kind": "stream",
                "exec": "/usr/lib/cam/preview", "sha256": "ab",
                "argv": ["--protocol", "1"], "access": ["pipewire"]}}},
            "sections": [{"controls": [{"type": "video", "run": "@preview",
                "startLabel": "Show", "stopLabel": "Stop"}]}]
        }));
        assert_eq!(refs(&caps), ["action:preview Exec/User []"]);
        assert_eq!(caps.requires, ["actions@1", "video@1"]);
        assert!(caps.writes.is_empty(), "{:?}", caps.writes);
        let alone = extract(&json!({
            "schemaVersion": 1, "id": "cam",
            "sections": [{"controls": [{"type": "video", "run": "@preview"}]}]
        }));
        assert_eq!(alone.requires, ["actions@1", "video@1"]);
    }

    #[test]
    fn a_provider_options_from_requires_provider_choices() {
        let page = |options_from: Value| {
            json!({
                "schemaVersion": 1, "id": "cam",
                "configFile": "~/.config/cam/tuning.conf", "configFormat": "camfmt",
                "providers": {"camfmt": {"exec": "/usr/lib/cam/provider", "sha256": "ab",
                    "protocol": 1}},
                "sections": [{"controls": [{"type": "dropdown", "key": "preset",
                    "label": "Preset", "optionsFrom": options_from}]}]
            })
        };
        let caps = extract(&page(json!({"source": "provider", "key": "preset"})));
        assert_eq!(caps.requires, ["provider-choices@1", "providers@1"]);
        let fonts = extract(&page(json!({"source": "fonts", "key": "families"})));
        assert_eq!(fonts.requires, ["providers@1"]);
        let mut old = page(json!({"source": "provider", "key": "preset"}));
        old["schemaVersion"] = json!(0);
        assert!(extract(&old).requires.is_empty());
    }

    /// A version 1 page whose provider `droplets` has the `live` object
    /// `live` and whose one section holds `controls`.
    fn live_page(live: Value, controls: Value) -> Value {
        json!({
            "schemaVersion": 1, "app": "com.example.d", "id": "d",
            "providers": {"droplets": {"exec": "provider/p", "sha256": "ab", "protocol": 1,
                                       "live": live}},
            "sections": [{"controls": controls}]
        })
    }

    #[test]
    fn a_provider_without_live_keeps_the_format_provider_derivation() {
        let caps = extract(&json!({
            "schemaVersion": 1, "app": "com.example.d", "id": "d",
            "providers": {"myfmt": {"exec": "provider/p", "sha256": "ab", "protocol": 1}},
            "sections": [{"controls": [
                {"type": "info", "source": "provider:myfmt", "key": "k"}
            ]}]
        }));
        assert_eq!(
            refs(&caps),
            [
                "provider:myfmt Exec/User []",
                "source:provider:myfmt Account/Root []"
            ]
        );
        assert_eq!(caps.requires, ["providers@1"]);
        // `live` that is no object is no live declaration: the format provider.
        let odd = extract(&json!({
            "schemaVersion": 1, "id": "d",
            "providers": {"myfmt": {"exec": "p", "sha256": "ab", "protocol": 1, "live": 5}}
        }));
        assert_eq!(refs(&odd), ["provider:myfmt Exec/User []"]);
        assert_eq!(odd.requires, ["providers@1"]);
    }

    #[test]
    fn a_live_provider_without_action_is_read_only_exec() {
        let controls = json!([
            {"type": "info", "source": "provider:droplets", "key": "engine.state"},
            {"type": "list", "source": "provider:droplets", "key": "detected"}
        ]);
        let caps = extract(&live_page(
            json!({"access": {"read": ["/etc/hyprnux/droplets"], "write": []}}),
            controls.clone(),
        ));
        assert_eq!(refs(&caps), ["source:provider:droplets Exec/ReadOnly []"]);
        assert_eq!(caps.class, Class::ReadOnly);
        assert_eq!(caps.requires, ["live-source@1", "providers@1"]);
        assert!(caps.writes.is_empty());
        let empty = extract(&live_page(json!({"actions": {}}), controls.clone()));
        assert_eq!(refs(&empty), ["source:provider:droplets Exec/ReadOnly []"]);
        // A version 0 page ignores declarations: its controls keep the
        // conservative derivation of a source it does not declare
        // (account, root), never the live one (exec, readOnly).
        let mut old = live_page(json!({}), controls);
        old["schemaVersion"] = json!(0);
        let old = extract(&old);
        let old_refs = refs(&old);
        assert!(!old_refs.is_empty());
        assert!(old_refs
            .iter()
            .all(|item| item.starts_with("source:provider:droplets Account/Root")));
        assert!(!old
            .requires
            .iter()
            .any(|require| require == "live-source@1"));
    }

    #[test]
    fn live_actions_take_their_own_classes() {
        let caps = extract(&live_page(
            json!({
                "actions": {"copy-id": "readOnly", "set-source": "user", "reload": null},
                "access": {"read": ["/etc/hyprnux/droplets"], "write": ["~/.local/state/x"]}
            }),
            json!([
                {"type": "list", "source": "provider:droplets", "key": "detected",
                 "onShow": "copy-id",
                 "itemActions": [{"id": "copy-id", "label": "C"},
                                 {"id": "set-source", "label": "S", "confirm": {}},
                                 {"id": "unlisted", "label": "U"}]}
            ]),
        ));
        assert_eq!(
            refs(&caps),
            [
                "source:provider:droplets Exec/ReadOnly []",
                "source:provider:droplets/copy-id Exec/ReadOnly []",
                "source:provider:droplets/reload Exec/User []",
                "source:provider:droplets/set-source Exec/User []",
            ]
        );
        assert_eq!(caps.class, Class::User);
        assert_eq!(caps.requires, ["live-source@1", "providers@1"]);
        // `access` derives nothing, not even a write.
        assert!(caps.writes.is_empty());
        let only_read = extract(&live_page(
            json!({"actions": {"copy-id": "readOnly"}}),
            json!([]),
        ));
        assert_eq!(only_read.class, Class::ReadOnly);
    }

    #[test]
    fn a_root_or_system_live_action_shows_its_class_and_is_refused_by_the_check() {
        for (class, shown, page_class) in [
            ("root", "Root/Root", Class::Root),
            ("system", "System/System", Class::System),
            ("banana", "Root/Root", Class::Root),
        ] {
            let live = json!({"actions": {"danger": class}});
            let caps = extract(&live_page(live.clone(), json!([])));
            assert_eq!(
                refs(&caps),
                [
                    "source:provider:droplets Exec/ReadOnly []".to_owned(),
                    format!("source:provider:droplets/danger {shown} []"),
                ],
                "{class}"
            );
            assert_eq!(caps.class, page_class, "{class}");
            assert_eq!(
                check_live_declaration("droplets", &json!({"live": live})),
                Err(LiveDeclError::ActionClass {
                    provider: "droplets".to_owned(),
                    action: "danger".to_owned(),
                    class: class.to_owned(),
                }),
                "{class}"
            );
        }
        let number = check_live_declaration("p", &json!({"live": {"actions": {"x": 3}}}));
        assert_eq!(
            number,
            Err(LiveDeclError::ActionClass {
                provider: "p".to_owned(),
                action: "x".to_owned(),
                class: "3".to_owned(),
            })
        );
    }

    #[test]
    fn the_live_check_accepts_a_good_declaration() {
        let provider =
            |live: Value| json!({"exec": "p", "sha256": "ab", "protocol": 1, "live": live});
        for live in [
            json!({}),
            json!({"actions": {}}),
            json!({"actions": {"copy-id": "readOnly", "set.source": "user", "reload": null}}),
            json!({"actions": {"a": "user"}, "access": {"read": ["/etc/x"]}}),
        ] {
            assert_eq!(check_live_declaration("droplets", &provider(live)), Ok(()));
        }
        // No `live`: a format provider, whatever its id.
        assert_eq!(
            check_live_declaration("Any Id", &json!({"exec": "p"})),
            Ok(())
        );
    }

    #[test]
    fn the_live_check_refuses_an_invalid_id_or_shape() {
        let live = json!({"live": {"actions": {"go": "user"}}});
        let long = "a".repeat(33);
        for id in ["", "Droplets", "9a", "-a", "a_b", "a b", "é", long.as_str()] {
            assert!(!is_provider_id(id), "{id}");
            assert_eq!(
                check_live_declaration(id, &live),
                Err(LiveDeclError::ProviderId(id.to_owned())),
                "{id}"
            );
        }
        let longest = "a".repeat(32);
        for id in ["a", "droplets", "a-1", "a--b", longest.as_str()] {
            assert!(is_provider_id(id), "{id}");
            assert_eq!(check_live_declaration(id, &live), Ok(()), "{id}");
        }
        for action in ["", "Copy", "9x", "a b", "a.", "a/b", "@id"] {
            assert_eq!(
                check_live_declaration("p", &json!({"live": {"actions": {action: "user"}}})),
                Err(LiveDeclError::ActionId {
                    provider: "p".to_owned(),
                    action: action.to_owned(),
                }),
                "{action:?}"
            );
        }
        for not_object in [json!(5), json!(null), json!("x"), json!([])] {
            assert_eq!(
                check_live_declaration("p", &json!({"live": not_object})),
                Err(LiveDeclError::NotAnObject {
                    provider: "p".to_owned()
                })
            );
            assert_eq!(
                check_live_declaration("p", &json!({"live": {"actions": not_object}})),
                Err(LiveDeclError::ActionsNotAnObject {
                    provider: "p".to_owned()
                })
            );
        }
    }

    #[test]
    fn a_reference_alone_requires_actions() {
        let caps = extract(&json!({
            "schemaVersion": 1, "id": "a",
            "sections": [{"controls": [{"type": "action", "id": "@missing"}]}]
        }));
        assert_eq!(caps.requires, ["actions@1"]);
        assert!(caps.items.is_empty());
        assert_eq!(caps.class, Class::ReadOnly);
    }

    #[test]
    fn programs_reaching_the_system_are_system() {
        let class = |run: Value| action_class(&json!({ "run": run }), None);
        let program =
            |exec: &str, argv: Value| json!({"kind": "program", "exec": exec, "argv": argv});
        for (exec, argv) in [
            ("/usr/bin/pkexec", json!(["x"])),
            ("/usr/bin/env", json!(["sudo", "x"])),
            ("/usr/bin/systemctl", json!(["restart", "x"])),
            ("/usr/bin/busctl", json!(["call", "a"])),
            ("/usr/bin/busctl", json!(["{verb}"])),
            ("/usr/bin/dbus-send", json!(["--system", "x"])),
            ("/usr/bin/gdbus", json!(["{bus}"])),
            ("/opt/x", json!(["/usr/bin/doas"])),
        ] {
            assert_eq!(
                class(program(exec, argv.clone())),
                (Class::System, Right::System),
                "{exec} {argv}"
            );
        }
        for (exec, argv) in [
            ("/usr/bin/systemctl", json!(["--user", "restart", "x"])),
            ("/usr/bin/busctl", json!(["--system", "get-property", "a"])),
            ("/usr/bin/dbus-send", json!(["--session", "x"])),
            ("/usr/bin/echo", json!(["{text}"])),
        ] {
            assert_eq!(
                class(program(exec, argv.clone())),
                (Class::User, Right::Exec),
                "{exec} {argv}"
            );
        }
        assert_eq!(
            class(json!({"kind": "program", "exec": "/usr/bin/cat", "readOnly": true})),
            (Class::ReadOnly, Right::Exec)
        );
        assert_eq!(
            class(
                json!({"kind": "dbus", "bus": "system", "interface": "org.freedesktop.DBus.Properties", "member": "Get", "interactive": true})
            ),
            (Class::System, Right::System)
        );
        assert_eq!(
            class(json!({"kind": "systemdUnit", "scope": "system", "op": "status"})),
            (Class::ReadOnly, Right::Account)
        );
        assert_eq!(
            class(json!({"kind": "unknown"})),
            (Class::Root, Right::Root)
        );
        assert_eq!(
            class(json!({"kind": "component", "component": "made.up@1"})),
            (Class::Root, Right::Root)
        );
    }

    #[test]
    fn an_unknown_source_is_read_as_root() {
        let caps = extract(&json!({
            "id": "x", "sections": [{"controls": [{"type": "action", "source": "made-up", "id": "go"}]}]
        }));
        assert_eq!(
            refs(&caps),
            [
                "source:made-up Account/Root []",
                "source:made-up/go Elevated/Root []"
            ]
        );
    }

    #[test]
    fn own_file_shapes() {
        assert!(own_file_shape("~/.config/hyprnux/a/a.json", "a"));
        assert!(own_file_shape("~/.config/hyprnux/a/sub/b.json", "a"));
        for (path, id) in [
            ("~/.config/hyprnux/a/.json", "a"),
            ("~/.config/hyprnux/a/a.toml", "a"),
            ("~/.config/hyprnux/b/a.json", "a"),
            ("~/.config/hyprnux/a/../a.json", "a"),
            ("~/.config/hyprnux/a//a.json", "a"),
            ("/home/x/.config/hyprnux/a/a.json", "a"),
            ("~/.config/hyprnux/locales/a.json", "locales"),
            ("~/.config/hyprnux/a.b/a.json", "a.b"),
        ] {
            assert!(!own_file_shape(path, id), "{path}");
        }
    }

    const STORE: &str = "provider:com.example.store/activation";

    /// `page` without its `uses` and without every control bound to an
    /// import it lists validly: what the page would be if it did not use
    /// another app's provider.
    fn without_uses(page: &Value) -> Value {
        fn walk(value: &mut Value, imports: &[String]) {
            match value {
                Value::Object(map) => {
                    let named = map
                        .get("source")
                        .and_then(Value::as_str)
                        .and_then(import_of)
                        .is_some_and(|key| imports.iter().any(|import| import == key));
                    if named {
                        map.remove("source");
                    }
                    for inner in map.values_mut() {
                        walk(inner, imports);
                    }
                }
                Value::Array(items) => {
                    for item in items {
                        walk(item, imports);
                    }
                }
                _ => {}
            }
        }
        let imports: Vec<String> = imported_providers(page)
            .into_iter()
            .map(str::to_owned)
            .collect();
        let mut stripped = page.clone();
        walk(&mut stripped, &imports);
        if let Some(root) = stripped.as_object_mut() {
            root.remove("uses");
        }
        stripped
    }

    /// Version 1 pages of `com.example.shop` that use the provider
    /// `activation` of `com.example.store`, with the class the page must
    /// have and whether its `uses` is valid.
    fn pages_that_use_a_provider() -> Vec<(&'static str, Value, Class, bool)> {
        let uses = json!({"com.example.store/activation": {"major": 1, "with": {"entry": "demo"}}});
        let page = |extra: Value| {
            let mut page = json!({
                "schemaVersion": 1, "app": "com.example.shop", "id": "gadgets",
                "uses": uses
            });
            for (key, value) in extra.as_object().unwrap() {
                page[key] = value.clone();
            }
            page
        };
        vec![
            (
                "an info and a list",
                page(json!({"sections": [{"controls": [
                    {"type": "info", "source": STORE, "key": "state"},
                    {"type": "list", "source": STORE, "key": "detected",
                     "itemActions": [{"id": "install"}, {"id": "remove"}]}
                ]}]})),
                Class::ReadOnly,
                true,
            ),
            (
                "an action control",
                page(json!({"sections": [{"controls": [
                    {"type": "action", "id": "apply", "source": STORE}
                ]}]})),
                Class::ReadOnly,
                true,
            ),
            (
                "the action of an info",
                page(json!({"sections": [{"controls": [
                    {"type": "info", "key": "s", "source": STORE,
                     "action": {"id": "apply", "source": STORE}}
                ]}]})),
                Class::ReadOnly,
                true,
            ),
            (
                "a writing control bound to the import",
                page(json!({
                    "configFile": "~/.config/hyprnux/gadgets/gadgets.json",
                    "sections": [{"controls": [
                        {"type": "toggle", "key": "on", "source": STORE},
                        {"type": "toggle", "key": "own"}
                    ]}]
                })),
                Class::User,
                true,
            ),
            (
                "an own live provider beside the import",
                page(json!({
                    "providers": {"mine": {"exec": "p", "sha256": "ab", "protocol": 1,
                                           "live": {"actions": {"go": "user"}}}},
                    "sections": [{"controls": [
                        {"type": "info", "source": "provider:mine", "key": "k"},
                        {"type": "action", "id": "scan", "source": STORE}
                    ]}]
                })),
                Class::User,
                true,
            ),
            (
                "a root action beside the import",
                page(json!({
                    "actions": {"wipe": {"as": "root",
                                         "run": {"kind": "script", "path": "x", "sha256": "0"}}},
                    "sections": [{"controls": [{"type": "info", "source": STORE, "key": "s"}]}]
                })),
                Class::Root,
                true,
            ),
            (
                "an entry the checks refuse",
                {
                    let mut refused = page(json!({"sections": [{"controls": [
                        {"type": "info", "source": STORE, "key": "s"}
                    ]}]}));
                    refused["uses"] = json!({"com.example.store/activation": {"major": 0}});
                    refused
                },
                Class::Root,
                false,
            ),
            (
                "a source the page does not list",
                {
                    let mut unlisted = page(json!({"sections": [{"controls": [
                        {"type": "info", "source": STORE, "key": "s"}
                    ]}]}));
                    unlisted.as_object_mut().unwrap().remove("uses");
                    unlisted
                },
                Class::Root,
                false,
            ),
        ]
    }

    /// The rule of rights: a page that uses another app's provider never
    /// has a class higher than the same page without `uses` and without the
    /// controls bound to the import, nor than the same page without `uses`
    /// that keeps the source (an unknown source, at the highest class).
    #[test]
    fn a_page_that_uses_a_provider_never_gains_a_class() {
        for (name, page, class, listed) in pages_that_use_a_provider() {
            let with = extract(&page);
            assert_eq!(with.class, class, "{name}");
            let stripped = extract(&without_uses(&page));
            assert!(with.class <= stripped.class, "{name}");
            for item in &with.items {
                assert!(
                    stripped
                        .items
                        .iter()
                        .any(|kept| kept.reference == item.reference && kept.class == item.class),
                    "{name}: {} is not in the page without the import",
                    item.reference
                );
            }
            let mut kept = page.clone();
            kept.as_object_mut().unwrap().remove("uses");
            assert!(with.class <= extract(&kept).class, "{name}");
            let counted = with
                .items
                .iter()
                .any(|item| item.reference.contains("com.example.store"));
            assert_eq!(counted, !listed, "{name}");
        }
    }

    #[test]
    fn an_import_counts_for_no_capability_and_no_class() {
        let (_, page, _, _) = pages_that_use_a_provider().remove(0);
        let caps = extract(&page);
        assert!(caps.items.is_empty());
        assert_eq!(caps.class, Class::ReadOnly);
        assert_eq!(caps.requires, ["exports@1"]);
        let unlisted = pages_that_use_a_provider().remove(7).1;
        assert_eq!(
            refs(&extract(&unlisted)),
            ["source:provider:com.example.store/activation Account/Root []"]
        );
    }

    #[test]
    fn uses_requires_exports_with_either_form() {
        for uses in [
            json!({"com.example.store/activation": 1}),
            json!({"com.example.store/activation": {"major": 1, "with": {"entry": "demo"}}}),
        ] {
            let caps = extract(&json!({
                "schemaVersion": 1, "app": "com.example.shop", "id": "p", "uses": uses
            }));
            assert_eq!(caps.requires, ["exports@1"]);
            assert!(caps.items.is_empty());
        }
        let empty = extract(&json!({
            "schemaVersion": 1, "app": "com.example.shop", "id": "p", "uses": {}
        }));
        assert!(empty.requires.is_empty());
        let old = extract(&json!({
            "app": "com.example.shop", "id": "p",
            "uses": {"com.example.store/activation": 1}
        }));
        assert!(old.requires.is_empty());
    }

    #[test]
    fn a_technical_page_has_the_provider_s_and_the_export_s_capabilities() {
        let caps = extract(&json!({
            "schemaVersion": 1, "app": "com.example.store", "id": "activation",
            "technical": true,
            "providers": {"activation": {"exec": "provider/p", "sha256": "ab", "protocol": 1,
                                         "live": {"actions": {"scan": "readOnly", "apply": "user"}}}},
            "exports": {"provider:activation": 1}
        }));
        assert_eq!(
            refs(&caps),
            [
                "export:provider:activation@1 Own/ReadOnly []",
                "source:provider:activation Exec/ReadOnly []",
                "source:provider:activation/apply Exec/User []",
                "source:provider:activation/scan Exec/ReadOnly []",
            ]
        );
        assert_eq!(caps.class, Class::User);
        assert_eq!(caps.requires, ["exports@1", "live-source@1", "providers@1"]);
    }

    /// The engine's id grammar: an id that starts with `-` or `_` names no
    /// page folder, so its file is no own file.
    #[test]
    fn own_files_take_the_engine_s_id_grammar() {
        for id in ["a", "A1", "9", "my-page", "my_page", "a-", "a_"] {
            assert!(is_page_folder(id), "{id}");
            let path = format!("~/.config/hyprnux/{id}/a.json");
            assert!(own_file_shape(&path, id), "{path}");
        }
        for id in ["-a", "_a", "-", "_", "", "locales", "a.b", ".a", "a/b", "é"] {
            assert!(!is_page_folder(id), "{id}");
            let path = format!("~/.config/hyprnux/{id}/a.json");
            assert!(!own_file_shape(&path, id), "{path}");
        }
    }
}
