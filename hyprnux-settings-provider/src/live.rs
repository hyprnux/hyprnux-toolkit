//! The provider side of the live source capability (`live@1`, spec
//! of the standard's live source document): a provider that shows state and answers
//! clicks, instead of turning bytes into bytes. A provider written in Rust
//! implements [`LiveHandler`] and calls [`serve_live`] on its standard input
//! and output.
//!
//! It is the minimal server, generic over what a page shows:
//!
//! - `hello` names protocol 1, no format, the ops `snapshot` and `invoke`
//!   and the capability `live@1`;
//! - `snapshot` answers [`Snapshot`]: scalar `values`, `lists` of [`Row`]s
//!   and the folders to `watch`, checked against the bounds of the spec
//!   before they are written, so a provider never sends an answer Settings
//!   would refuse whole;
//! - `invoke` answers [`Done`] (`ok`, a notice, a copy to the clipboard, a
//!   request to read the pages again), or a [`LiveError`] with one of the
//!   standard [`LiveCode`]s;
//! - the closed effect `{"reload": "pages"}` is asked with
//!   [`Done::reload_pages`] and [`Snapshot::reload_pages`].
//!
//! Like the rest of the crate it starts no process, reads no file and no
//! clock: the provider's own code does, inside the sandbox Settings gives it.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, Write};

use serde_json::{json, Map, Value};

use crate::{check_key, write_line, Fault, LineReader, PROTOCOL, PROTOCOL_FIELD};

/// The most scalar keys a snapshot holds.
pub const MAX_VALUES: usize = 256;
/// The longest string value, in bytes.
pub const MAX_VALUE_STRING: usize = 4096;
/// The most lists a snapshot holds.
pub const MAX_LISTS: usize = 16;
/// The longest list name, in bytes.
pub const MAX_LIST_NAME: usize = 64;
/// The most rows a list holds.
pub const MAX_ROWS: usize = 1000;
/// The longest row id, in bytes.
pub const MAX_ID: usize = 128;
/// The most fields a row holds.
pub const MAX_FIELDS: usize = 32;
/// The longest string field, in bytes.
pub const MAX_FIELD_STRING: usize = 1024;
/// The most folders a snapshot asks Settings to follow.
pub const MAX_WATCH: usize = 8;
/// The longest text key, in bytes.
pub const MAX_TEXT_KEY: usize = 128;
/// The longest literal text or fallback, in bytes.
pub const MAX_TEXT: usize = 512;
/// The most arguments of a text with a key.
pub const MAX_TEXT_ARGS: usize = 8;
/// The longest text argument, in bytes.
pub const MAX_TEXT_ARG: usize = 256;
/// The most characters of a copy to the clipboard.
pub const MAX_COPY_CHARS: usize = 256;
/// The longest folder to follow, in bytes.
const MAX_FOLDER: usize = 4096;
/// The longest icon name, in bytes.
const MAX_ICON: usize = 64;

/// What went wrong with a live request: the codes a live provider answers
/// with (spec `live-source.md`, "Arguments and result"), on top of the
/// version 1 codes that still apply to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LiveCode {
    /// The request speaks a protocol version the provider does not.
    ProtocolUnsupported,
    /// The provider does not do this operation.
    OpUnsupported,
    /// The action is not one the provider answers.
    ActionUnknown,
    /// The row is gone since the last snapshot: nothing was done.
    RowUnknown,
    /// Another operation is running: try again.
    Busy,
    /// The state cannot be read or the action cannot run now.
    Unavailable,
    /// Anything else.
    Internal,
}

impl LiveCode {
    /// The code as it is written on the wire (`action.unknown`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ProtocolUnsupported => "protocol.unsupported",
            Self::OpUnsupported => "op.unsupported",
            Self::ActionUnknown => "action.unknown",
            Self::RowUnknown => "row.unknown",
            Self::Busy => "busy",
            Self::Unavailable => "unavailable",
            Self::Internal => "internal",
        }
    }
}

impl std::fmt::Display for LiveCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// An error answer: a code, an English message for the log, and the key of
/// the page's catalogs shown as the failure when there is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveError {
    /// The code Settings translates.
    pub code: LiveCode,
    /// For the log, never shown as it is.
    pub message: String,
    /// A key of the page's catalogs, shown as the failure.
    pub key: Option<String>,
}

