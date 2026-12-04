//! A declared action's inputs: the bounds an input declares,
//! checked when the page loads ([`check_decl`]), and the values bound
//! before any confirmation ([`bind`], [`check_value`]): the second of the
//! three checks, on the vector table the administrator helper shares
//! (`tests/vectors/actions/inputs.json`).
//!
//! Every value fills one whole argument, the standard input, or one D-Bus
//! argument, never a part of a string ([`InputValue::as_arg`]): a
//! `secret` or a `file` only ever the standard input
//! ([`InputValue::stdin_bytes`]), and a secret is never logged
//! ([`InputValue`]'s `Debug` hides it).

// The fields and variants follow the declaration format field for field:
// their names are their documentation.
#![allow(missing_docs)]

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;

use serde_json::Value;
use zeroize::Zeroizing;

use super::decl::{ActionDecl, ExecutorDecl, InputDecl, InputKind, InputName, ValueFrom};
use super::pattern::Pattern;

/// The widest `int` bound: −2^53 < min ≤ max < 2^53.
const INT_LIMIT: i64 = 1 << 53;

/// The largest `maxLength` of a `text` or a `secret`.
const MAX_TEXT_LENGTH: u64 = 4096;

/// The lengths an `id` may declare, an even number of them.
const ID_LENGTHS: std::ops::RangeInclusive<u64> = 8..=64;

/// The largest `maxBytes` of a `file`.
const MAX_FILE_BYTES: u64 = 65536;

/// A value bound to an input, of the input's type.
#[derive(Clone, PartialEq, Eq)]
pub enum InputValue {
    Bool(bool),
    Int(i64),
    Enum(String),
    Text(String),
    /// The chosen values, in the declared order.
    Set(Vec<String>),
    /// `YYYY-MM-DD`.
    Date(String),
    /// Lowercase hex.
    Id(String),
    Secret(Zeroizing<String>),
    File(Vec<u8>),
    Path(PathBuf),
}

impl fmt::Debug for InputValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Secret(_) => f.write_str("Secret(…)"),
            Self::File(bytes) => write!(f, "File({} bytes)", bytes.len()),
            Self::Bool(v) => write!(f, "Bool({v})"),
            Self::Int(v) => write!(f, "Int({v})"),
            Self::Enum(v) => write!(f, "Enum({v:?})"),
            Self::Text(v) => write!(f, "Text({v:?})"),
            Self::Set(v) => write!(f, "Set({v:?})"),
            Self::Date(v) => write!(f, "Date({v:?})"),
            Self::Id(v) => write!(f, "Id({v:?})"),
            Self::Path(v) => write!(f, "Path({v:?})"),
        }
    }
}

impl InputValue {
    /// The one argument it fills ; `None` for a
    /// `secret` or a `file`, which never go in an argument.
    pub fn as_arg(&self) -> Option<String> {
        Some(match self {
            Self::Bool(v) => v.to_string(),
            Self::Int(v) => v.to_string(),
            Self::Enum(v) | Self::Text(v) | Self::Date(v) | Self::Id(v) => v.clone(),
            Self::Set(values) => values.join(","),
            Self::Path(path) => path.to_string_lossy().into_owned(),
            Self::Secret(_) | Self::File(_) => return None,
        })
    }

    /// The bytes it puts on the standard input: a `secret`, a `file`, or a
    /// `text` named by `run.stdin`.
    pub fn stdin_bytes(&self) -> Option<Vec<u8>> {
        match self {
            Self::Secret(secret) => Some(secret.as_bytes().to_vec()),
            Self::File(bytes) => Some(bytes.clone()),
            Self::Text(text) => Some(text.as_bytes().to_vec()),
            _ => None,
        }
    }

    /// It as a JSON value, for a request file's template or a component:
    /// a `set` as an array; `None` for a `secret` or a `file`.
    pub fn as_json(&self) -> Option<Value> {
        Some(match self {
            Self::Bool(v) => Value::Bool(*v),
            Self::Int(v) => Value::from(*v),
            Self::Set(values) => Value::from(values.clone()),
            Self::Secret(_) | Self::File(_) => return None,
            other => Value::String(other.as_arg()?),
        })
    }
}

/// Why a value was refused for an input, as a catalog key's
/// last part (`settings.action.input.<code>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputErrorCode {
    /// No value where `from` says it comes from.
    Missing,
    /// Not a value of the input's type.
    Type,
    /// An `int` outside its bounds.
    Range,
    /// An `enum` or `set` value not listed.
    NotListed,
    /// A `set` value chosen twice.
    Duplicate,
    /// Longer than `maxLength`, or bigger than `maxBytes`.
    TooLong,
    /// A control character.
    Control,
    /// Not matching `pattern`.
    Pattern,
    /// Not a real `YYYY-MM-DD` date.
    Date,
    /// Not lowercase hex of the declared length.
    Id,
    /// A `path` that is not absolute.
    NotAbsolute,
}

