//! The messages (spec 8.4.3, 8.4.4): Settings' requests, the provider's
//! answers, the handshake and each operation's result.
//!
//! Every object is built with its keys in sorted order, so a message's line
//! is the same bytes whatever `serde_json`'s map keeps (the spec's examples
//! are written that way).

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::{decode_bytes, encode_bytes, ErrorCode, Fault, WireError, MAX_KEY, PROTOCOL};
use crate::{MAX_FILE, PROTOCOL_FIELD};

/// Whether `key` is a key (spec 8.1): 1 to [`MAX_KEY`] bytes, no control
/// character (U+0000 to U+001F, U+007F).
pub fn check_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= MAX_KEY && !key.chars().any(|c| c <= '\u{1f}' || c == '\u{7f}')
}

/// Whether `id` is a format id (spec 2.3): a lowercase letter, then 1 to
/// 31 lowercase letters, digits and `-`.
pub fn check_format(id: &str) -> bool {
    let mut chars = id.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && (2..=32).contains(&id.len())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// An operation of version 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Op {
    /// The handshake, always first.
    Hello,
    /// Whether the provider rewrites this content without losing any.
    Accepts,
    /// The values of some keys.
    Get,
    /// Every key the content holds.
    List,
    /// The content with some edits made.
    Apply,
    /// The values a key may take (optional): only sent to a
    /// provider that names it in `hello`'s `ops`.
    Choices,
}

impl Op {
    /// Every operation, in the spec's order.
    pub const ALL: [Op; 6] = [
        Self::Hello,
        Self::Accepts,
        Self::Get,
        Self::List,
        Self::Apply,
        Self::Choices,
    ];

    /// The operations a provider must name in `hello`'s `ops`.
    pub const REQUIRED: [Op; 3] = [Self::Accepts, Self::Get, Self::Apply];

    /// The operation as it is written on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hello => "hello",
            Self::Accepts => "accepts",
            Self::Get => "get",
            Self::List => "list",
            Self::Apply => "apply",
            Self::Choices => "choices",
        }
    }

    /// The operation written `text` on the wire, if it is one of version
    /// 1's.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|op| op.as_str() == text)
    }
}

impl std::fmt::Display for Op {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One edit of an `apply` (spec 8.1): a key set to a value, or removed.
#[derive(Debug, Clone, PartialEq)]
pub enum Edit {
    /// `{"key", "value"}`.
    Set {
        /// The key set.
        key: String,
        /// Its new value.
        value: Value,
    },
    /// `{"key", "delete": true}`.
    Delete {
        /// The key removed.
        key: String,
    },
}

impl Edit {
    /// The key the edit is about.
    pub fn key(&self) -> &str {
        match self {
            Self::Set { key, .. } | Self::Delete { key } => key,
        }
    }

    /// The edit as it is written on the wire.
    pub fn to_value(&self) -> Value {
        let mut edit = Map::new();
        match self {
            Self::Set { key, value } => {
                edit.insert("key".into(), Value::from(key.as_str()));
                edit.insert("value".into(), value.clone());
            }
            Self::Delete { key } => {
                edit.insert("delete".into(), Value::Bool(true));
                edit.insert("key".into(), Value::from(key.as_str()));
            }
        }
        Value::Object(edit)
    }