impl LiveError {
    /// An error with `code` and `message`, showing no key.
    pub fn new(code: LiveCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            key: None,
        }
    }

    /// The same error, showing `key`.
    pub fn with_key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// The `error` object as it is written on the wire.
    pub fn to_value(&self) -> Value {
        let mut error = Map::new();
        error.insert("code".into(), Value::from(self.code.as_str()));
        if let Some(key) = &self.key {
            error.insert("key".into(), Value::from(key.as_str()));
        }
        error.insert("message".into(), Value::from(self.message.as_str()));
        Value::Object(error)
    }
}

impl std::fmt::Display for LiveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for LiveError {}

fn internal(message: impl Into<String>) -> LiveError {
    LiveError::new(LiveCode::Internal, message)
}

/// A text of a snapshot: a literal, or a key of the page's catalogs with
/// its arguments and a fallback (spec "Text with a key and a fallback").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Text {
    /// Shown as it is.
    Literal(String),
    /// Looked up in the page's catalogs.
    Key {
        /// The catalog key.
        key: String,
        /// The `{{name}}` arguments.
        args: BTreeMap<String, String>,
        /// Shown when the catalogs have no such key.
        fallback: Option<String>,
    },
}

impl Text {
    /// A literal text.
    pub fn literal(text: impl Into<String>) -> Self {
        Self::Literal(text.into())
    }

    /// A catalog key and the text shown when it is missing.
    pub fn key(key: impl Into<String>, fallback: impl Into<String>) -> Self {
        Self::Key {
            key: key.into(),
            args: BTreeMap::new(),
            fallback: Some(fallback.into()),
        }
    }

    /// The same text with the argument `name` (a literal has none).
    pub fn with_arg(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        if let Self::Key { args, .. } = &mut self {
            args.insert(name.into(), value.into());
        }
        self
    }

    /// The text as it is written on the wire, within the spec's bounds.
    pub fn to_value(&self) -> Result<Value, LiveError> {
        match self {
            Self::Literal(text) if text.len() <= MAX_TEXT => Ok(Value::from(text.as_str())),
            Self::Literal(_) => Err(internal(format!("a text over {MAX_TEXT} bytes"))),
            Self::Key {
                key,
                args,
                fallback,
            } => {
                if !plain(key, MAX_TEXT_KEY) {
                    return Err(internal(format!("{key:?} is not a text key")));
                }
                if args.len() > MAX_TEXT_ARGS {
                    return Err(internal(format!(
                        "a text with over {MAX_TEXT_ARGS} arguments"
                    )));
                }
                if args
                    .iter()
                    .any(|(name, value)| !plain(name, MAX_TEXT_KEY) || value.len() > MAX_TEXT_ARG)
                {
                    return Err(internal(format!("a bad argument of the text {key:?}")));
                }
                let mut text = Map::new();
                text.insert("key".into(), Value::from(key.as_str()));
                if !args.is_empty() {
                    let args = args
                        .iter()
                        .map(|(n, v)| (n.clone(), Value::from(v.as_str())));
                    text.insert("args".into(), Value::Object(args.collect()));
                }
                if let Some(fallback) = fallback {
                    if fallback.len() > MAX_TEXT {
                        return Err(internal(format!("the fallback of {key:?} is too long")));
                    }
                    text.insert("fallback".into(), Value::from(fallback.as_str()));
                }
                Ok(Value::Object(text))
            }
        }
    }
}

/// What a row shows of its own state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum RowState {
    /// The usual one.
    #[default]
    Idle,
    /// A spinner.
    Busy,
    /// Dimmed, with the reason.
    Disabled(Text),
}

/// An action a row offers now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Offer {
    /// Pressable.
    Enabled,
    /// Shown, not pressable, with the reason.
    Disabled(Text),
}

/// One row of a list.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// 1 to [`MAX_ID`] bytes, unique in its list and stable from one
    /// snapshot to the next.
    pub id: String,
    /// The row's title.
    pub title: Text,
    /// A text under the title.
    pub subtitle: Option<Text>,
    /// An id of the control's `groups`.
    pub group: Option<String>,
    /// The row's facets: strings, numbers or booleans.
    pub fields: BTreeMap<String, Value>,
    /// Idle, busy or disabled.
    pub state: RowState,
    /// The action ids the row offers now.
    pub actions: BTreeMap<String, Offer>,
    /// The value of an `itemToggle`.
    pub toggle: Option<bool>,
    /// A manifest icon name.
    pub icon: Option<String>,
}

impl Row {
    /// A row with an id and a title, and nothing else.
    pub fn new(id: impl Into<String>, title: Text) -> Self {
        Self {
            id: id.into(),
            title,
            subtitle: None,
            group: None,
            fields: BTreeMap::new(),
            state: RowState::Idle,
            actions: BTreeMap::new(),
            toggle: None,
            icon: None,
        }
    }