impl InputErrorCode {
    /// Every code.
    pub const ALL: [Self; 11] = [
        Self::Missing,
        Self::Type,
        Self::Range,
        Self::NotListed,
        Self::Duplicate,
        Self::TooLong,
        Self::Control,
        Self::Pattern,
        Self::Date,
        Self::Id,
        Self::NotAbsolute,
    ];

    /// The code the vectors and the catalog name.
    pub fn code(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Type => "type",
            Self::Range => "range",
            Self::NotListed => "notListed",
            Self::Duplicate => "duplicate",
            Self::TooLong => "tooLong",
            Self::Control => "control",
            Self::Pattern => "pattern",
            Self::Date => "date",
            Self::Id => "id",
            Self::NotAbsolute => "notAbsolute",
        }
    }

    /// Its message's key in Settings' own catalog.
    pub fn catalog_key(self) -> String {
        format!("settings.action.input.{}", self.code())
    }
}

/// A value refused for one input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputError {
    pub input: InputName,
    pub code: InputErrorCode,
}

impl fmt::Display for InputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "input \"{}\": {}", self.input, self.code.code())
    }
}

/// The values a gesture offers an action, by where they come from
/// ([`ValueFrom`]): the page's config, the submitted form or shown record,
/// the list row, the new value of a row's toggle, shortcut or select, and
/// live keys.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RawInputs {
    /// Config keys, relative to `configPath`.
    pub config: BTreeMap<String, Value>,
    /// Form or record fields.
    pub fields: BTreeMap<String, Value>,
    /// The list row's fields.
    pub item: BTreeMap<String, Value>,
    /// The new value.
    pub value: Option<Value>,
    /// Live keys, by (source, key).
    pub live: BTreeMap<(String, String), Value>,
}

/// The values an action runs with, checked, by input name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoundInputs(pub BTreeMap<InputName, InputValue>);

impl BoundInputs {
    pub fn get(&self, name: &str) -> Option<&InputValue> {
        self.0
            .iter()
            .find(|(input, _)| input.as_str() == name)
            .map(|(_, value)| value)
    }
}

/// Binds every input of `decl` from `raw` and checks each value
/// ([`check_value`]): the first refusal names its input.
pub fn bind(decl: &ActionDecl, raw: &RawInputs) -> Result<BoundInputs, InputError> {
    let mut bound = BTreeMap::new();
    for (name, input) in &decl.inputs {
        let missing = || InputError {
            input: name.clone(),
            code: InputErrorCode::Missing,
        };
        let from = input.from.read().map_err(|_| missing())?;
        let value = match &from {
            ValueFrom::Key(key) => raw.config.get(key),
            ValueFrom::Field(field) => raw.fields.get(field),
            ValueFrom::Item(field) => raw.item.get(field),
            ValueFrom::Value => raw.value.as_ref(),
            ValueFrom::Live { source, key } => raw.live.get(&(source.clone(), key.clone())),
            ValueFrom::Const(value) => Some(value),
        }
        .ok_or_else(missing)?;
        let checked = check_value(input, value).map_err(|code| InputError {
            input: name.clone(),
            code,
        })?;
        bound.insert(name.clone(), checked);
    }
    Ok(BoundInputs(bound))
}