    /// Reads one edit: exactly `key` and `value`, or `key` and `delete`
    /// `true` (the schema's two shapes).
    pub fn from_value(value: &Value) -> Result<Self, Fault> {
        let Value::Object(edit) = value else {
            return Err(Fault::Shape("an edit is not an object".into()));
        };
        let key = match edit.get("key") {
            Some(Value::String(key)) if check_key(key) => key.clone(),
            _ => return Err(Fault::Shape("an edit's \"key\" is not a key".into())),
        };
        match (edit.get("value"), edit.get("delete"), edit.len()) {
            (Some(value), None, 2) => Ok(Self::Set {
                key,
                value: value.clone(),
            }),
            (None, Some(Value::Bool(true)), 2) => Ok(Self::Delete { key }),
            _ => Err(Fault::Shape(format!(
                "edit of {key:?}: neither {{key, value}} nor {{key, delete: true}}"
            ))),
        }
    }
}

/// What Settings asks, before it is given an id.
#[derive(Debug, Clone, Copy)]
pub enum Call<'a> {
    /// The handshake: `engine` is `hyprnux-settings/<version>`.
    Hello {
        /// `hyprnux-settings/<version>`.
        engine: &'a str,
    },
    /// Whether `bytes` can be rewritten.
    Accepts {
        /// The format id.
        format: &'a str,
        /// The page's `configSchema`, `{}` when it has none.
        options: &'a Value,
        /// The file, `None` when it does not exist.
        bytes: Option<&'a [u8]>,
    },
    /// The values of `keys`.
    Get {
        /// The format id.
        format: &'a str,
        /// The page's `configSchema`.
        options: &'a Value,
        /// The file.
        bytes: Option<&'a [u8]>,
        /// The keys asked for.
        keys: &'a [String],
        /// The folder holding the page's file, as `choices` sends it (a
        /// provider has no `HOME`): what its `defaults` may read besides
        /// the file. Optional: left out when Settings knows none.
        config_dir: Option<&'a str>,
    },
    /// Every key.
    List {
        /// The format id.
        format: &'a str,
        /// The page's `configSchema`.
        options: &'a Value,
        /// The file.
        bytes: Option<&'a [u8]>,
    },
    /// `bytes` with `edits` made.
    Apply {
        /// The format id.
        format: &'a str,
        /// The page's `configSchema`.
        options: &'a Value,
        /// The file.
        bytes: Option<&'a [u8]>,
        /// The edits, in order.
        edits: &'a [Edit],
    },
    /// The values `key` may take.
    Choices {
        /// The format id.
        format: &'a str,
        /// The page's `configSchema`.
        options: &'a Value,
        /// The file.
        bytes: Option<&'a [u8]>,
        /// The key whose choices are asked.
        key: &'a str,
        /// The folder holding the page's file (a provider has no `HOME`).
        config_dir: &'a str,
    },
}

impl Call<'_> {
    /// The call's operation.
    pub fn op(&self) -> Op {
        match self {
            Self::Hello { .. } => Op::Hello,
            Self::Accepts { .. } => Op::Accepts,
            Self::Get { .. } => Op::Get,
            Self::List { .. } => Op::List,
            Self::Apply { .. } => Op::Apply,
            Self::Choices { .. } => Op::Choices,
        }
    }

    /// The request's line, as the call with id `id`. Refused: a file over
    /// [`MAX_FILE`] bytes (never sent, spec 8.4.3), a key that is not one,
    /// an `apply` without edits.
    pub fn request(&self, id: u64) -> Result<Value, Fault> {
        let mut params = Map::new();
        /// The fields every operation but `hello` has.
        fn file(
            params: &mut Map<String, Value>,
            format: &str,
            options: &Value,
            bytes: Option<&[u8]>,
        ) -> Result<(), Fault> {
            if bytes.is_some_and(|bytes| bytes.len() > MAX_FILE) {
                return Err(Fault::Bytes(format!("over {MAX_FILE} bytes, never sent")));
            }
            params.insert("bytes".into(), encode_bytes(bytes));
            params.insert("format".into(), Value::from(format));
            params.insert("options".into(), options.clone());
            Ok(())
        }
        match *self {
            Self::Hello { engine } => {
                params.insert("engine".into(), Value::from(engine));
                params.insert("protocols".into(), Value::from(vec![PROTOCOL]));
            }
            Self::Accepts {
                format,
                options,
                bytes,
            }
            | Self::List {
                format,
                options,
                bytes,
            } => file(&mut params, format, options, bytes)?,
            Self::Get {
                format,
                options,
                bytes,
                keys,
                config_dir,
            } => {
                file(&mut params, format, options, bytes)?;
                if let Some(key) = keys.iter().find(|key| !check_key(key)) {
                    return Err(Fault::Shape(format!("{key:?} is not a key")));
                }
                if let Some(config_dir) = config_dir {
                    params.insert("configDir".into(), Value::from(config_dir));
                }
                params.insert("keys".into(), Value::from(keys.to_vec()));
            }
            Self::Apply {
                format,
                options,
                bytes,
                edits,
            } => {
                file(&mut params, format, options, bytes)?;
                if edits.is_empty() {
                    return Err(Fault::Shape("an apply without edits".into()));
                }
                if let Some(edit) = edits.iter().find(|edit| !check_key(edit.key())) {
                    return Err(Fault::Shape(format!("{:?} is not a key", edit.key())));
                }
                params.insert(
                    "edits".into(),
                    Value::Array(edits.iter().map(Edit::to_value).collect()),
                );
            }
            Self::Choices {
                format,
                options,
                bytes,
                key,
                config_dir,
            } => {
                file(&mut params, format, options, bytes)?;
                if !check_key(key) {
                    return Err(Fault::Shape(format!("{key:?} is not a key")));
                }
                params.insert("configDir".into(), Value::from(config_dir));
                params.insert("key".into(), Value::from(key));
            }
        }
        // Sorted: hyprnuxProvider, id, op, params.
        let mut request = Map::new();
        request.insert(PROTOCOL_FIELD.into(), Value::from(PROTOCOL));
        request.insert("id".into(), Value::from(id));
        request.insert("op".into(), Value::from(self.op().as_str()));
        request.insert("params".into(), Value::Object(params));
        Ok(Value::Object(request))
    }
}