    fn to_value(&self) -> Result<Value, LiveError> {
        if !plain(&self.id, MAX_ID) {
            return Err(internal(format!("{:?} is not a row id", self.id)));
        }
        let mut row = Map::new();
        row.insert("id".into(), Value::from(self.id.as_str()));
        row.insert("title".into(), self.title.to_value()?);
        if let Some(subtitle) = &self.subtitle {
            row.insert("subtitle".into(), subtitle.to_value()?);
        }
        if let Some(group) = &self.group {
            if !plain(group, MAX_ID) {
                return Err(internal(format!("{group:?} is not a group id")));
            }
            row.insert("group".into(), Value::from(group.as_str()));
        }
        if !self.fields.is_empty() {
            if self.fields.len() > MAX_FIELDS {
                return Err(internal(format!(
                    "row {:?}: over {MAX_FIELDS} fields",
                    self.id
                )));
            }
            let mut fields = Map::new();
            for (name, value) in &self.fields {
                if !check_key(name) {
                    return Err(internal(format!("{name:?} is not a field name")));
                }
                scalar(value, MAX_FIELD_STRING, false)
                    .map_err(|why| internal(format!("row {:?}, field {name:?}: {why}", self.id)))?;
                fields.insert(name.clone(), value.clone());
            }
            row.insert("fields".into(), Value::Object(fields));
        }
        match &self.state {
            RowState::Idle => {}
            RowState::Busy => {
                row.insert("state".into(), Value::from("busy"));
            }
            RowState::Disabled(reason) => {
                row.insert("state".into(), json!({ "disabled": reason.to_value()? }));
            }
        }
        if !self.actions.is_empty() {
            let mut actions = Map::new();
            for (id, offer) in &self.actions {
                if !check_key(id) {
                    return Err(internal(format!("{id:?} is not an action id")));
                }
                let offer = match offer {
                    Offer::Enabled => Value::Bool(true),
                    Offer::Disabled(reason) => json!({ "disabled": reason.to_value()? }),
                };
                actions.insert(id.clone(), offer);
            }
            row.insert("actions".into(), Value::Object(actions));
        }
        if let Some(toggle) = self.toggle {
            row.insert("toggle".into(), Value::Bool(toggle));
        }
        if let Some(icon) = &self.icon {
            if !plain(icon, MAX_ICON) {
                return Err(internal(format!("{icon:?} is not an icon name")));
            }
            row.insert("icon".into(), Value::from(icon.as_str()));
        }
        Ok(Value::Object(row))
    }
}

/// `snapshot`'s answer: everything the page binds, in one.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    /// The scalar keys a control reads (`info`, `progress`, a `condition`).
    pub values: BTreeMap<String, Value>,
    /// The lists a `list` control names with its `key`, rows in order.
    pub lists: BTreeMap<String, Vec<Row>>,
    /// The folders Settings follows: absolute or `~/…`, each inside a
    /// folder of the provider's `access`.
    pub watch: Vec<String>,
    /// Asks Settings to read the pages and their texts again, with the
    /// `{"reload": "pages"}` effect in the answer's `effects`. Settings
    /// honors it only in a snapshot it asked after an event of a followed
    /// folder (a work that outlives its `invoke` ends there); in any other
    /// snapshot it ignores and logs it. It is the only effect a snapshot
    /// carries.
    pub reload_pages: bool,
}