/// `value` checked against `input`'s type and bounds. The
/// bounds are those [`check_decl`] accepted at load.
pub fn check_value(input: &InputDecl, value: &Value) -> Result<InputValue, InputErrorCode> {
    use InputErrorCode as E;
    let text = || value.as_str().ok_or(E::Type);
    let printable = |text: &str| {
        if text.chars().any(char::is_control) {
            Err(E::Control)
        } else {
            Ok(())
        }
    };
    let within_length = |text: &str| {
        let max = input.max_length.unwrap_or(0) as usize;
        if text.chars().count() > max {
            Err(E::TooLong)
        } else {
            Ok(())
        }
    };
    match input.kind {
        InputKind::Bool => value.as_bool().map(InputValue::Bool).ok_or(E::Type),
        InputKind::Int => {
            let number = value
                .as_i64()
                .or_else(|| {
                    value
                        .as_f64()
                        .filter(|f| f.fract() == 0.0 && f.abs() < INT_LIMIT as f64)
                        .map(|f| f as i64)
                })
                .ok_or(E::Type)?;
            let (min, max) = (input.min.unwrap_or(i64::MIN), input.max.unwrap_or(i64::MAX));
            if (min..=max).contains(&number) {
                Ok(InputValue::Int(number))
            } else {
                Err(E::Range)
            }
        }
        InputKind::Enum => {
            let text = text()?;
            listed(input, text)?;
            Ok(InputValue::Enum(text.to_string()))
        }
        InputKind::Text => {
            let text = text()?;
            printable(text)?;
            within_length(text)?;
            if let Some(pattern) = &input.pattern {
                let pattern = Pattern::compile(pattern).map_err(|_| E::Pattern)?;
                if !pattern.matches(text) {
                    return Err(E::Pattern);
                }
            }
            Ok(InputValue::Text(text.to_string()))
        }
        InputKind::Set => {
            let chosen = value.as_array().ok_or(E::Type)?;
            let mut names = Vec::new();
            for item in chosen {
                let name = item.as_str().ok_or(E::Type)?;
                listed(input, name)?;
                if names.contains(&name) {
                    return Err(E::Duplicate);
                }
                names.push(name);
            }
            let declared = input.values.as_deref().unwrap_or_default();
            Ok(InputValue::Set(
                declared
                    .iter()
                    .filter(|value| names.contains(&value.as_str()))
                    .cloned()
                    .collect(),
            ))
        }
        InputKind::Date => {
            let text = text()?;
            let real = text.len() == 10
                && crate::ids::Timestamp::parse(&format!("{text}T00:00:00Z")).is_ok();
            if real {
                Ok(InputValue::Date(text.to_string()))
            } else {
                Err(E::Date)
            }
        }
        InputKind::Id => {
            let text = text()?;
            let length = input.length.unwrap_or(0) as usize;
            let hex = text
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
            if text.len() == length && hex {
                Ok(InputValue::Id(text.to_string()))
            } else {
                Err(E::Id)
            }
        }
        InputKind::Secret => secret_value(input, text()?),
        InputKind::File => file_value(input, text()?),
        InputKind::Path => {
            let text = text()?;
            printable(text)?;
            let path = PathBuf::from(text);
            if !path.is_absolute() {
                return Err(E::NotAbsolute);
            }
            Ok(InputValue::Path(path))
        }
    }
}

/// A `secret` of `text`, held in a wiped buffer, within `maxLength`.
fn secret_value(input: &InputDecl, text: &str) -> Result<InputValue, InputErrorCode> {
    let max = input.max_length.unwrap_or(0) as usize;
    if text.chars().count() > max {
        return Err(InputErrorCode::TooLong);
    }
    Ok(InputValue::Secret(Zeroizing::new(text.to_string())))
}

/// A `file` of `text`, within `maxBytes`.
fn file_value(input: &InputDecl, text: &str) -> Result<InputValue, InputErrorCode> {
    let bytes = text.as_bytes();
    if bytes.len() as u64 > input.max_bytes.unwrap_or(0) {
        return Err(InputErrorCode::TooLong);
    }
    Ok(InputValue::File(bytes.to_vec()))
}

/// `text` is one of the input's `values`.
fn listed(input: &InputDecl, text: &str) -> Result<(), InputErrorCode> {
    if input
        .values
        .as_deref()
        .unwrap_or_default()
        .iter()
        .any(|value| value == text)
    {
        Ok(())
    } else {
        Err(InputErrorCode::NotListed)
    }
}

/// An `enum` or `set` value as declared: 1 to 64 printable ASCII
/// characters (a `set`'s never holding a `,`).
fn is_listed_value(value: &str, in_set: bool) -> bool {
    (1..=64).contains(&value.len())
        && value.bytes().all(|b| (0x20..0x7f).contains(&b))
        && !(in_set && value.contains(','))
}

