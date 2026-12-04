//! Bounded JSON parsing: the one entry point for every JSON
//! document a root program or the attestation core reads (manifests,
//! attestations, certificates, revocation lists, the trust and serials
//! files, the bundle header).
//!
//! On top of what `serde_json` does, [`parse_bounded`] refuses:
//!
//! - bytes above a size cap, before reading any of them;
//! - nesting deeper than a bound, before building the nested value (the
//!   parser stops at the first container past the bound, so a hostile
//!   `[[[[…` costs a few frames, never a stack);
//! - a repeated key in any object at any depth, compared after unescaping
//!   (`"a"` and `"a"` are the same key). `serde_json` alone keeps the
//!   last one, so what a person or a diff reads would not be what runs.
//!
//! The result is a [`serde_json::Value`]; typed structs are built from it
//! with [`serde_json::from_value`] (or [`from_bounded`]), so their
//! `deny_unknown_fields` still applies.

use std::cell::RefCell;
use std::fmt;

use serde::de::{DeserializeOwned, DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Number, Value};

/// The cap on a manifest, an attestation or any document read as root:
/// 256 KiB.
pub const MAX_BYTES: usize = 256 * 1024;

/// The usual nesting bound for the documents of the standard.
pub const MAX_DEPTH: usize = 32;

/// The largest bound honoured. `serde_json` stops itself at 128 levels of
/// nesting, so a larger bound would be a lie; a larger request is lowered
/// to this.
pub const MAX_DEPTH_LIMIT: usize = 100;

/// Why bytes were refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum JsonError {
    /// More bytes than the cap.
    #[error("more than {max} bytes")]
    TooLarge {
        /// The cap that was applied.
        max: usize,
    },
    /// An array or object nested deeper than the bound.
    #[error("nested deeper than {max} levels")]
    TooDeep {
        /// The bound that was applied.
        max: usize,
    },
    /// An object that has the same key twice.
    #[error("the key {0:?} is repeated")]
    RepeatedKey(String),
    /// The bytes are not JSON (or not UTF-8), or `serde_json` refused the
    /// value for another reason (trailing characters, a number out of
    /// range…).
    #[error("not JSON: {0}")]
    Syntax(String),
    /// [`from_bounded`] only: the document is JSON, but not the type asked
    /// for (an unknown field, a missing one, a wrong type).
    #[error("not the expected shape: {0}")]
    Shape(String),
}

/// Parses `bytes` as one JSON document of at most `max_bytes` bytes and
/// `max_depth` levels of nesting, with no repeated key in any object.
///
/// A scalar has depth 0; the top-level array or object has depth 1.
pub fn parse_bounded(bytes: &[u8], max_bytes: usize, max_depth: usize) -> Result<Value, JsonError> {
    if bytes.len() > max_bytes {
        return Err(JsonError::TooLarge { max: max_bytes });
    }
    let max_depth = max_depth.min(MAX_DEPTH_LIMIT);
    let refusal = RefCell::new(None);
    let seed = Seed {
        depth: 0,
        max_depth,
        refusal: &refusal,
    };
    let mut de = serde_json::Deserializer::from_slice(bytes);
    let result = seed
        .deserialize(&mut de)
        .and_then(|value| de.end().map(|()| value));
    match result {
        Ok(value) => Ok(value),
        // The specific refusal, when our own visitor caused the error.
        Err(error) => Err(refusal
            .into_inner()
            .unwrap_or_else(|| JsonError::Syntax(error.to_string()))),
    }
}

/// [`parse_bounded`], then the typed struct `T` built from the value.
pub fn from_bounded<T: DeserializeOwned>(
    bytes: &[u8],
    max_bytes: usize,
    max_depth: usize,
) -> Result<T, JsonError> {
    let value = parse_bounded(bytes, max_bytes, max_depth)?;
    serde_json::from_value(value).map_err(|e| JsonError::Shape(e.to_string()))
}

