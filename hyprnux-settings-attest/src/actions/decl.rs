//! The typed model of a declared action, read from a
//! version 1 page's `actions` (or a built-in declaration file,
//! Settings' `actions::builtin`) with every object closed
//! (`deny_unknown_fields`): a
//! field this Settings does not read is a load error, never ignored. What
//! the fields must hold beyond their shape (paths, ids, bounds, which
//! input goes where) is checked by Settings' `actions::resolve`.

// The fields and variants follow the declaration format field for field:
// their names are their documentation.
#![allow(missing_docs)]

use std::collections::BTreeMap;
use std::fmt;

use crate::capabilities::Class;
use serde::Deserialize;
use serde_json::{Map, Value};

/// An action id: `^[a-z][A-Za-z0-9]*([.-][A-Za-z0-9]+)*$`, at
/// most 64 characters.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ActionId(String);

impl ActionId {
    /// The id, when `id` follows the grammar.
    pub fn parse(id: &str) -> Result<Self, String> {
        if crate::ids::is_action_id(id) {
            Ok(Self(id.to_string()))
        } else {
            Err(format!(
                "\"{id}\" is not an action id (a lowercase letter, then letters and digits, \
                 words joined by \".\" or \"-\", at most 64 characters)"
            ))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ActionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The input name `{token}` stands for in a `requestFile` template: never
/// an input's own name.
pub const TOKEN: &str = "token";

/// An input name: `^[a-z][A-Za-z0-9]{0,31}$`, never
/// [`TOKEN`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(try_from = "String")]
pub struct InputName(String);

/// `^[a-z][A-Za-z0-9]{0,31}$`: an input name's grammar
/// ([`TOKEN`] included: see [`InputName::parse`] for an input's own name),
/// and an `errors` entry's id's.
pub fn is_short_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    (1..=32).contains(&bytes.len())
        && bytes[0].is_ascii_lowercase()
        && bytes.iter().all(u8::is_ascii_alphanumeric)
}

impl InputName {
    /// An input's own name.
    pub fn parse(name: &str) -> Result<Self, String> {
        if name == TOKEN {
            return Err(format!(
                "\"{TOKEN}\" is not an input name: {{{TOKEN}}} is a fresh random value in a \
                 request file"
            ));
        }
        if is_short_name(name) {
            Ok(Self(name.to_string()))
        } else {
            Err(format!(
                "\"{name}\" is not an input name (a lowercase letter, then letters and digits, \
                 at most 32 characters)"
            ))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for InputName {
    type Error = String;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        Self::parse(&name)
    }
}

impl fmt::Display for InputName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The name inside a whole `{name}` placeholder, if `text` is exactly one
/// (an input fills a whole element, never part of a string).
pub fn placeholder(text: &str) -> Option<&str> {
    text.strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
        .filter(|name| is_short_name(name))
}

/// Whether `text` holds a placeholder that is not the whole of it
/// (`"--name={label}"`): refused, since an input is never pasted into a
/// string.
pub fn has_partial_placeholder(text: &str) -> bool {
    if placeholder(text).is_some() {
        return false;
    }
    text.match_indices('{').any(|(start, _)| {
        text[start + 1..]
            .split_once('}')
            .is_some_and(|(name, _)| is_short_name(name))
    })
}

/// Who an action runs as.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum As {
    #[default]
    User,
    Root,
}

/// A confirmation; every text a literal or a `$key`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ConfirmDecl {
    pub title: String,
    pub body: String,
    pub confirm_label: String,
}

/// One declared action.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ActionDecl {
    pub label: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default, rename = "as")]
    pub as_: As,
    #[serde(default)]
    pub run: Option<ExecutorDecl>,
    #[serde(default)]
    pub uses: Option<String>,
    #[serde(default)]
    pub class: Option<Class>,
    #[serde(default)]
    pub inputs: BTreeMap<InputName, InputDecl>,
    #[serde(default)]
    pub confirm: Option<ConfirmDecl>,
    #[serde(default)]
    pub destructive: bool,
    #[serde(default)]
    pub polkit_probe: Option<String>,
    /// Exit code (`"0"` to `"125"`) to message.
    #[serde(default)]
    pub results: BTreeMap<String, String>,
    #[serde(default)]
    pub after: Vec<ExecutorDecl>,
    #[serde(default)]
    pub busy_label: Option<String>,
}