/// An input's declared bounds, checked when the page loads:
/// those its type needs are there and in range, and it has no other.
/// `name` names the input in the error.
pub fn check_decl(name: &InputName, input: &InputDecl) -> Result<(), String> {
    let kind = input.kind.name();
    let fail = |rule: String| Err(format!("input \"{name}\" ({kind}): {rule}"));
    let given: Vec<&str> = [
        ("min", input.min.is_some()),
        ("max", input.max.is_some()),
        ("values", input.values.is_some()),
        ("maxLength", input.max_length.is_some()),
        ("pattern", input.pattern.is_some()),
        ("length", input.length.is_some()),
        ("maxBytes", input.max_bytes.is_some()),
    ]
    .into_iter()
    .filter_map(|(bound, set)| set.then_some(bound))
    .collect();
    let (needs, may): (&[&str], &[&str]) = match input.kind {
        InputKind::Bool | InputKind::Date | InputKind::Path => (&[], &[]),
        InputKind::Int => (&["min", "max"], &[]),
        InputKind::Enum | InputKind::Set => (&["values"], &[]),
        InputKind::Text => (&["maxLength"], &["pattern"]),
        InputKind::Id => (&["length"], &[]),
        InputKind::Secret => (&["maxLength"], &[]),
        InputKind::File => (&["maxBytes"], &[]),
    };
    if let Some(missing) = needs.iter().find(|bound| !given.contains(bound)) {
        return fail(format!("needs \"{missing}\""));
    }
    if let Some(extra) = given
        .iter()
        .find(|bound| !needs.contains(bound) && !may.contains(bound))
    {
        return fail(format!("\"{extra}\" is not a bound of this type"));
    }
    match input.kind {
        InputKind::Int => {
            let (min, max) = (input.min.unwrap_or(0), input.max.unwrap_or(0));
            if !(-INT_LIMIT < min && min <= max && max < INT_LIMIT) {
                return fail("needs -2^53 < min <= max < 2^53".to_string());
            }
        }
        InputKind::Enum | InputKind::Set => {
            let values = input.values.as_deref().unwrap_or_default();
            let in_set = input.kind == InputKind::Set;
            if !(1..=64).contains(&values.len())
                || values.iter().any(|value| !is_listed_value(value, in_set))
            {
                return fail(format!(
                    "\"values\" holds 1 to 64 values of 1 to 64 printable ASCII characters{}",
                    if in_set { ", none with a \",\"" } else { "" }
                ));
            }
            let mut seen = std::collections::BTreeSet::new();
            if let Some(twice) = values.iter().find(|value| !seen.insert(value.as_str())) {
                return fail(format!("\"values\" lists \"{twice}\" twice"));
            }
        }
        InputKind::Text | InputKind::Secret => {
            if !(1..=MAX_TEXT_LENGTH).contains(&input.max_length.unwrap_or(0)) {
                return fail(format!("\"maxLength\" is 1 to {MAX_TEXT_LENGTH}"));
            }
            if let Some(pattern) = &input.pattern {
                if let Err(why) = Pattern::compile(pattern) {
                    return fail(format!("\"pattern\" {why}"));
                }
            }
        }
        InputKind::Id => {
            let length = input.length.unwrap_or(0);
            if !ID_LENGTHS.contains(&length) || !length.is_multiple_of(2) {
                return fail(format!(
                    "\"length\" is an even number from {} to {}",
                    ID_LENGTHS.start(),
                    ID_LENGTHS.end()
                ));
            }
        }
        InputKind::File => {
            if !(1..=MAX_FILE_BYTES).contains(&input.max_bytes.unwrap_or(0)) {
                return fail(format!("\"maxBytes\" is 1 to {MAX_FILE_BYTES}"));
            }
        }
        InputKind::Bool | InputKind::Date | InputKind::Path => {}
    }
    let from = input
        .from
        .read()
        .map_err(|e| format!("input \"{name}\": {e}"))?;
    if let ValueFrom::Const(constant) = &from {
        if check_value(input, constant).is_err() {
            return fail(format!(
                "its \"from.const\" {constant} is not a value of this input"
            ));
        }
    }
    Ok(())
}

/// The inputs of `decl` whose value goes on the standard input: every
/// `secret` and `file`, and the input `run.stdin` names. In
/// declared (name) order.
pub fn stdin_inputs(decl: &ActionDecl) -> Vec<&InputName> {
    let named = match &decl.run {
        Some(ExecutorDecl::Script(script)) => script.stdin.as_ref(),
        _ => None,
    };
    decl.inputs
        .iter()
        .filter(|(name, input)| input.kind.stdin_only() || Some(*name) == named)
        .map(|(name, _)| name)
        .collect()
}

/// Why the values of a command line (the root helper's argv and stdin)
/// don't bind to an action's inputs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgvBindError {
    /// The line carries an input the action doesn't declare, or one that
    /// goes on the standard input.
    Unexpected(InputName),
    /// The line carries an input twice.
    Repeated(InputName),
    /// A declared input has no value on the line (or no standard input).
    Missing(InputName),
    /// More than one input goes on the standard input.
    TooManyOnStdin,
    /// A value the input's type refuses (the same codes as the app's).
    Value(InputError),
}

impl fmt::Display for ArgvBindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unexpected(name) => write!(f, "input \"{name}\" is not expected here"),
            Self::Repeated(name) => write!(f, "input \"{name}\" is given twice"),
            Self::Missing(name) => write!(f, "input \"{name}\" has no value"),
            Self::TooManyOnStdin => f.write_str("more than one input goes on the standard input"),
            Self::Value(error) => error.fmt(f),
        }
    }
}