impl Snapshot {
    /// The `result` object as it is written on the wire. Refused, as an
    /// [`LiveCode::Internal`] error, when it is outside the spec's bounds:
    /// Settings would refuse it whole.
    pub fn to_result(&self) -> Result<Map<String, Value>, LiveError> {
        if self.values.len() > MAX_VALUES {
            return Err(internal(format!("over {MAX_VALUES} values")));
        }
        let mut values = Map::new();
        for (key, value) in &self.values {
            if !check_key(key) {
                return Err(internal(format!("{key:?} is not a key")));
            }
            scalar(value, MAX_VALUE_STRING, true)
                .map_err(|why| internal(format!("value {key:?}: {why}")))?;
            values.insert(key.clone(), value.clone());
        }
        if self.lists.len() > MAX_LISTS {
            return Err(internal(format!("over {MAX_LISTS} lists")));
        }
        let mut lists = Map::new();
        for (name, rows) in &self.lists {
            if !plain(name, MAX_LIST_NAME) {
                return Err(internal(format!("{name:?} is not a list name")));
            }
            if rows.len() > MAX_ROWS {
                return Err(internal(format!("list {name:?}: over {MAX_ROWS} rows")));
            }
            let mut seen = BTreeSet::new();
            let mut written = Vec::with_capacity(rows.len());
            for row in rows {
                if !seen.insert(row.id.as_str()) {
                    return Err(internal(format!("list {name:?}: row {:?} twice", row.id)));
                }
                written.push(row.to_value()?);
            }
            lists.insert(name.clone(), json!({ "rows": written }));
        }
        if self.watch.len() > MAX_WATCH {
            return Err(internal(format!("over {MAX_WATCH} folders to follow")));
        }
        for folder in &self.watch {
            let rooted = folder.starts_with('/') || folder.starts_with("~/");
            if !rooted || !plain(folder, MAX_FOLDER) {
                return Err(internal(format!("{folder:?} is not a folder to follow")));
            }
        }
        let mut result = Map::new();
        result.insert("values".into(), Value::Object(values));
        result.insert("lists".into(), Value::Object(lists));
        result.insert("watch".into(), json!(self.watch));
        if self.reload_pages {
            result.insert("effects".into(), json!([reload_pages_effect()]));
        }
        Ok(result)
    }
}

/// An `invoke` request, as the provider reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct Invoke {
    /// The action's id, one of the provider's `live.actions`.
    pub action: String,
    /// The control's list key, absent for an `action` control.
    pub list: Option<String>,
    /// The targeted row's id, absent for a footer row or an `action`
    /// control. Only an id: the provider looks the rest up itself.
    pub row: Option<String>,
    /// The values the control gives, such as `value` for a switch.
    pub args: Map<String, Value>,
    /// The interface language tag, for information.
    pub language: String,
    /// The fixed parameters of the `uses` entry of the page that makes the
    /// call (`params.with`), present only when the provider is used by a
    /// page of another app and that page wrote some; `None` when the request
    /// has no `with`. The values are strings, as the request carries them.
    ///
    /// It comes from another app's page, which this provider's author does
    /// not control: validate it against your own data and refuse any key or
    /// value you do not know (for instance with `action.unknown`), never read
    /// it as a path, a command or a key of something else. It selects, it
    /// grants nothing.
    pub with: Option<BTreeMap<String, String>>,
}

/// `invoke`'s answer when it went through: `ok`, and optionally a notice
/// shown once, a text copied to the clipboard and a request to read the
/// pages again.
///
/// Build it with `..Default::default()` (or [`Done::default`]) so that a
/// new optional field never breaks the call site.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Done {
    /// A text shown once, in the control.
    pub notice: Option<Text>,
    /// A text copied to the clipboard, at most [`MAX_COPY_CHARS`]
    /// characters.
    pub copy: Option<String>,
    /// Asks Settings to read the pages and their texts again, with the
    /// `{"reload": "pages"}` effect: for a provider whose work installs or
    /// removes a page. When `copy` is set too, `effects` lists `copy` first,
    /// then `reload`.
    pub reload_pages: bool,
}

impl Done {
    /// The `result` object as it is written on the wire.
    pub fn to_result(&self) -> Result<Value, LiveError> {
        let mut result = Map::new();
        result.insert("ok".into(), Value::Bool(true));
        if let Some(notice) = &self.notice {
            result.insert("notice".into(), notice.to_value()?);
        }
        let mut effects = Vec::new();
        if let Some(text) = &self.copy {
            if text.chars().count() > MAX_COPY_CHARS {
                return Err(internal(format!("a copy over {MAX_COPY_CHARS} characters")));
            }
            effects.push(json!({ "copy": { "text": text } }));
        }
        if self.reload_pages {
            effects.push(reload_pages_effect());
        }
        if !effects.is_empty() {
            result.insert("effects".into(), Value::Array(effects));
        }
        Ok(Value::Object(result))
    }
}

/// The closed effect that asks Settings to read the pages again: the object
/// `{"reload": "pages"}`, with no other field.
fn reload_pages_effect() -> Value {
    json!({ "reload": "pages" })
}

/// What a live provider does with each operation.
pub trait LiveHandler {
    /// Everything the page binds, for the page `page` (its id) in the
    /// interface language `language` (for information: texts go as keys).
    fn snapshot(&mut self, page: &str, language: &str) -> Result<Snapshot, LiveError>;

    /// Runs one action of the provider. [`serve_live`] has checked nothing
    /// but the request's shape: the action id, the row and the arguments
    /// are the handler's to check.
    fn invoke(&mut self, call: &Invoke) -> Result<Done, LiveError>;
}