/// A request as a provider reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// Its id, which the answer repeats.
    pub id: u64,
    /// Its operation.
    pub op: Op,
    /// Its `params` object.
    pub params: Map<String, Value>,
}

/// What a provider reads on a line.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    /// A request of version 1.
    Request(Request),
    /// A request it must answer with an error: an unknown `op`
    /// ([`ErrorCode::OpUnsupported`]), another protocol
    /// ([`ErrorCode::ProtocolUnsupported`]).
    Refused {
        /// The request's id.
        id: u64,
        /// The error to answer.
        error: WireError,
    },
}

impl Incoming {
    /// Reads a request line. Without an integer `id` there is nothing to
    /// answer: a fault.
    pub fn parse(line: &Value) -> Result<Self, Fault> {
        let Value::Object(request) = line else {
            return Err(Fault::NotObject);
        };
        let id = request
            .get("id")
            .and_then(Value::as_u64)
            .ok_or_else(|| Fault::Shape("a request without an integer \"id\"".into()))?;
        let refused = |code, message: String| {
            Ok(Self::Refused {
                id,
                error: WireError::new(code, message),
            })
        };
        if request.get(PROTOCOL_FIELD) != Some(&Value::from(PROTOCOL)) {
            return refused(
                ErrorCode::ProtocolUnsupported,
                format!("\"{PROTOCOL_FIELD}\" is not {PROTOCOL}"),
            );
        }
        let Some(Value::String(op)) = request.get("op") else {
            return Err(Fault::Shape("a request without a string \"op\"".into()));
        };
        let Some(op) = Op::parse(op) else {
            return refused(ErrorCode::OpUnsupported, format!("no op {op:?}"));
        };
        let Some(Value::Object(params)) = request.get("params") else {
            return Err(Fault::Shape("a request without a \"params\" object".into()));
        };
        Ok(Self::Request(Request {
            id,
            op,
            params: params.clone(),
        }))
    }
}

impl Request {
    /// `params.format`, a format id.
    pub fn format(&self) -> Result<&str, Fault> {
        match self.params.get("format") {
            Some(Value::String(format)) if check_format(format) => Ok(format),
            _ => Err(Fault::Shape("\"params.format\" is not a format id".into())),
        }
    }

    /// `params.options`, an object.
    pub fn options(&self) -> Result<&Value, Fault> {
        match self.params.get("options") {
            Some(options @ Value::Object(_)) => Ok(options),
            _ => Err(Fault::Shape("\"params.options\" is not an object".into())),
        }
    }

    /// `params.bytes`, `None` for a file that does not exist.
    pub fn bytes(&self) -> Result<Option<Vec<u8>>, Fault> {
        let value = self
            .params
            .get("bytes")
            .ok_or_else(|| Fault::Shape("\"params.bytes\" is missing".into()))?;
        decode_bytes(value)
    }

    /// `params.keys`, each a key.
    pub fn keys(&self) -> Result<Vec<String>, Fault> {
        keys_of(self.params.get("keys"), "params.keys")
    }

    /// `params.edits`, at least one.
    pub fn edits(&self) -> Result<Vec<Edit>, Fault> {
        let Some(Value::Array(edits)) = self.params.get("edits") else {
            return Err(Fault::Shape("\"params.edits\" is not an array".into()));
        };
        if edits.is_empty() {
            return Err(Fault::Shape("\"params.edits\" is empty".into()));
        }
        edits.iter().map(Edit::from_value).collect()
    }

    /// `params.key`, a key (`choices`).
    pub fn key(&self) -> Result<&str, Fault> {
        match self.params.get("key") {
            Some(Value::String(key)) if check_key(key) => Ok(key),
            _ => Err(Fault::Shape("\"params.key\" is not a key".into())),
        }
    }

    /// `params.configDir`, the folder holding the page's file (`choices`).
    pub fn config_dir(&self) -> Result<&str, Fault> {
        match self.params.get("configDir") {
            Some(Value::String(dir)) => Ok(dir),
            _ => Err(Fault::Shape("\"params.configDir\" is not a string".into())),
        }
    }