/// `text` (a value as the command line writes it) as the JSON value
/// [`check_value`] reads for `kind`: `true`/`false`, a canonical decimal,
/// a comma-joined `set`, or the string itself. `None` when it isn't a
/// spelling of that type (a `bool` that isn't `true` or `false`, an `int`
/// with a sign other than `-`, leading zeros, spaces…). Always `None` for a
/// `secret` or a `file`: their text never becomes a JSON string, which
/// nothing would wipe ([`check_arg`] builds their values directly).
fn value_from_arg(kind: InputKind, text: &str) -> Option<Value> {
    Some(match kind {
        InputKind::Bool => Value::Bool(match text {
            "true" => true,
            "false" => false,
            _ => return None,
        }),
        InputKind::Int => {
            let digits = text.strip_prefix('-').unwrap_or(text);
            let canonical = !digits.is_empty()
                && digits.bytes().all(|b| b.is_ascii_digit())
                && (digits == "0" || !digits.starts_with('0'))
                && text != "-0";
            if !canonical {
                return None;
            }
            Value::from(text.parse::<i64>().ok()?)
        }
        InputKind::Set => Value::Array(if text.is_empty() {
            Vec::new()
        } else {
            text.split(',').map(Value::from).collect()
        }),
        InputKind::Secret | InputKind::File => return None,
        _ => Value::String(text.to_string()),
    })
}

/// `text` (a value as the command line or the standard input writes it)
/// checked against `input`, as [`check_value`] checks the same value: a
/// `secret` and a `file` are built from the text itself (the secret in a
/// wiped buffer, never through a `serde_json::Value::String`), the rest
/// through [`value_from_arg`].
fn check_arg(input: &InputDecl, text: &str) -> Result<InputValue, InputErrorCode> {
    match input.kind {
        InputKind::Secret => secret_value(input, text),
        InputKind::File => file_value(input, text),
        kind => {
            let value = value_from_arg(kind, text).ok_or(InputErrorCode::Type)?;
            check_value(input, &value)
        }
    }
}

/// Binds the values of a root helper command line to `decl`'s inputs:
/// every input that is not on the
/// standard input appears exactly once in `argv` (`name=value` pairs, as
/// [`argv_pairs`] writes them), nothing else does, and each value passes
/// [`check_value`]. The input on the standard input (at most one) takes
/// `stdin`. A `from.const` input must equal its constant.
///
/// Precondition: every input of `decl` passed [`check_decl`], which
/// refuses a malformed `from` (the helper runs it when it admits the
/// action). A `from` that does not read is not looked at again here.
pub fn bind_argv(
    decl: &ActionDecl,
    argv: &[(InputName, String)],
    stdin: Option<&[u8]>,
) -> Result<BoundInputs, ArgvBindError> {
    let on_stdin = stdin_inputs(decl);
    if on_stdin.len() > 1 {
        return Err(ArgvBindError::TooManyOnStdin);
    }
    let mut seen = std::collections::BTreeSet::new();
    for (name, _) in argv {
        if !seen.insert(name) {
            return Err(ArgvBindError::Repeated(name.clone()));
        }
        if !decl.inputs.contains_key(name) || on_stdin.contains(&name) {
            return Err(ArgvBindError::Unexpected(name.clone()));
        }
    }
    let refused = |name: &InputName, code: InputErrorCode| {
        ArgvBindError::Value(InputError {
            input: name.clone(),
            code,
        })
    };
    let mut bound = BTreeMap::new();
    for (name, input) in &decl.inputs {
        let text = if on_stdin.contains(&name) {
            let bytes = stdin.ok_or_else(|| ArgvBindError::Missing(name.clone()))?;
            std::str::from_utf8(bytes).map_err(|_| refused(name, InputErrorCode::Type))?
        } else {
            argv.iter()
                .find(|(given, _)| given == name)
                .map(|(_, value)| value.as_str())
                .ok_or_else(|| ArgvBindError::Missing(name.clone()))?
        };
        let checked = check_arg(input, text).map_err(|code| refused(name, code))?;
        if let Ok(ValueFrom::Const(constant)) = input.from.read() {
            if check_value(input, &constant) != Ok(checked.clone()) {
                return Err(refused(name, InputErrorCode::NotListed));
            }
        }
        bound.insert(name.clone(), checked);
    }
    Ok(BoundInputs(bound))
}