/// One executor, chosen by its `kind`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ExecutorDecl {
    Script(ScriptDecl),
    Program(ProgramDecl),
    Dbus(DbusDecl),
    SystemdUnit(SystemdUnitDecl),
    RequestFile(RequestFileDecl),
    Provider(ProviderDecl),
    Compositor(CompositorDecl),
    ShellIpc(ShellIpcDecl),
    Component(ComponentDecl),
    Stream(StreamDecl),
}

/// The kind of an executor, as a manifest names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ExecutorKind {
    Script,
    Program,
    Dbus,
    SystemdUnit,
    RequestFile,
    Provider,
    Compositor,
    ShellIpc,
    Component,
    Stream,
}

impl ExecutorKind {
    /// The `kind` a manifest writes.
    pub fn name(self) -> &'static str {
        match self {
            Self::Script => "script",
            Self::Program => "program",
            Self::Dbus => "dbus",
            Self::SystemdUnit => "systemdUnit",
            Self::RequestFile => "requestFile",
            Self::Provider => "provider",
            Self::Compositor => "compositor",
            Self::ShellIpc => "shellIpc",
            Self::Component => "component",
            Self::Stream => "stream",
        }
    }
}

impl ExecutorDecl {
    pub fn kind(&self) -> ExecutorKind {
        match self {
            Self::Script(_) => ExecutorKind::Script,
            Self::Program(_) => ExecutorKind::Program,
            Self::Dbus(_) => ExecutorKind::Dbus,
            Self::SystemdUnit(_) => ExecutorKind::SystemdUnit,
            Self::RequestFile(_) => ExecutorKind::RequestFile,
            Self::Provider(_) => ExecutorKind::Provider,
            Self::Compositor(_) => ExecutorKind::Compositor,
            Self::ShellIpc(_) => ExecutorKind::ShellIpc,
            Self::Component(_) => ExecutorKind::Component,
            Self::Stream(_) => ExecutorKind::Stream,
        }
    }
}

/// One element of an `argv` (or of a `shellIpc`'s `args`): a literal, or
/// a whole `{input}`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub enum ArgElement {
    Literal(String),
    Input(String),
}

impl TryFrom<String> for ArgElement {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        if let Some(name) = placeholder(&text) {
            return Ok(Self::Input(name.to_string()));
        }
        if has_partial_placeholder(&text) {
            return Err(format!(
                "\"{text}\" puts an input inside a string: an input fills a whole element \
                 (write it as its own element, \"{{name}}\")"
            ));
        }
        Ok(Self::Literal(text))
    }
}

/// `script`: a script file of the page, or an inline script.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ScriptDecl {
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub inline: Option<String>,
    #[serde(default)]
    pub interpreter: Option<String>,
    #[serde(default)]
    pub argv: Vec<ArgElement>,
    #[serde(default)]
    pub stdin: Option<InputName>,
    #[serde(default)]
    pub timeout: Option<u64>,
    #[serde(default)]
    pub companions: BTreeMap<String, String>,
    #[serde(default)]
    pub writes: Vec<String>,
    #[serde(default)]
    pub system: bool,
}

/// The `program` executor.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProgramDecl {
    pub exec: String,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub argv: Vec<ArgElement>,
    #[serde(default)]
    pub env: Vec<String>,
    /// Variables set to a fixed value, each name and value from the closed
    /// table (`exec::PROGRAM_SET_ENV`): `LC_ALL=C` for a program whose
    /// output or errors are read.
    #[serde(default)]
    pub set_env: BTreeMap<String, String>,
    #[serde(default)]
    pub timeout: Option<u64>,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub system: bool,
    /// Its standard output kept for whoever ran the action (a live
    /// source's built-in declaration), at most `maxBytes`.
    #[serde(default)]
    pub output: Option<OutputDecl>,
    /// A failure's exit code and standard error read as an error id.
    #[serde(default)]
    pub errors: Vec<ErrorDecl>,
}