    /// `params.configDir` where it is optional (`get`): `None` when left
    /// out.
    pub fn config_dir_if_any(&self) -> Result<Option<&str>, Fault> {
        match self.params.get("configDir") {
            None => Ok(None),
            Some(_) => self.config_dir().map(Some),
        }
    }
}

/// An answer, as Settings reads it.
#[derive(Debug, Clone, PartialEq)]
pub enum Response {
    /// `{"id", "result": {…}}`.
    Result {
        /// The request's id.
        id: u64,
        /// The result object, its unknown fields kept for the caller to
        /// ignore.
        result: Map<String, Value>,
    },
    /// `{"id", "error": {…}}`.
    Error {
        /// The request's id.
        id: u64,
        /// The error.
        error: WireError,
    },
}

impl Response {
    /// Reads an answer line: an integer `id` and exactly one of a `result`
    /// object and an `error` object. Other fields are ignored.
    pub fn parse(line: &Value) -> Result<Self, Fault> {
        let Value::Object(answer) = line else {
            return Err(Fault::NotObject);
        };
        let id = answer
            .get("id")
            .and_then(Value::as_u64)
            .ok_or_else(|| Fault::Shape("an answer without an integer \"id\"".into()))?;
        match (answer.get("result"), answer.get("error")) {
            (Some(Value::Object(result)), None) => Ok(Self::Result {
                id,
                result: result.clone(),
            }),
            (None, Some(error)) => Ok(Self::Error {
                id,
                error: WireError::from_value(error)?,
            }),
            (Some(_), None) => Err(Fault::Shape("\"result\" is not an object".into())),
            (Some(_), Some(_)) => Err(Fault::Shape("both \"result\" and \"error\"".into())),
            (None, None) => Err(Fault::Shape("neither \"result\" nor \"error\"".into())),
        }
    }

    /// The answer's id.
    pub fn id(&self) -> u64 {
        match self {
            Self::Result { id, .. } | Self::Error { id, .. } => *id,
        }
    }

    /// The answer's line.
    pub fn to_value(&self) -> Value {
        let mut answer = Map::new();
        match self {
            Self::Result { id, result } => {
                answer.insert("id".into(), Value::from(*id));
                answer.insert("result".into(), Value::Object(result.clone()));
            }
            Self::Error { id, error } => {
                answer.insert("error".into(), error.to_value());
                answer.insert("id".into(), Value::from(*id));
            }
        }
        Value::Object(answer)
    }
}

/// `hello`'s result: what the provider is and does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hello {
    /// The protocol it speaks.
    pub protocol: u64,
    /// Its name, for the log.
    pub name: String,
    /// Its version, for the log.
    pub version: String,
    /// The format ids it writes.
    pub formats: Vec<String>,
    /// The operations it does. One a later protocol adds is left out.
    pub ops: Vec<Op>,
    /// Whether it keeps the comments of the files it rewrites.
    pub preserves_comments: bool,
}

/// Why Settings refuses a provider after its `hello` (spec 8.4.4): the
/// page's file is then shown read-only, with a note.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HelloRefusal {
    /// It speaks another protocol.
    #[error("it speaks protocol {0}, not {PROTOCOL}")]
    Protocol(u64),
    /// It does not write the declared format.
    #[error("it does not write the format {0:?}")]
    Format(String),
    /// It lacks a required operation.
    #[error("it does not do {0}")]
    Op(Op),
}

impl Hello {
    /// Reads `hello`'s result. Unknown fields are ignored; so is an `ops`
    /// entry version 1 does not know.
    pub fn from_result(result: &Map<String, Value>) -> Result<Self, Fault> {
        let string = |field: &str| match result.get(field) {
            Some(Value::String(text)) => Ok(text.clone()),
            _ => Err(Fault::Shape(format!("hello's \"{field}\" is not a string"))),
        };
        let protocol = result
            .get("protocol")
            .and_then(Value::as_u64)
            .ok_or_else(|| Fault::Shape("hello's \"protocol\" is not an integer".into()))?;
        let strings = |field: &str| match result.get(field) {
            Some(Value::Array(items)) => items
                .iter()
                .map(|item| match item {
                    Value::String(text) => Ok(text.clone()),
                    _ => Err(Fault::Shape(format!(
                        "hello's \"{field}\" holds a non-string"
                    ))),
                })
                .collect::<Result<Vec<_>, _>>(),
            _ => Err(Fault::Shape(format!("hello's \"{field}\" is not an array"))),
        };
        let preserves_comments = match result.get("preservesComments") {
            Some(Value::Bool(preserves)) => *preserves,
            _ => {
                return Err(Fault::Shape(
                    "hello's \"preservesComments\" is not a boolean".into(),
                ))
            }
        };
        Ok(Self {
            protocol,
            name: string("name")?,
            version: string("version")?,
            formats: strings("formats")?,
            ops: strings("ops")?
                .iter()
                .filter_map(|op| Op::parse(op))
                .collect(),
            preserves_comments,
        })
    }