/// Answers every request read from `input` on `output`, one at a time,
/// until `input` ends: `hello` with `name` and `version`, `snapshot` and
/// `invoke` through `handler`, and `op.unsupported` for any other op. A
/// request it can read but not do gets an error answer; a line it can't
/// answer at all (no `id`, not an object) ends the loop with its fault, as
/// does a broken stream.
pub fn serve_live<R: BufRead, W: Write>(
    input: R,
    mut output: W,
    name: &str,
    version: &str,
    handler: &mut impl LiveHandler,
) -> Result<(), Fault> {
    let mut lines = LineReader::new(input);
    while let Some(line) = lines.read()? {
        let (id, outcome) = answer(&line, name, version, handler)?;
        let message = match outcome {
            Ok(result) => json!({ "id": id, "result": result }),
            Err(error) => json!({ "id": id, "error": error.to_value() }),
        };
        write_line(&mut output, &message)?;
    }
    Ok(())
}

/// The request's id and what it is answered with.
type Answered = (u64, Result<Value, LiveError>);

fn answer(
    line: &Value,
    name: &str,
    version: &str,
    handler: &mut impl LiveHandler,
) -> Result<Answered, Fault> {
    let id = line
        .get("id")
        .and_then(Value::as_u64)
        .ok_or_else(|| Fault::Shape("a request without an integer \"id\"".into()))?;
    if line.get(PROTOCOL_FIELD) != Some(&Value::from(PROTOCOL)) {
        let error = LiveError::new(
            LiveCode::ProtocolUnsupported,
            format!("\"{PROTOCOL_FIELD}\" is not {PROTOCOL}"),
        );
        return Ok((id, Err(error)));
    }
    let Some(Value::String(op)) = line.get("op") else {
        return Err(Fault::Shape("a request without a string \"op\"".into()));
    };
    let Some(Value::Object(params)) = line.get("params") else {
        return Err(Fault::Shape("a request without a \"params\" object".into()));
    };
    Ok((id, run(op, params, name, version, handler)))
}

fn run(
    op: &str,
    params: &Map<String, Value>,
    name: &str,
    version: &str,
    handler: &mut impl LiveHandler,
) -> Result<Value, LiveError> {
    let text = |key: &str| params.get(key).and_then(Value::as_str);
    match op {
        "hello" => Ok(json!({
            "protocol": PROTOCOL,
            "name": name,
            "version": version,
            "formats": [],
            "ops": ["snapshot", "invoke"],
            "capabilities": ["live@1"],
            "preservesComments": false,
        })),
        "snapshot" => {
            let snapshot =
                handler.snapshot(text("page").unwrap_or(""), text("language").unwrap_or(""))?;
            snapshot.to_result().map(Value::Object)
        }
        "invoke" => {
            let Some(action) = text("action") else {
                return Err(LiveError::new(
                    LiveCode::ActionUnknown,
                    "an invoke without an \"action\"",
                ));
            };
            let args = match params.get("args") {
                None => Map::new(),
                Some(Value::Object(args)) => args.clone(),
                Some(_) => return Err(internal("\"params.args\" is not an object")),
            };
            let with = match params.get("with") {
                None => None,
                Some(Value::Object(with)) => Some(with_strings(with)?),
                Some(_) => return Err(internal("\"params.with\" is not an object")),
            };
            let call = Invoke {
                action: action.to_string(),
                list: text("list").map(str::to_string),
                row: text("row").map(str::to_string),
                args,
                language: text("language").unwrap_or("").to_string(),
                with,
            };
            handler.invoke(&call)?.to_result()
        }
        other => Err(LiveError::new(
            LiveCode::OpUnsupported,
            format!("no op {other:?} in live@1"),
        )),
    }
}

/// The strings of a request's `with` object; a value that is not a string
/// makes the request invalid, as a `params.args` that is not an object does.
fn with_strings(with: &Map<String, Value>) -> Result<BTreeMap<String, String>, LiveError> {
    let mut strings = BTreeMap::new();
    for (key, value) in with {
        let Value::String(text) = value else {
            return Err(internal(
                "\"params.with\" holds a value that is not a string",
            ));
        };
        strings.insert(key.clone(), text.clone());
    }
    Ok(strings)
}

/// 1 to `max` bytes without a control character.
fn plain(text: &str, max: usize) -> bool {
    !text.is_empty() && text.len() <= max && !text.chars().any(char::is_control)
}