/// Builds a [`Value`] while counting the nesting and refusing repeated keys.
/// The first refusal is recorded in `refusal` (serde's own error carries
/// only text).
struct Seed<'a> {
    /// The depth of the container this value sits in (0 at the top).
    depth: usize,
    max_depth: usize,
    refusal: &'a RefCell<Option<JsonError>>,
}

impl<'a> Seed<'a> {
    fn child(&self, depth: usize) -> Seed<'a> {
        Seed {
            depth,
            max_depth: self.max_depth,
            refusal: self.refusal,
        }
    }

    /// Refuses `error`, keeping the first one that was recorded.
    fn refuse<E: serde::de::Error>(&self, error: JsonError) -> E {
        let message = error.to_string();
        let mut slot = self.refusal.borrow_mut();
        if slot.is_none() {
            *slot = Some(error);
        }
        E::custom(message)
    }

    /// The depth of a container opened here, or the refusal.
    fn enter<E: serde::de::Error>(&self) -> Result<usize, E> {
        let depth = self.depth + 1;
        if depth > self.max_depth {
            return Err(self.refuse(JsonError::TooDeep {
                max: self.max_depth,
            }));
        }
        Ok(depth)
    }
}

impl<'de> DeserializeSeed<'de> for Seed<'_> {
    type Value = Value;

    fn deserialize<D: serde::Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Seed<'_> {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("any JSON value")
    }

    fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<Value, E> {
        Ok(Value::Bool(v))
    }

    fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Value, E> {
        Ok(Value::Number(v.into()))
    }

    fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Value, E> {
        Ok(Value::Number(v.into()))
    }

    fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Value, E> {
        Number::from_f64(v)
            .map(Value::Number)
            .ok_or_else(|| E::custom("a number that is not finite"))
    }

    fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Value, E> {
        Ok(Value::String(v.to_owned()))
    }

    fn visit_string<E: serde::de::Error>(self, v: String) -> Result<Value, E> {
        Ok(Value::String(v))
    }

    fn visit_none<E: serde::de::Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_unit<E: serde::de::Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let depth = self.enter()?;
        let mut items = Vec::new();
        while let Some(item) = seq.next_element_seed(self.child(depth))? {
            items.push(item);
        }
        Ok(Value::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Value, A::Error> {
        let depth = self.enter()?;
        let mut map = Map::new();
        while let Some(key) = access.next_key::<String>()? {
            if map.contains_key(&key) {
                return Err(self.refuse(JsonError::RepeatedKey(key)));
            }
            let value = access.next_value_seed(self.child(depth))?;
            map.insert(key, value);
        }
        Ok(Value::Object(map))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::json;

    fn parse(text: &str) -> Result<Value, JsonError> {
        parse_bounded(text.as_bytes(), MAX_BYTES, MAX_DEPTH)
    }

    fn nested_arrays(levels: usize) -> String {
        format!("{}{}", "[".repeat(levels), "]".repeat(levels))
    }

    #[test]
    fn parses_what_serde_json_parses() {
        let text = r#"{"a":[1,-2,3.5,true,false,null,"xé"],"b":{"c":{}},"d":[]}"#;
        assert_eq!(
            parse(text).unwrap(),
            serde_json::from_str::<Value>(text).unwrap()
        );
        for scalar in [
            "0",
            "1.5e3",
            "\"s\"",
            "null",
            "true",
            "18446744073709551615",
        ] {
            assert_eq!(
                parse(scalar).unwrap(),
                serde_json::from_str::<Value>(scalar).unwrap(),
                "{scalar}"
            );
        }
    }

    #[test]
    fn size_cap_is_inclusive() {
        let at_cap = format!("\"{}\"", "a".repeat(MAX_BYTES - 2));
        assert_eq!(at_cap.len(), MAX_BYTES);
        assert!(parse(&at_cap).is_ok());
        let over = format!("\"{}\"", "a".repeat(MAX_BYTES - 1));
        assert_eq!(over.len(), MAX_BYTES + 1);
        assert_eq!(parse(&over), Err(JsonError::TooLarge { max: MAX_BYTES }));
    }

    #[test]
    fn size_cap_refuses_before_parsing() {
        // Not even JSON: the size refusal comes first.
        let junk = vec![0xff; 11];
        assert_eq!(
            parse_bounded(&junk, 10, MAX_DEPTH),
            Err(JsonError::TooLarge { max: 10 })
        );
    }

    #[test]
    fn depth_32_passes_and_33_is_refused() {
        assert!(parse(&nested_arrays(32)).is_ok());
        assert_eq!(
            parse(&nested_arrays(33)),
            Err(JsonError::TooDeep { max: 32 })
        );
        let objects = |n: usize| format!("{}1{}", "{\"k\":".repeat(n), "}".repeat(n));
        assert!(parse(&objects(32)).is_ok());
        assert_eq!(parse(&objects(33)), Err(JsonError::TooDeep { max: 32 }));
        // Mixed arrays and objects count together.
        let mixed = format!("{}0{}", "[{\"k\":".repeat(17), "}]".repeat(17));
        assert_eq!(parse(&mixed), Err(JsonError::TooDeep { max: 32 }));
    }

    #[test]
    fn depth_bound_is_the_callers() {
        assert!(parse_bounded(b"1", MAX_BYTES, 0).is_ok());
        assert_eq!(
            parse_bounded(b"[]", MAX_BYTES, 0),
            Err(JsonError::TooDeep { max: 0 })
        );
        assert!(parse_bounded(br#"{"a":1}"#, MAX_BYTES, 1).is_ok());
        assert_eq!(
            parse_bounded(br#"{"a":{"b":1}}"#, MAX_BYTES, 1),
            Err(JsonError::TooDeep { max: 1 })
        );
        assert!(parse_bounded(br#"{"a":{"b":1}}"#, MAX_BYTES, 8).is_ok());
    }

    #[test]
    fn hostile_nesting_is_refused_without_a_stack_overflow() {
        let text = "[".repeat(200_000);
        assert_eq!(
            parse_bounded(text.as_bytes(), usize::MAX, MAX_DEPTH),
            Err(JsonError::TooDeep { max: 32 })
        );
    }

    #[test]
    fn depth_above_the_limit_is_lowered() {
        assert!(parse_bounded(nested_arrays(100).as_bytes(), MAX_BYTES, usize::MAX).is_ok());
        assert_eq!(
            parse_bounded(nested_arrays(101).as_bytes(), MAX_BYTES, usize::MAX),
            Err(JsonError::TooDeep {
                max: MAX_DEPTH_LIMIT
            })
        );
    }

    #[test]
    fn repeated_key_at_depth_1_is_refused() {
        assert_eq!(
            parse(r#"{"a":1,"b":2,"a":3}"#),
            Err(JsonError::RepeatedKey("a".into()))
        );
        // Even with the same value.
        assert_eq!(
            parse(r#"{"a":1,"a":1}"#),
            Err(JsonError::RepeatedKey("a".into()))
        );
    }

    #[test]
    fn repeated_key_at_depth_5_is_refused() {
        let text = r#"{"a":{"b":[{"c":{"d":1,"e":2,"d":3}}]}}"#;
        assert_eq!(parse(text), Err(JsonError::RepeatedKey("d".into())));
    }

    #[test]
    fn repeated_key_inside_an_array_is_refused() {
        assert_eq!(
            parse(r#"[{"a":1},{"b":1,"b":2}]"#),
            Err(JsonError::RepeatedKey("b".into()))
        );
    }

    #[test]
    fn the_same_key_in_sibling_objects_is_fine() {
        let value = parse(r#"{"x":{"a":1},"y":{"a":2},"z":[{"a":3},{"a":4}]}"#).unwrap();
        assert_eq!(value["y"]["a"], json!(2));
    }

    #[test]
    fn keys_are_compared_after_unescaping() {
        assert_eq!(
            parse(r#"{"a":1,"a":2}"#),
            Err(JsonError::RepeatedKey("a".into()))
        );
        assert_eq!(
            parse(r#"{"café":1,"café":2}"#),
            Err(JsonError::RepeatedKey("café".into()))
        );
        // Different keys stay different.
        assert!(parse(r#"{"a":1,"A":2,"a ":3}"#).is_ok());
    }

    #[test]
    fn syntax_errors_are_reported_as_such() {
        for bad in [
            "",
            "{",
            "[1,]",
            r#"{"a":1,}"#,
            "01",
            "nul",
            "{'a':1}",
            "[1] x",
            "[1][2]",
            "{\"a\":1}\u{feff}",
        ] {
            assert!(
                matches!(parse(bad), Err(JsonError::Syntax(_))),
                "{bad:?}: {:?}",
                parse(bad)
            );
        }
        assert!(matches!(
            parse_bounded(b"\"\xff\"", MAX_BYTES, MAX_DEPTH),
            Err(JsonError::Syntax(_))
        ));
        // A byte order mark in front is not JSON for serde_json either.
        assert!(matches!(
            parse_bounded(b"\xef\xbb\xbf{}", MAX_BYTES, MAX_DEPTH),
            Err(JsonError::Syntax(_))
        ));
    }

    #[test]
    fn surrounding_whitespace_is_allowed() {
        assert_eq!(parse(" \n\t{\"a\":1}\r\n ").unwrap(), json!({"a": 1}));
    }

    #[test]
    fn the_first_refusal_wins() {
        // A repeated key before the deep part.
        let text = format!(r#"{{"a":1,"a":2,"b":{}}}"#, nested_arrays(40));
        assert_eq!(parse(&text), Err(JsonError::RepeatedKey("a".into())));
        // The deep part before the repeated key.
        let text = format!(r#"{{"b":{},"a":1,"a":2}}"#, nested_arrays(40));
        assert_eq!(parse(&text), Err(JsonError::TooDeep { max: 32 }));
    }

    #[test]
    fn each_call_reports_its_own_refusal() {
        assert_eq!(
            parse(r#"{"a":1,"a":2}"#),
            Err(JsonError::RepeatedKey("a".into()))
        );
        // No state leaks into the next call.
        assert!(parse(r#"{"a":1}"#).is_ok());
    }

    #[derive(Debug, Deserialize, PartialEq)]
    #[serde(deny_unknown_fields)]
    struct Sample {
        version: u32,
        name: String,
    }

    #[test]
    fn from_bounded_builds_a_typed_struct() {
        let ok: Sample =
            from_bounded(br#"{"version":1,"name":"n"}"#, MAX_BYTES, MAX_DEPTH).unwrap();
        assert_eq!(
            ok,
            Sample {
                version: 1,
                name: "n".into()
            }
        );
    }

    #[test]
    fn from_bounded_keeps_deny_unknown_fields() {
        let result: Result<Sample, _> = from_bounded(
            br#"{"version":1,"name":"n","extra":true}"#,
            MAX_BYTES,
            MAX_DEPTH,
        );
        assert!(matches!(result, Err(JsonError::Shape(_))), "{result:?}");
    }

    #[test]
    fn from_bounded_refuses_a_repeated_key_before_the_shape() {
        let result: Result<Sample, _> = from_bounded(
            br#"{"version":1,"version":2,"name":"n"}"#,
            MAX_BYTES,
            MAX_DEPTH,
        );
        assert_eq!(result, Err(JsonError::RepeatedKey("version".into())));
    }

    #[test]
    fn serde_json_alone_keeps_the_last_key() {
        // The reason this module exists.
        let value: Value = serde_json::from_str(r#"{"a":1,"a":2}"#).unwrap();
        assert_eq!(value["a"], json!(2));
    }
}