    /// Whether Settings uses this provider for `format`: protocol
    /// [`PROTOCOL`], `format` among its formats, and every operation of
    /// [`Op::REQUIRED`].
    pub fn check(&self, format: &str) -> Result<(), HelloRefusal> {
        if self.protocol != u64::from(PROTOCOL) {
            return Err(HelloRefusal::Protocol(self.protocol));
        }
        if !self.formats.iter().any(|f| f == format) {
            return Err(HelloRefusal::Format(format.to_string()));
        }
        match Op::REQUIRED.into_iter().find(|op| !self.ops.contains(op)) {
            Some(op) => Err(HelloRefusal::Op(op)),
            None => Ok(()),
        }
    }

    /// The result object a provider answers `hello` with.
    pub fn to_result(&self) -> Map<String, Value> {
        let mut result = Map::new();
        result.insert("formats".into(), Value::from(self.formats.clone()));
        result.insert("name".into(), Value::from(self.name.as_str()));
        result.insert(
            "ops".into(),
            Value::from(self.ops.iter().map(|op| op.as_str()).collect::<Vec<_>>()),
        );
        result.insert(
            "preservesComments".into(),
            Value::Bool(self.preserves_comments),
        );
        result.insert("protocol".into(), Value::from(self.protocol));
        result.insert("version".into(), Value::from(self.version.as_str()));
        result
    }
}

/// `accepts`' result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Accepted {
    /// Whether the provider rewrites the content without losing any.
    pub ok: bool,
    /// Why not, for the log.
    pub reason: Option<String>,
}

impl Accepted {
    /// Reads `accepts`' result: `ok` a boolean, `reason` a string or
    /// absent.
    pub fn from_result(result: &Map<String, Value>) -> Result<Self, Fault> {
        let Some(Value::Bool(ok)) = result.get("ok") else {
            return Err(Fault::Shape("accepts' \"ok\" is not a boolean".into()));
        };
        let reason = match result.get("reason") {
            None | Some(Value::Null) => None,
            Some(Value::String(reason)) => Some(reason.clone()),
            Some(_) => return Err(Fault::Shape("accepts' \"reason\" is not a string".into())),
        };
        Ok(Self { ok: *ok, reason })
    }

    /// The result object a provider answers `accepts` with.
    pub fn to_result(&self) -> Map<String, Value> {
        let mut result = Map::new();
        result.insert("ok".into(), Value::Bool(self.ok));
        if let Some(reason) = &self.reason {
            result.insert("reason".into(), Value::from(reason.as_str()));
        }
        result
    }
}

/// Reads `get`'s result for `keys`: every key asked for present, `null`
/// for an absent one (read as `None`). A key not asked for is left out.
pub fn values_from_result(
    result: &Map<String, Value>,
    keys: &[String],
) -> Result<BTreeMap<String, Option<Value>>, Fault> {
    let Some(Value::Object(values)) = result.get("values") else {
        return Err(Fault::Shape("get's \"values\" is not an object".into()));
    };
    keys.iter()
        .map(|key| match values.get(key) {
            Some(Value::Null) => Ok((key.clone(), None)),
            Some(value) => Ok((key.clone(), Some(value.clone()))),
            None => Err(Fault::Shape(format!("get's \"values\" lacks {key:?}"))),
        })
        .collect()
}

/// The result object a provider answers `get` with.
pub fn values_to_result(values: &BTreeMap<String, Option<Value>>) -> Map<String, Value> {
    let values = values
        .iter()
        .map(|(key, value)| (key.clone(), value.clone().unwrap_or(Value::Null)))
        .collect();
    let mut result = Map::new();
    result.insert("values".into(), Value::Object(values));
    result
}

/// Reads `get`'s optional `defaults` for `keys`: the value each
/// key takes once its line is removed. Absent: none. A key not asked for,
/// or `null`, is left out.
pub fn defaults_from_result(
    result: &Map<String, Value>,
    keys: &[String],
) -> Result<BTreeMap<String, Value>, Fault> {
    match result.get("defaults") {
        None => Ok(BTreeMap::new()),
        Some(Value::Object(defaults)) => Ok(keys
            .iter()
            .filter_map(|key| match defaults.get(key) {
                None | Some(Value::Null) => None,
                Some(value) => Some((key.clone(), value.clone())),
            })
            .collect()),
        Some(_) => Err(Fault::Shape("get's \"defaults\" is not an object".into())),
    }
}