/// `stream`: a helper that sends images to a `video` control on
/// its standard output for as long as the control shows them, never as a
/// one-shot action. Run in its own sandbox, from the file whose `sha256`
/// is checked; its `argv` is literal (`--protocol 1`, `--size`, `--fps`
/// among it), and `access` names what the sandbox lets it reach:
/// `pipewire` only in version 1.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct StreamDecl {
    pub exec: String,
    pub sha256: String,
    #[serde(default)]
    pub argv: Vec<ArgElement>,
    #[serde(default)]
    pub access: Vec<String>,
}

/// `program.output`: how much of the standard output is kept.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct OutputDecl {
    pub max_bytes: u64,
}

/// One entry of a `program`'s or a `dbus`'s `errors`: what a failure must
/// show to be this error (all its conditions), its id, and its message.
/// The first entry that matches is the one.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ErrorDecl {
    /// `program`: the exit code (1 to 125).
    #[serde(default)]
    pub exit: Option<i64>,
    /// `program`: a literal its standard error holds.
    #[serde(default)]
    pub stderr: Option<String>,
    /// `dbus`: the error name, exactly, or `*.<last element>`.
    #[serde(default)]
    pub dbus_error: Option<String>,
    /// The error's id, which a live source reads (`^[a-z][A-Za-z0-9]{0,31}$`).
    pub id: String,
    /// What the person reads: a literal or a `$key` (else `results`'s, or
    /// the generic failure).
    #[serde(default)]
    pub message: Option<String>,
}

/// A D-Bus bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Bus {
    System,
    Session,
}

/// `dbus`: a system bus call, with basic argument types and variants of them.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct DbusDecl {
    pub bus: Bus,
    pub dest: String,
    pub path: String,
    pub interface: String,
    pub member: String,
    #[serde(default)]
    pub signature: String,
    #[serde(default)]
    pub args: Vec<Value>,
    #[serde(default)]
    pub interactive: bool,
    /// The reply's D-Bus signature (basic types, or `v` holding one): the
    /// reply is read, checked against it and handed back; without it the
    /// reply is not read.
    #[serde(default)]
    pub reply: Option<String>,
    /// A failure's D-Bus error name read as an error id.
    #[serde(default)]
    pub errors: Vec<ErrorDecl>,
}

/// `systemdUnit`: read, but run only by a later Settings.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SystemdUnitDecl {
    pub scope: String,
    pub unit: String,
    pub op: String,
}

/// The `requestFile` executor.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RequestFileDecl {
    pub path: String,
    pub template: Map<String, Value>,
}

/// One edit of a `provider` executor: `{key, value}` or `{key, delete:
/// true}`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct EditDecl {
    pub key: String,
    #[serde(default)]
    pub value: Option<Value>,
    #[serde(default)]
    pub delete: Option<bool>,
}

/// The `provider` executor.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProviderDecl {
    pub provider: String,
    pub target: String,
    pub edits: Vec<EditDecl>,
}

/// A `compositor` operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CompositorOp {
    Reload,
    Keyword,
}

/// The `compositor` executor.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CompositorDecl {
    pub op: CompositorOp,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub value: Option<Value>,
}

/// The `shellIpc` executor.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ShellIpcDecl {
    pub target: String,
    pub verb: String,
    #[serde(default)]
    pub args: Vec<ArgElement>,
    /// Its time limit, 1 to 30 seconds (default 5).
    #[serde(default)]
    pub timeout: Option<u64>,
    /// Started and not waited for (no time limit): it is done once started.
    #[serde(default)]
    pub detached: bool,
}

/// `component`: `with` maps the component's own input names to
/// the action's inputs.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ComponentDecl {
    pub component: String,
    #[serde(default)]
    pub with: BTreeMap<String, InputName>,
}

/// An input's type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InputKind {
    Bool,
    Int,
    Enum,
    Text,
    Set,
    Date,
    Id,
    Secret,
    File,
    Path,
}

impl InputKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Bool => "bool",
            Self::Int => "int",
            Self::Enum => "enum",
            Self::Text => "text",
            Self::Set => "set",
            Self::Date => "date",
            Self::Id => "id",
            Self::Secret => "secret",
            Self::File => "file",
            Self::Path => "path",
        }
    }

    /// Whether its value only ever goes to the standard input.
    pub fn stdin_only(self) -> bool {
        matches!(self, Self::Secret | Self::File)
    }
}