/// A JSON scalar: a boolean, a number, a string of at most `max` bytes, and
/// `null` when `null_ok`.
fn scalar(value: &Value, max: usize, null_ok: bool) -> Result<(), String> {
    match value {
        Value::Null if null_ok => Ok(()),
        Value::Null => Err("null".into()),
        Value::Bool(_) | Value::Number(_) => Ok(()),
        Value::String(text) if text.len() <= max => Ok(()),
        Value::String(_) => Err(format!("a string over {max} bytes")),
        Value::Array(_) | Value::Object(_) => Err("not a scalar".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A provider with one list of one row and the action `copy-id`.
    struct Toy {
        rows: Vec<Row>,
        watch: Vec<String>,
    }

    impl Toy {
        fn new() -> Self {
            let mut row = Row::new("nvidia-open", Text::key("t.nvidia", "NVIDIA open driver"));
            row.fields.insert("family".into(), json!("gpu"));
            row.actions.insert("copy-id".into(), Offer::Enabled);
            Self {
                rows: vec![row],
                watch: vec!["/var/lib/toy".into()],
            }
        }
    }

    impl LiveHandler for Toy {
        fn snapshot(&mut self, page: &str, _: &str) -> Result<Snapshot, LiveError> {
            let mut snapshot = Snapshot::default();
            snapshot.values.insert("page".into(), json!(page));
            snapshot
                .values
                .insert("count".into(), json!(self.rows.len()));
            snapshot.lists.insert("detected".into(), self.rows.clone());
            snapshot.watch = self.watch.clone();
            Ok(snapshot)
        }

        fn invoke(&mut self, call: &Invoke) -> Result<Done, LiveError> {
            if call.action != "copy-id" {
                return Err(LiveError::new(LiveCode::ActionUnknown, "no such action"));
            }
            match call.row.as_deref() {
                None => Ok(Done::default()),
                Some(id) if self.rows.iter().any(|row| row.id == id) => Ok(Done {
                    notice: Some(Text::key("t.copied", "ID copied")),
                    copy: Some(id.to_string()),
                    ..Done::default()
                }),
                Some(_) => Err(LiveError::new(LiveCode::RowUnknown, "gone").with_key("t.gone")),
            }
        }
    }

    fn run_lines(handler: &mut Toy, lines: &[&str]) -> (Result<(), Fault>, Vec<Value>) {
        let mut input = lines.join("\n");
        input.push('\n');
        let mut out = Vec::new();
        let done = serve_live(input.as_bytes(), &mut out, "toy", "1.2.3", handler);
        let answers = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        (done, answers)
    }

    const HELLO: &str = r#"{"hyprnuxProvider":1,"id":0,"op":"hello","params":{"capabilities":["live@1"],"engine":"hyprnux-settings/0.9.0","protocols":[1]}}"#;

    #[test]
    fn hello_names_the_capability_and_the_two_ops() {
        let (done, answers) = run_lines(&mut Toy::new(), &[HELLO]);
        assert_eq!(done, Ok(()));
        assert_eq!(
            answers[0],
            json!({"id": 0, "result": {
                "protocol": 1, "name": "toy", "version": "1.2.3", "formats": [],
                "ops": ["snapshot", "invoke"], "capabilities": ["live@1"],
                "preservesComments": false
            }})
        );
    }

    #[test]
    fn a_snapshot_gives_values_rows_and_folders() {
        let snapshot = r#"{"hyprnuxProvider":1,"id":1,"op":"snapshot","params":{"language":"fr","page":"droplets"}}"#;
        let (done, answers) = run_lines(&mut Toy::new(), &[snapshot]);
        assert_eq!(done, Ok(()));
        assert_eq!(
            answers[0],
            json!({"id": 1, "result": {
                "values": {"count": 1, "page": "droplets"},
                "lists": {"detected": {"rows": [{
                    "id": "nvidia-open",
                    "title": {"key": "t.nvidia", "fallback": "NVIDIA open driver"},
                    "fields": {"family": "gpu"},
                    "actions": {"copy-id": true}
                }]}},
                "watch": ["/var/lib/toy"]
            }})
        );
    }

    #[test]
    fn an_invoke_answers_ok_with_a_notice_and_a_copy() {
        let by_row = r#"{"hyprnuxProvider":1,"id":2,"op":"invoke","params":{"action":"copy-id","args":{},"language":"en","list":"detected","row":"nvidia-open"}}"#;
        let bare = r#"{"hyprnuxProvider":1,"id":3,"op":"invoke","params":{"action":"copy-id","args":{},"language":"en"}}"#;
        let (done, answers) = run_lines(&mut Toy::new(), &[by_row, bare]);
        assert_eq!(done, Ok(()));
        assert_eq!(
            answers[0],
            json!({"id": 2, "result": {
                "ok": true,
                "notice": {"key": "t.copied", "fallback": "ID copied"},
                "effects": [{"copy": {"text": "nvidia-open"}}]
            }})
        );
        assert_eq!(answers[1], json!({"id": 3, "result": {"ok": true}}));
    }

    #[test]
    fn what_it_cannot_do_gets_the_standard_codes() {
        let lines = [
            r#"{"hyprnuxProvider":1,"id":0,"op":"invoke","params":{"action":"explode"}}"#,
            r#"{"hyprnuxProvider":1,"id":1,"op":"invoke","params":{"action":"copy-id","row":"gone"}}"#,
            r#"{"hyprnuxProvider":1,"id":2,"op":"invoke","params":{}}"#,
            r#"{"hyprnuxProvider":1,"id":3,"op":"invoke","params":{"action":"copy-id","args":[]}}"#,
            r#"{"hyprnuxProvider":1,"id":4,"op":"get","params":{}}"#,
            r#"{"hyprnuxProvider":2,"id":5,"op":"hello","params":{}}"#,
        ];
        let (done, answers) = run_lines(&mut Toy::new(), &lines);
        assert_eq!(done, Ok(()));
        let codes: Vec<_> = answers.iter().map(|a| a["error"]["code"].clone()).collect();
        assert_eq!(
            codes,
            [
                json!("action.unknown"),
                json!("row.unknown"),
                json!("action.unknown"),
                json!("internal"),
                json!("op.unsupported"),
                json!("protocol.unsupported"),
            ]
        );
        assert_eq!(answers[1]["error"]["key"], json!("t.gone"));
    }

    /// A provider that keeps the calls it is given.
    #[derive(Default)]
    struct Recorder {
        calls: Vec<Invoke>,
    }

    impl LiveHandler for Recorder {
        fn snapshot(&mut self, _: &str, _: &str) -> Result<Snapshot, LiveError> {
            Ok(Snapshot::default())
        }

        fn invoke(&mut self, call: &Invoke) -> Result<Done, LiveError> {
            self.calls.push(call.clone());
            Ok(Done::default())
        }
    }

    fn serve_recorder(lines: &[&str]) -> (Recorder, Vec<Value>) {
        let mut recorder = Recorder::default();
        let mut input = lines.join("\n");
        input.push('\n');
        let mut out = Vec::new();
        serve_live(input.as_bytes(), &mut out, "rec", "1.0.0", &mut recorder).unwrap();
        let answers = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        (recorder, answers)
    }

    #[test]
    fn an_invoke_carries_the_with_of_the_page_that_uses_the_provider() {
        let lines = [
            r#"{"hyprnuxProvider":1,"id":1,"op":"invoke","params":{"action":"apply","args":{},"language":"en","with":{"entry":"demo","mode":"fast"}}}"#,
            r#"{"hyprnuxProvider":1,"id":2,"op":"invoke","params":{"action":"apply","args":{},"language":"en","with":{}}}"#,
            r#"{"hyprnuxProvider":1,"id":3,"op":"invoke","params":{"action":"apply","args":{},"language":"en"}}"#,
        ];
        let (recorder, answers) = serve_recorder(&lines);
        assert!(answers.iter().all(|a| a["result"] == json!({"ok": true})));
        let with: Vec<_> = recorder.calls.iter().map(|c| c.with.clone()).collect();
        let demo = BTreeMap::from([
            ("entry".to_string(), "demo".to_string()),
            ("mode".to_string(), "fast".to_string()),
        ]);
        assert_eq!(with, [Some(demo), Some(BTreeMap::new()), None]);
    }

    #[test]
    fn a_malformed_with_is_an_invalid_request() {
        let lines = [
            r#"{"hyprnuxProvider":1,"id":1,"op":"invoke","params":{"action":"apply","with":{"entry":1}}}"#,
            r#"{"hyprnuxProvider":1,"id":2,"op":"invoke","params":{"action":"apply","with":{"entry":null}}}"#,
            r#"{"hyprnuxProvider":1,"id":3,"op":"invoke","params":{"action":"apply","with":["demo"]}}"#,
            r#"{"hyprnuxProvider":1,"id":4,"op":"invoke","params":{"action":"apply","with":"demo"}}"#,
            r#"{"hyprnuxProvider":1,"id":5,"op":"invoke","params":{"action":"apply","with":null}}"#,
        ];
        let (recorder, answers) = serve_recorder(&lines);
        assert!(recorder.calls.is_empty(), "no handler sees a bad request");
        for answer in &answers {
            assert_eq!(answer["error"]["code"], json!("internal"));
        }
    }

    #[test]
    fn a_line_without_an_id_ends_the_loop() {
        let (done, answers) = run_lines(&mut Toy::new(), &[r#"{"op":"hello"}"#]);
        assert!(matches!(done, Err(Fault::Shape(_))));
        assert!(answers.is_empty());
    }

    #[test]
    fn a_snapshot_outside_the_bounds_is_never_written() {
        let mut toy = Toy::new();
        let snapshot =
            r#"{"hyprnuxProvider":1,"id":1,"op":"snapshot","params":{"language":"en","page":"p"}}"#;
        let mut twice = toy.rows[0].clone();
        twice.title = Text::literal("again");
        toy.rows.push(twice);
        let (_, answers) = run_lines(&mut toy, &[snapshot]);
        assert_eq!(answers[0]["error"]["code"], json!("internal"));

        let mut toy = Toy::new();
        toy.watch = vec!["relative/folder".into()];
        let (_, answers) = run_lines(&mut toy, &[snapshot]);
        assert_eq!(answers[0]["error"]["code"], json!("internal"));

        let mut big = Snapshot::default();
        big.values
            .insert("long".into(), json!("x".repeat(MAX_VALUE_STRING + 1)));
        assert!(big.to_result().is_err());
        let mut many = Snapshot::default();
        for n in 0..=MAX_VALUES {
            many.values.insert(format!("k{n}"), json!(n));
        }
        assert!(many.to_result().is_err());
        let mut nested = Snapshot::default();
        nested.values.insert("k".into(), json!([1]));
        assert!(nested.to_result().is_err());
    }

    #[test]
    fn row_states_texts_and_the_copy_bound_are_written_as_the_spec_says() {
        let mut row = Row::new("a", Text::literal("Intel media"));
        row.state = RowState::Disabled(Text::key("t.applied", "Applied").with_arg("n", "2"));
        row.actions
            .insert("install".into(), Offer::Disabled(Text::literal("No")));
        row.toggle = Some(true);
        row.icon = Some("shield".into());
        row.group = Some("g".into());
        assert_eq!(
            row.to_value().unwrap(),
            json!({
                "id": "a", "title": "Intel media", "group": "g", "toggle": true, "icon": "shield",
                "state": {"disabled": {"key": "t.applied", "args": {"n": "2"}, "fallback": "Applied"}},
                "actions": {"install": {"disabled": "No"}}
            })
        );
        row.state = RowState::Busy;
        assert_eq!(row.to_value().unwrap()["state"], json!("busy"));
        let copy = Done {
            copy: Some("é".repeat(MAX_COPY_CHARS)),
            ..Done::default()
        };
        assert!(copy.to_result().is_ok());
        let copy = Done {
            copy: Some("é".repeat(MAX_COPY_CHARS + 1)),
            ..Done::default()
        };
        assert!(copy.to_result().is_err());
    }

    #[test]
    fn nothing_asked_writes_no_effects() {
        assert_eq!(Done::default().to_result().unwrap(), json!({"ok": true}));
        let snapshot = Snapshot::default().to_result().unwrap();
        assert!(!snapshot.contains_key("effects"));
    }

    #[test]
    fn a_done_asks_for_the_pages_to_be_read_again() {
        let reload = Done {
            reload_pages: true,
            ..Done::default()
        };
        assert_eq!(
            reload.to_result().unwrap(),
            json!({"ok": true, "effects": [{"reload": "pages"}]})
        );
        let both = Done {
            notice: Some(Text::key("t.installed", "Installed")),
            copy: Some("nvidia-open".into()),
            reload_pages: true,
        };
        assert_eq!(
            both.to_result().unwrap(),
            json!({
                "ok": true,
                "notice": {"key": "t.installed", "fallback": "Installed"},
                "effects": [{"copy": {"text": "nvidia-open"}}, {"reload": "pages"}]
            })
        );
    }

    #[test]
    fn a_snapshot_asks_for_the_pages_to_be_read_again() {
        let snapshot = Snapshot {
            watch: vec!["/var/lib/toy".into()],
            reload_pages: true,
            ..Snapshot::default()
        };
        assert_eq!(
            Value::Object(snapshot.to_result().unwrap()),
            json!({
                "values": {},
                "lists": {},
                "watch": ["/var/lib/toy"],
                "effects": [{"reload": "pages"}]
            })
        );
    }
}