/// One value a key may take (`choices`' result).
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    /// The value written: a string, a number or a boolean.
    pub value: Value,
    /// Its name, when it has one.
    pub label: Option<String>,
    /// Its name per language tag (`fr`, `pt-BR`).
    pub labels: BTreeMap<String, String>,
    /// Where it comes from (`shipped`, `system`, `user`…), for the log.
    pub level: Option<String>,
}

impl Choice {
    /// Reads one choice: `value` a string, a number or a boolean; `label`
    /// and `level` strings, `labels` an object of strings, each optional.
    /// Unknown fields are ignored.
    pub fn from_value(value: &Value) -> Result<Self, Fault> {
        let Value::Object(choice) = value else {
            return Err(Fault::Shape("a choice is not an object".into()));
        };
        let value = match choice.get("value") {
            Some(value @ (Value::String(_) | Value::Number(_) | Value::Bool(_))) => value.clone(),
            _ => {
                return Err(Fault::Shape(
                    "a choice's \"value\" is not a string, a number or a boolean".into(),
                ))
            }
        };
        let text = |field: &str| match choice.get(field) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.clone())),
            Some(_) => Err(Fault::Shape(format!(
                "a choice's \"{field}\" is not a string"
            ))),
        };
        let labels = match choice.get("labels") {
            None | Some(Value::Null) => BTreeMap::new(),
            Some(Value::Object(labels)) => labels
                .iter()
                .map(|(tag, label)| match label {
                    Value::String(label) => Ok((tag.clone(), label.clone())),
                    _ => Err(Fault::Shape(format!(
                        "a choice's \"labels\" holds {label} for {tag:?}, not a string"
                    ))),
                })
                .collect::<Result<_, _>>()?,
            Some(_) => {
                return Err(Fault::Shape(
                    "a choice's \"labels\" is not an object".into(),
                ))
            }
        };
        Ok(Self {
            value,
            label: text("label")?,
            labels,
            level: text("level")?,
        })
    }

    /// The choice as it is written on the wire.
    pub fn to_value(&self) -> Value {
        let mut choice = Map::new();
        if let Some(label) = &self.label {
            choice.insert("label".into(), Value::from(label.as_str()));
        }
        if !self.labels.is_empty() {
            let labels = self
                .labels
                .iter()
                .map(|(tag, label)| (tag.clone(), Value::from(label.as_str())))
                .collect();
            choice.insert("labels".into(), Value::Object(labels));
        }
        if let Some(level) = &self.level {
            choice.insert("level".into(), Value::from(level.as_str()));
        }
        choice.insert("value".into(), self.value.clone());
        Value::Object(choice)
    }
}

/// Reads `choices`' result: `choices`, each a [`Choice`], each value once.
pub fn choices_from_result(result: &Map<String, Value>) -> Result<Vec<Choice>, Fault> {
    let Some(Value::Array(items)) = result.get("choices") else {
        return Err(Fault::Shape("choices' \"choices\" is not an array".into()));
    };
    let choices = items
        .iter()
        .map(Choice::from_value)
        .collect::<Result<Vec<_>, _>>()?;
    for (at, choice) in choices.iter().enumerate() {
        if choices[..at].iter().any(|seen| seen.value == choice.value) {
            return Err(Fault::Shape(format!(
                "choices' \"choices\" names {} twice",
                choice.value
            )));
        }
    }
    Ok(choices)
}

/// The result object a provider answers `choices` with.
pub fn choices_to_result(choices: &[Choice]) -> Map<String, Value> {
    let mut result = Map::new();
    result.insert(
        "choices".into(),
        Value::Array(choices.iter().map(Choice::to_value).collect()),
    );
    result
}

/// Reads `list`'s result: `keys`, each a key, each once.
pub fn keys_from_result(result: &Map<String, Value>) -> Result<Vec<String>, Fault> {
    let keys = keys_of(result.get("keys"), "keys")?;
    let mut seen = std::collections::BTreeSet::new();
    if let Some(key) = keys.iter().find(|key| !seen.insert(key.as_str())) {
        return Err(Fault::Shape(format!("list's \"keys\" names {key:?} twice")));
    }
    Ok(keys)
}

/// The result object a provider answers `list` with.
pub fn keys_to_result(keys: &[String]) -> Map<String, Value> {
    let mut result = Map::new();
    result.insert("keys".into(), Value::from(keys.to_vec()));
    result
}