/// One input: its type, its bounds, where its value comes from.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct InputDecl {
    #[serde(rename = "type")]
    pub kind: InputKind,
    #[serde(default)]
    pub min: Option<i64>,
    #[serde(default)]
    pub max: Option<i64>,
    #[serde(default)]
    pub values: Option<Vec<String>>,
    #[serde(default)]
    pub max_length: Option<u64>,
    #[serde(default)]
    pub pattern: Option<String>,
    #[serde(default)]
    pub length: Option<u64>,
    #[serde(default)]
    pub max_bytes: Option<u64>,
    pub from: FromDecl,
}

/// `from` as written: exactly one of its fields (checked by
/// [`FromDecl::read`]).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FromDecl {
    #[serde(default)]
    key: Option<String>,
    #[serde(default)]
    field: Option<String>,
    #[serde(default)]
    item: Option<String>,
    #[serde(default)]
    value: Option<bool>,
    #[serde(default)]
    live: Option<LiveFrom>,
    #[serde(default, rename = "const")]
    constant: Option<Value>,
}

/// `from.live`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveFrom {
    pub source: String,
    pub key: String,
}

/// Where an input's value comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum ValueFrom {
    /// A config key of the control's store, relative to `configPath`.
    Key(String),
    /// A field of the submitted form or the shown record.
    Field(String),
    /// A field of the list row.
    Item(String),
    /// The new value of an `itemToggle`, `itemShortcut` or `itemSelect`.
    Value,
    /// A live source's key.
    Live { source: String, key: String },
    /// A constant of the input's type.
    Const(Value),
}

/// The kinds of [`ValueFrom`], to say which a position offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FromKind {
    Key,
    Field,
    Item,
    Value,
    Live,
    Const,
}

impl FromKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Key => "key",
            Self::Field => "field",
            Self::Item => "item",
            Self::Value => "value",
            Self::Live => "live",
            Self::Const => "const",
        }
    }
}

impl ValueFrom {
    pub fn kind(&self) -> FromKind {
        match self {
            Self::Key(_) => FromKind::Key,
            Self::Field(_) => FromKind::Field,
            Self::Item(_) => FromKind::Item,
            Self::Value => FromKind::Value,
            Self::Live { .. } => FromKind::Live,
            Self::Const(_) => FromKind::Const,
        }
    }
}

impl FromDecl {
    /// The one place the value comes from; an error when there are none or
    /// several, or `value` is not `true`, or a name is empty.
    pub fn read(&self) -> Result<ValueFrom, String> {
        let mut found = Vec::new();
        let named = |what: &str, name: &Option<String>| match name {
            Some(name) if name.is_empty() => Err(format!("\"from.{what}\" is empty")),
            _ => Ok(()),
        };
        named("key", &self.key)?;
        named("field", &self.field)?;
        named("item", &self.item)?;
        if let Some(key) = &self.key {
            found.push(ValueFrom::Key(key.clone()));
        }
        if let Some(field) = &self.field {
            found.push(ValueFrom::Field(field.clone()));
        }
        if let Some(item) = &self.item {
            found.push(ValueFrom::Item(item.clone()));
        }
        match self.value {
            Some(true) => found.push(ValueFrom::Value),
            Some(false) => return Err("\"from.value\" is written true".to_string()),
            None => {}
        }
        if let Some(live) = &self.live {
            if live.source.is_empty() || live.key.is_empty() {
                return Err("\"from.live\" names a source and a key".to_string());
            }
            found.push(ValueFrom::Live {
                source: live.source.clone(),
                key: live.key.clone(),
            });
        }
        if let Some(constant) = &self.constant {
            found.push(ValueFrom::Const(constant.clone()));
        }
        match found.len() {
            1 => Ok(found.remove(0)),
            0 => Err(
                "\"from\" names where the value comes from: one of key, field, item, value, \
                      live, const"
                    .to_string(),
            ),
            _ => Err("\"from\" names one place only".to_string()),
        }
    }
}