/// The `name=value` pairs a root helper command line carries for `bound`:
/// every input but those on the standard input, in byte order of the name,
/// each value the one argument [`InputValue::as_arg`] gives.
pub fn argv_pairs(decl: &ActionDecl, bound: &BoundInputs) -> Vec<(InputName, String)> {
    let on_stdin = stdin_inputs(decl);
    bound
        .0
        .iter()
        .filter(|(name, _)| !on_stdin.contains(name))
        .filter_map(|(name, value)| Some((name.clone(), value.as_arg()?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;
    use serde_json::json;

    use super::*;

    /// One row of the shared input vectors: the argument a value fills,
    /// or that it goes to the standard input only, or the refusal code.
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Vector {
        name: String,
        input: Value,
        value: Value,
        #[serde(default)]
        arg: Option<String>,
        #[serde(default)]
        stdin: bool,
        #[serde(default)]
        error: Option<String>,
    }

    fn vectors() -> Vec<Vector> {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/vectors/actions/inputs.json"
        );
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    }

    #[test]
    fn the_shared_input_vectors_hold() {
        let vectors = vectors();
        assert!(vectors.len() >= 40, "{}", vectors.len());
        let mut codes = std::collections::BTreeSet::new();
        for vector in vectors {
            let input = InputDecl::deserialize(&vector.input).unwrap();
            let name = InputName::parse("x").unwrap();
            check_decl(&name, &input).unwrap_or_else(|e| panic!("{}: {e}", vector.name));
            let checked = check_value(&input, &vector.value);
            match (&vector.arg, vector.stdin, &vector.error) {
                (arg @ Some(_), false, None) | (arg @ None, true, None) => {
                    let value = checked.unwrap_or_else(|e| panic!("{}: {e:?}", vector.name));
                    assert_eq!(&value.as_arg(), arg, "{}", vector.name);
                    assert_eq!(value.stdin_bytes().is_some() && arg.is_none(), vector.stdin);
                }
                (None, false, Some(code)) => {
                    let refused = checked.expect_err(&vector.name);
                    assert_eq!(refused.code(), code, "{}", vector.name);
                    codes.insert(refused.code());
                }
                _ => panic!("{}: a vector says arg, stdin or error", vector.name),
            }
        }
        for code in InputErrorCode::ALL
            .into_iter()
            .filter(|c| *c != InputErrorCode::Missing)
        {
            assert!(
                codes.contains(code.code()),
                "no vector refuses with {}",
                code.code()
            );
        }
    }

    #[test]
    fn declared_bounds_are_checked_at_load() {
        let check = |input: Value| {
            check_decl(
                &InputName::parse("x").unwrap(),
                &InputDecl::deserialize(&input).unwrap(),
            )
        };
        let from = json!({"key": "k"});
        for bad in [
            json!({"type": "int", "min": 1, "from": from}),
            json!({"type": "int", "min": 5, "max": 1, "from": from}),
            json!({"type": "int", "min": 0, "max": 9007199254740992i64, "from": from}),
            json!({"type": "text", "from": from}),
            json!({"type": "text", "maxLength": 0, "from": from}),
            json!({"type": "text", "maxLength": 9, "pattern": "\\d", "from": from}),
            json!({"type": "bool", "maxLength": 3, "from": from}),
            json!({"type": "enum", "values": [], "from": from}),
            json!({"type": "enum", "values": ["a", "a"], "from": from}),
            json!({"type": "set", "values": ["a,b"], "from": from}),
            json!({"type": "id", "length": 7, "from": from}),
            json!({"type": "file", "maxBytes": 65537, "from": from}),
            json!({"type": "bool", "from": {"const": "yes"}}),
            json!({"type": "bool", "from": {}}),
        ] {
            assert!(check(bad.clone()).is_err(), "{bad}");
        }
        assert!(check(json!({"type": "bool", "from": {"const": true}})).is_ok());
    }

    #[test]
    fn binding_takes_each_value_from_its_place_and_names_a_refused_input() {
        let decl: ActionDecl = serde_json::from_value(json!({
            "label": "x",
            "inputs": {
                "a": {"type": "bool", "from": {"key": "on"}},
                "b": {"type": "int", "min": 0, "max": 9, "from": {"item": "n"}},
                "c": {"type": "text", "maxLength": 9, "from": {"value": true}},
                "d": {"type": "enum", "values": ["x"], "from": {"const": "x"}},
                "e": {"type": "secret", "maxLength": 9, "from": {"field": "pw"}},
                "f": {"type": "text", "maxLength": 9, "from": {"live": {"source": "s", "key": "k"}}}
            }
        }))
        .unwrap();
        let mut raw = RawInputs::default();
        raw.config.insert("on".into(), json!(true));
        raw.item.insert("n".into(), json!(3));
        raw.value = Some(json!("new"));
        raw.fields.insert("pw".into(), json!("hunter2"));
        raw.live.insert(("s".into(), "k".into()), json!("live"));
        let bound = bind(&decl, &raw).unwrap();
        assert_eq!(bound.get("b"), Some(&InputValue::Int(3)));
        assert_eq!(
            bound.get("e").unwrap().as_arg(),
            None,
            "a secret is never an argument"
        );
        assert_eq!(format!("{:?}", bound.get("e").unwrap()), "Secret(…)");
        raw.item.insert("n".into(), json!(10));
        let refused = bind(&decl, &raw).unwrap_err();
        assert_eq!(
            (refused.input.as_str(), refused.code),
            ("b", InputErrorCode::Range)
        );
        raw.item.clear();
        assert_eq!(bind(&decl, &raw).unwrap_err().code, InputErrorCode::Missing);
    }

    fn root_action() -> ActionDecl {
        serde_json::from_value(json!({
            "label": "x",
            "run": {"kind": "script", "interpreter": "/usr/bin/sh", "inline": "true",
                    "stdin": "body"},
            "inputs": {
                "flag": {"type": "bool", "from": {"key": "f"}},
                "count": {"type": "int", "min": -5, "max": 99, "from": {"key": "c"}},
                "pick": {"type": "enum", "values": ["a", "b"], "from": {"key": "p"}},
                "many": {"type": "set", "values": ["x", "y", "z"], "from": {"key": "m"}},
                "label": {"type": "text", "maxLength": 9, "from": {"key": "l"}},
                "fixed": {"type": "enum", "values": ["on", "off"], "from": {"const": "on"}},
                "body": {"type": "text", "maxLength": 20, "from": {"key": "b"}}
            }
        }))
        .unwrap()
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(InputName, String)> {
        list.iter()
            .map(|(name, value)| (InputName::parse(name).unwrap(), (*value).to_string()))
            .collect()
    }

    const GOOD: &[(&str, &str)] = &[
        ("count", "-3"),
        ("fixed", "on"),
        ("flag", "true"),
        ("label", "a b=c"),
        ("many", "x,z"),
        ("pick", "b"),
    ];

    #[test]
    fn a_command_line_binds_and_comes_back_as_the_same_pairs() {
        let decl = root_action();
        let bound = bind_argv(&decl, &pairs(GOOD), Some(b"from stdin")).unwrap();
        assert_eq!(bound.get("flag"), Some(&InputValue::Bool(true)));
        assert_eq!(bound.get("count"), Some(&InputValue::Int(-3)));
        assert_eq!(bound.get("label"), Some(&InputValue::Text("a b=c".into())));
        assert_eq!(
            bound.get("many"),
            Some(&InputValue::Set(vec!["x".into(), "z".into()]))
        );
        assert_eq!(
            bound.get("body"),
            Some(&InputValue::Text("from stdin".into()))
        );
        assert_eq!(
            stdin_inputs(&decl),
            vec![&InputName::parse("body").unwrap()]
        );
        // The stdin input never rides in argv; the rest come back sorted.
        assert_eq!(argv_pairs(&decl, &bound), pairs(GOOD));
    }

    #[test]
    fn a_command_line_that_does_not_match_the_action_is_refused() {
        let decl = root_action();
        #[allow(clippy::type_complexity)]
        let with = |change: &dyn Fn(&mut Vec<(InputName, String)>)| {
            let mut list = pairs(GOOD);
            change(&mut list);
            bind_argv(&decl, &list, Some(b"x"))
        };
        let name = |text: &str| InputName::parse(text).unwrap();
        assert_eq!(
            with(&|l| l.retain(|(n, _)| n.as_str() != "flag")),
            Err(ArgvBindError::Missing(name("flag")))
        );
        assert_eq!(
            with(&|l| l.push((name("zzz"), "1".into()))),
            Err(ArgvBindError::Unexpected(name("zzz")))
        );
        assert_eq!(
            with(&|l| l.push((name("body"), "x".into()))),
            Err(ArgvBindError::Unexpected(name("body")))
        );
        assert_eq!(
            with(&|l| l.push((name("flag"), "false".into()))),
            Err(ArgvBindError::Repeated(name("flag")))
        );
        for (input, value, code) in [
            ("flag", "True", InputErrorCode::Type),
            ("flag", "1", InputErrorCode::Type),
            ("count", "+3", InputErrorCode::Type),
            ("count", "03", InputErrorCode::Type),
            ("count", "-0", InputErrorCode::Type),
            ("count", " 3", InputErrorCode::Type),
            ("count", "100", InputErrorCode::Range),
            ("pick", "c", InputErrorCode::NotListed),
            ("many", "x,x", InputErrorCode::Duplicate),
            ("many", "x,w", InputErrorCode::NotListed),
            ("label", "abcdefghij", InputErrorCode::TooLong),
            ("label", "a\nb", InputErrorCode::Control),
            // A constant must be the constant, even if it is a listed value.
            ("fixed", "off", InputErrorCode::NotListed),
        ] {
            let mut list = pairs(GOOD);
            for (n, v) in &mut list {
                if n.as_str() == input {
                    *v = value.to_string();
                }
            }
            assert_eq!(
                bind_argv(&decl, &list, Some(b"x")),
                Err(ArgvBindError::Value(InputError {
                    input: name(input),
                    code
                })),
                "{input}={value}"
            );
        }
        // An empty set is fine where the type allows it, and stdin is needed.
        let mut list = pairs(GOOD);
        list[4].1 = String::new();
        assert!(bind_argv(&decl, &list, Some(b"x")).is_ok());
        assert_eq!(
            bind_argv(&decl, &pairs(GOOD), None),
            Err(ArgvBindError::Missing(name("body")))
        );
        assert!(matches!(
            bind_argv(&decl, &pairs(GOOD), Some(&[0xff])),
            Err(ArgvBindError::Value(InputError {
                code: InputErrorCode::Type,
                ..
            }))
        ));
    }

    #[test]
    fn two_inputs_on_the_standard_input_are_refused() {
        let decl: ActionDecl = serde_json::from_value(json!({
            "label": "x",
            "run": {"kind": "script", "interpreter": "/usr/bin/sh", "inline": "true",
                    "stdin": "a"},
            "inputs": {
                "a": {"type": "text", "maxLength": 9, "from": {"key": "a"}},
                "b": {"type": "secret", "maxLength": 9, "from": {"key": "b"}}
            }
        }))
        .unwrap();
        assert_eq!(
            bind_argv(&decl, &[], Some(b"x")),
            Err(ArgvBindError::TooManyOnStdin)
        );
    }

    fn secret_and_file_decl() -> ActionDecl {
        serde_json::from_value(json!({
            "label": "x",
            "run": {"kind": "script", "interpreter": "/usr/bin/sh", "inline": "true",
                    "stdin": "pw"},
            "inputs": {
                "pw": {"type": "secret", "maxLength": 8, "from": {"field": "pw"}}
            }
        }))
        .unwrap()
    }

    #[test]
    fn a_secret_and_a_file_never_pass_through_a_json_string() {
        // value_from_arg is the only way text becomes a Value from a
        // command line: it refuses both kinds, so no plain copy of a
        // secret's text is ever made as a Value::String.
        assert_eq!(value_from_arg(InputKind::Secret, "hunter2"), None);
        assert_eq!(value_from_arg(InputKind::File, "bytes"), None);
        assert_eq!(
            value_from_arg(InputKind::Text, "plain"),
            Some(Value::String("plain".into()))
        );
        // The secret binds to a Zeroizing buffer, built from the text.
        let decl = secret_and_file_decl();
        let bound = bind_argv(&decl, &[], Some(b"hunter2")).unwrap();
        let Some(InputValue::Secret(secret)) = bound.get("pw") else {
            panic!("the stdin input of a secret is a Secret");
        };
        let wiped: &Zeroizing<String> = secret;
        assert_eq!(wiped.as_str(), "hunter2");
        assert_eq!(
            bound.get("pw").and_then(InputValue::stdin_bytes).unwrap(),
            b"hunter2"
        );
        // The same bounds as check_value's, with the same codes.
        assert_eq!(
            bind_argv(&decl, &[], Some(b"too long!")),
            Err(ArgvBindError::Value(InputError {
                input: InputName::parse("pw").unwrap(),
                code: InputErrorCode::TooLong
            }))
        );
        let input = &decl.inputs[&InputName::parse("pw").unwrap()];
        for text in ["hunter2", "12345678", "123456789", ""] {
            assert_eq!(
                check_arg(input, text),
                check_value(input, &Value::String(text.into())),
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_file_binds_from_its_text_within_its_bound() {
        let decl: ActionDecl = serde_json::from_value(json!({
            "label": "x",
            "run": {"kind": "script", "interpreter": "/usr/bin/sh", "inline": "true",
                    "stdin": "blob"},
            "inputs": {
                "blob": {"type": "file", "maxBytes": 4, "from": {"field": "f"}}
            }
        }))
        .unwrap();
        let bound = bind_argv(&decl, &[], Some(b"abcd")).unwrap();
        assert_eq!(bound.get("blob"), Some(&InputValue::File(b"abcd".to_vec())));
        assert!(matches!(
            bind_argv(&decl, &[], Some(b"abcde")),
            Err(ArgvBindError::Value(InputError {
                code: InputErrorCode::TooLong,
                ..
            }))
        ));
    }
}