/// Reads `apply`'s result: `bytes`, never `null`, at most [`MAX_FILE`].
pub fn bytes_from_result(result: &Map<String, Value>) -> Result<Vec<u8>, Fault> {
    match result.get("bytes") {
        Some(Value::Null) | None => Err(Fault::Shape(
            "apply's \"bytes\" is missing or null: an apply always gives content".into(),
        )),
        Some(value) => Ok(decode_bytes(value)?.unwrap_or_default()),
    }
}

/// The result object a provider answers `apply` with.
pub fn bytes_to_result(bytes: &[u8]) -> Map<String, Value> {
    let mut result = Map::new();
    result.insert("bytes".into(), encode_bytes(Some(bytes)));
    result
}

fn keys_of(value: Option<&Value>, field: &str) -> Result<Vec<String>, Fault> {
    let Some(Value::Array(keys)) = value else {
        return Err(Fault::Shape(format!("\"{field}\" is not an array")));
    };
    keys.iter()
        .map(|key| match key {
            Value::String(key) if check_key(key) => Ok(key.clone()),
            _ => Err(Fault::Shape(format!("\"{field}\" holds {key}, not a key"))),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keys_follow_spec_8_1() {
        assert!(check_key("a"));
        assert!(check_key("monitor.desc:Foo. Bar"));
        assert!(check_key(&"é".repeat(128)));
        assert!(!check_key(&"é".repeat(129)), "257 bytes");
        assert!(!check_key(""));
        for bad in ["a\nb", "a\tb", "a\u{7f}", "\u{0}"] {
            assert!(!check_key(bad), "{bad:?}");
        }
    }

    #[test]
    fn format_ids_follow_spec_2_3() {
        for good in ["myfmt", "ab", "key-file2", &"a".repeat(32)] {
            assert!(check_format(good), "{good}");
        }
        for bad in ["a", "1ab", "Ab", "a_b", &"a".repeat(33), ""] {
            assert!(!check_format(bad), "{bad}");
        }
    }

    #[test]
    fn an_edit_has_one_of_two_shapes() {
        for good in [
            json!({"key": "a", "value": null}),
            json!({"key": "a", "delete": true}),
        ] {
            assert_eq!(Edit::from_value(&good).unwrap().to_value(), good);
        }
        for bad in [
            json!({"key": "a"}),
            json!({"key": "a", "delete": false}),
            json!({"key": "a", "value": 1, "delete": true}),
            json!({"key": "a", "value": 1, "x": 1}),
            json!({"key": "", "value": 1}),
            json!(["a", 1]),
        ] {
            assert!(Edit::from_value(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_request_is_refused_before_it_is_sent() {
        let options = json!({});
        let big = vec![0u8; MAX_FILE + 1];
        let calls = [
            Call::Accepts {
                format: "myfmt",
                options: &options,
                bytes: Some(&big),
            },
            Call::Apply {
                format: "myfmt",
                options: &options,
                bytes: None,
                edits: &[],
            },
        ];
        for call in calls {
            assert!(call.request(1).is_err(), "{call:?}");
        }
        let bad_key = ["a\nb".to_string()];
        assert!(Call::Get {
            format: "myfmt",
            options: &options,
            bytes: None,
            keys: &bad_key,
            config_dir: None,
        }
        .request(1)
        .is_err());
    }

    #[test]
    fn hello_is_checked_against_the_declared_format() {
        let hello = |result: Value| {
            let Value::Object(result) = result else {
                unreachable!()
            };
            Hello::from_result(&result).unwrap()
        };
        let good = json!({"protocol": 1, "name": "n", "version": "1", "formats": ["myfmt"],
            "ops": ["accepts", "get", "list", "apply", "x-later"], "preservesComments": false,
            "x-vendor": 1});
        assert_eq!(hello(good.clone()).check("myfmt"), Ok(()));
        assert_eq!(
            hello(good.clone()).check("other"),
            Err(HelloRefusal::Format("other".into()))
        );
        let mut two = good.clone();
        two["protocol"] = json!(2);
        assert_eq!(hello(two).check("myfmt"), Err(HelloRefusal::Protocol(2)));
        let mut no_get = good;
        no_get["ops"] = json!(["accepts", "apply"]);
        assert_eq!(hello(no_get).check("myfmt"), Err(HelloRefusal::Op(Op::Get)));
    }

    fn object(value: Value) -> Map<String, Value> {
        let Value::Object(map) = value else {
            unreachable!()
        };
        map
    }

    #[test]
    fn choices_is_optional_and_carries_its_key_and_folder() {
        let hello = Hello::from_result(&object(json!({"protocol": 1, "name": "n",
            "version": "1", "formats": ["myfmt"], "ops": ["accepts", "get", "apply", "choices"],
            "preservesComments": false})))
        .unwrap();
        assert_eq!(hello.check("myfmt"), Ok(()));
        assert!(hello.ops.contains(&Op::Choices));
        assert!(!Op::REQUIRED.contains(&Op::Choices));
        let options = json!({});
        let request = Call::Choices {
            format: "myfmt",
            options: &options,
            bytes: None,
            key: "preset",
            config_dir: "/home/a/.config/hyprnux/camera",
        }
        .request(3)
        .unwrap();
        assert_eq!(
            request,
            json!({"hyprnuxProvider": 1, "id": 3, "op": "choices", "params": {
                "bytes": null, "configDir": "/home/a/.config/hyprnux/camera",
                "format": "myfmt", "key": "preset", "options": {}}})
        );
        let Incoming::Request(read) = Incoming::parse(&request).unwrap() else {
            panic!("refused")
        };
        assert_eq!(read.op, Op::Choices);
        assert_eq!(read.key().unwrap(), "preset");
        assert_eq!(read.config_dir().unwrap(), "/home/a/.config/hyprnux/camera");
    }

    /// `get` carries the page's folder as `choices` does, when
    /// Settings knows it; without it the request is as before.
    #[test]
    fn get_carries_the_folder_when_known() {
        let options = json!({});
        let keys = ["preset".to_string()];
        let get = |config_dir| {
            Call::Get {
                format: "myfmt",
                options: &options,
                bytes: None,
                keys: &keys,
                config_dir,
            }
            .request(2)
            .unwrap()
        };
        let with = get(Some("/home/a/.config/hyprnux/camera"));
        assert_eq!(
            with,
            json!({"hyprnuxProvider": 1, "id": 2, "op": "get", "params": {
                "bytes": null, "configDir": "/home/a/.config/hyprnux/camera",
                "format": "myfmt", "keys": ["preset"], "options": {}}})
        );
        let Incoming::Request(read) = Incoming::parse(&with).unwrap() else {
            panic!("refused")
        };
        assert_eq!(
            read.config_dir_if_any().unwrap(),
            Some("/home/a/.config/hyprnux/camera")
        );
        let without = get(None);
        assert_eq!(
            without,
            json!({"hyprnuxProvider": 1, "id": 2, "op": "get", "params": {
                "bytes": null, "format": "myfmt", "keys": ["preset"], "options": {}}})
        );
        let Incoming::Request(read) = Incoming::parse(&without).unwrap() else {
            panic!("refused")
        };
        assert_eq!(read.config_dir_if_any().unwrap(), None);
    }

    #[test]
    fn choices_are_read_strictly() {
        let read = choices_from_result(&object(json!({"choices": [
            {"value": "none"},
            {"value": "contrast-1.15", "label": "Contrast 1.15",
             "labels": {"fr": "Contraste 1,15"}, "level": "shipped", "x-more": 1}
        ]})))
        .unwrap();
        assert_eq!(read.len(), 2);
        assert_eq!(read[0].label, None);
        assert_eq!(read[1].labels["fr"], "Contraste 1,15");
        assert_eq!(read[1].level.as_deref(), Some("shipped"));
        assert_eq!(
            choices_from_result(&choices_to_result(&read)).unwrap(),
            read
        );
        for bad in [
            json!({}),
            json!({"choices": {}}),
            json!({"choices": [{"label": "a"}]}),
            json!({"choices": [{"value": null}]}),
            json!({"choices": [{"value": ["a"]}]}),
            json!({"choices": [{"value": "a", "label": 1}]}),
            json!({"choices": [{"value": "a", "labels": {"fr": 1}}]}),
            json!({"choices": [{"value": "a"}, {"value": "a"}]}),
        ] {
            assert!(choices_from_result(&object(bad.clone())).is_err(), "{bad}");
        }
    }

    #[test]
    fn get_s_defaults_are_optional() {
        let keys = ["a".to_string(), "b".to_string()];
        let none = object(json!({"values": {"a": 1, "b": null}}));
        assert!(defaults_from_result(&none, &keys).unwrap().is_empty());
        let some = object(json!({"values": {"a": 1, "b": null},
            "defaults": {"a": 2, "b": null, "c": 3}}));
        let defaults = defaults_from_result(&some, &keys).unwrap();
        assert_eq!(
            defaults.into_iter().collect::<Vec<_>>(),
            [("a".to_string(), json!(2))]
        );
        let bad = object(json!({"values": {}, "defaults": [1]}));
        assert!(defaults_from_result(&bad, &keys).is_err());
    }
}