/// `actions` as written: each key an action id, each value an
/// action object of closed fields. The first error names the action.
pub fn parse_actions(raw: Option<&Value>) -> Result<BTreeMap<ActionId, ActionDecl>, String> {
    let Some(raw) = raw else {
        return Ok(BTreeMap::new());
    };
    let Value::Object(actions) = raw else {
        return Err(format!(
            "invalid \"actions\": {raw} is not an object of action id to action"
        ));
    };
    let mut parsed = BTreeMap::new();
    for (id, action) in actions {
        let id = ActionId::parse(id).map_err(|e| format!("invalid \"actions\": {e}"))?;
        let decl = ActionDecl::deserialize(action)
            .map_err(|e| format!("invalid \"actions\": actions.{id}: {e}"))?;
        parsed.insert(id, decl);
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn placeholders_fill_whole_elements_only() {
        assert_eq!(placeholder("{label}"), Some("label"));
        assert_eq!(placeholder("{Label}"), None);
        assert_eq!(placeholder("label"), None);
        assert!(has_partial_placeholder("--name={label}"));
        assert!(has_partial_placeholder("{a}{b}"));
        assert!(!has_partial_placeholder("{label}"));
        assert!(!has_partial_placeholder("{ not one }"));
        assert!(!has_partial_placeholder("a}{b"));
        let element: Result<ArgElement, _> = serde_json::from_value(json!("--x={y}"));
        assert!(element.unwrap_err().to_string().contains("whole element"));
        assert_eq!(
            serde_json::from_value::<ArgElement>(json!("{y}")).unwrap(),
            ArgElement::Input("y".into())
        );
    }

    #[test]
    fn an_executor_s_fields_are_closed_and_its_kind_known() {
        let ok = json!({"kind": "program", "exec": "/usr/bin/true", "argv": ["{a}", "b"]});
        let ExecutorDecl::Program(program) = serde_json::from_value(ok).unwrap() else {
            panic!("a program");
        };
        assert_eq!(program.argv[0], ArgElement::Input("a".into()));
        for bad in [
            json!({"kind": "program", "exec": "/usr/bin/true", "shell": true}),
            json!({"kind": "teleport"}),
            json!({"exec": "/usr/bin/true"}),
        ] {
            assert!(serde_json::from_value::<ExecutorDecl>(bad).is_err());
        }
    }

    #[test]
    fn a_stream_needs_its_digest_and_has_closed_fields() {
        let ok = json!({"kind": "stream", "exec": "/usr/lib/x/preview", "sha256": "ab",
                        "argv": ["--protocol", "1"], "access": ["pipewire"]});
        let ExecutorDecl::Stream(stream) = serde_json::from_value(ok).unwrap() else {
            panic!("a stream");
        };
        assert_eq!(stream.access, ["pipewire"]);
        assert_eq!(stream.argv[1], ArgElement::Literal("1".into()));
        assert_eq!(ExecutorKind::Stream.name(), "stream");
        for bad in [
            json!({"kind": "stream", "exec": "/usr/lib/x/preview"}),
            json!({"kind": "stream", "exec": "/a", "sha256": "ab", "timeout": 5}),
            json!({"kind": "stream", "sha256": "ab"}),
        ] {
            assert!(serde_json::from_value::<ExecutorDecl>(bad).is_err());
        }
    }

    #[test]
    fn from_names_exactly_one_place() {
        let read = |value: Value| serde_json::from_value::<FromDecl>(value).unwrap().read();
        assert_eq!(read(json!({"key": "a"})), Ok(ValueFrom::Key("a".into())));
        assert_eq!(read(json!({"value": true})), Ok(ValueFrom::Value));
        assert_eq!(read(json!({"const": 3})), Ok(ValueFrom::Const(json!(3))));
        assert!(read(json!({})).is_err());
        assert!(read(json!({"key": "a", "item": "b"})).is_err());
        assert!(read(json!({"value": false})).is_err());
        assert!(read(json!({"key": ""})).is_err());
        assert!(serde_json::from_value::<FromDecl>(json!({"other": 1})).is_err());
    }

    #[test]
    fn input_names_follow_the_grammar_and_token_is_reserved() {
        assert!(InputName::parse("label").is_ok());
        assert!(InputName::parse("token").is_err());
        assert!(InputName::parse("Label").is_err());
        assert!(InputName::parse(&"a".repeat(33)).is_err());
        assert!(parse_actions(Some(&json!({"Bad": {"label": "x"}}))).is_err());
        assert!(parse_actions(Some(&json!({"ok": {"label": "x", "colour": 1}}))).is_err());
        assert!(parse_actions(Some(&json!([]))).is_err());
    }
}
