//! Error codes (spec 8.1, 8.4.5), an error answer, and what breaks the
//! protocol itself.

use serde_json::{Map, Value};

/// What went wrong with a request, as a provider answers it (spec 8.1 and
/// 8.4.5). Settings translates the code; the message goes to the log only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ErrorCode {
    /// The file's content is not of this format.
    FormatUnparsable,
    /// The format has no such key.
    KeyUnknown,
    /// The key's text is not a key of this format.
    KeyInvalid,
    /// The value has no place at this key.
    ValueInvalid,
    /// The provider does not do this operation.
    OpUnsupported,
    /// Anything else, and every protocol fault on Settings' side.
    Internal,
    /// The request names a format the provider does not write.
    FormatUnsupported,
    /// The request speaks a protocol version the provider does not.
    ProtocolUnsupported,
}

impl ErrorCode {
    /// Every code, in the spec's order.
    pub const ALL: [ErrorCode; 8] = [
        Self::FormatUnparsable,
        Self::KeyUnknown,
        Self::KeyInvalid,
        Self::ValueInvalid,
        Self::OpUnsupported,
        Self::Internal,
        Self::FormatUnsupported,
        Self::ProtocolUnsupported,
    ];

    /// The code as it is written on the wire (`format.unparsable`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FormatUnparsable => "format.unparsable",
            Self::KeyUnknown => "key.unknown",
            Self::KeyInvalid => "key.invalid",
            Self::ValueInvalid => "value.invalid",
            Self::OpUnsupported => "op.unsupported",
            Self::Internal => "internal",
            Self::FormatUnsupported => "format.unsupported",
            Self::ProtocolUnsupported => "protocol.unsupported",
        }
    }

    /// The code written `text` on the wire, if it is one of version 1's.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|code| code.as_str() == text)
    }
}

impl std::fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// An error answer's `error` object: a code, an English message for the
/// log, and the key it is about when there is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireError {
    /// The code Settings translates.
    pub code: ErrorCode,
    /// For the log, never shown as it is.
    pub message: String,
    /// The key the error is about.
    pub key: Option<String>,
}

impl WireError {
    /// An error with `code` and `message`, about no key.
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            key: None,
        }
    }

    /// The same error, about `key`.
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

    /// Reads an `error` object. A code version 1 does not list is read as
    /// [`ErrorCode::Internal`], its text kept in the message: a later
    /// protocol may add codes, and Settings shows them all as an internal
    /// error. A `key` that is not a key (spec 8.1) is a fault.
    pub fn from_value(value: &Value) -> Result<Self, Fault> {
        let Value::Object(error) = value else {
            return Err(Fault::Shape("\"error\" is not an object".into()));
        };
        let Some(Value::String(code)) = error.get("code") else {
            return Err(Fault::Shape("\"error.code\" is not a string".into()));
        };
        let Some(Value::String(message)) = error.get("message") else {
            return Err(Fault::Shape("\"error.message\" is not a string".into()));
        };
        let key = match error.get("key") {
            None => None,
            Some(Value::String(key)) if crate::check_key(key) => Some(key.clone()),
            Some(_) => return Err(Fault::Shape("\"error.key\" is not a key".into())),
        };
        Ok(match ErrorCode::parse(code) {
            Some(code) => Self {
                code,
                message: message.clone(),
                key,
            },
            None => Self {
                code: ErrorCode::Internal,
                message: format!("{code}: {message}"),
                key,
            },
        })
    }
}

impl std::fmt::Display for WireError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.key {
            Some(key) => write!(f, "{} ({key:?}): {}", self.code, self.message),
            None => write!(f, "{}: {}", self.code, self.message),
        }
    }
}

/// What breaks the protocol itself: Settings fails the whole batch with
/// [`ErrorCode::Internal`] and writes nothing (spec 8.4.5).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Fault {
    /// A line longer than its limit ([`crate::MAX_LINE`]).
    #[error("a line is over {0} bytes")]
    LineTooLong(usize),
    /// The stream ended in the middle of a line.
    #[error("the stream ended in the middle of a line")]
    Truncated,
    /// A line that is not UTF-8.
    #[error("a line is not UTF-8")]
    NotUtf8,
    /// A line that is not JSON.
    #[error("a line is not JSON: {0}")]
    NotJson(String),
    /// A line that is JSON but not one object.
    #[error("a line is not a JSON object")]
    NotObject,
    /// A message without the fields its kind has, or with wrong types.
    #[error("malformed message: {0}")]
    Shape(String),
    /// File content that is not padded standard base64, or is over
    /// [`crate::MAX_FILE`] bytes.
    #[error("file content: {0}")]
    Bytes(String),
    /// Reading or writing the stream failed.
    #[error("the stream failed: {0}")]
    Io(String),
}

impl Fault {
    pub(crate) fn io(error: &std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}
