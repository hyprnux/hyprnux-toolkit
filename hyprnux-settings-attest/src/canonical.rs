//! Canonical JSON: RFC 8785 (JSON Canonicalization Scheme)
//! restricted to a profile without `null`, without negative or fractional
//! numbers, and with ASCII keys only, so the bytes are the same natively and
//! in WebAssembly without a floating-point formatter.
//!
//! [`to_canonical`] writes a value; [`parse_canonical`] reads a file and
//! refuses it unless it is, byte for byte, the canonical form of the value
//! it parses to (there is no second chance after re-serializing).

use serde_json::Value;

/// The largest integer of the profile: 2^53 − 1.
pub const MAX_INTEGER: u64 = (1 << 53) - 1;

/// Why a value has no canonical form, or bytes are not one.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CanonicalError {
    /// The bytes are not JSON (or not UTF-8).
    #[error("not JSON: {0}")]
    Syntax(String),
    /// `null` is not part of the profile.
    #[error("null is not allowed")]
    Null,
    /// A negative, fractional or exponent number, or one above 2^53 − 1.
    #[error("the number {0} is not an integer from 0 to 2^53 - 1")]
    Number(String),
    /// An object key with a character outside ASCII.
    #[error("the key {0:?} is not ASCII")]
    NonAsciiKey(String),
    /// The bytes parse, but are not the canonical form of what they hold
    /// (whitespace, key order, an escape, a duplicate key, a newline…).
    #[error("not in canonical form")]
    NotCanonical,
}

/// The canonical bytes of `value`.
pub fn to_canonical(value: &Value) -> Result<Vec<u8>, CanonicalError> {
    let mut out = Vec::new();
    write_value(value, &mut out)?;
    Ok(out)
}

/// The largest document of the profile read here: the revocation list's
/// cap (1 MiB), the largest of the standard's signed documents.
const MAX_DOCUMENT_BYTES: usize = 1 << 20;

/// Parses `bytes`, which must be exactly the canonical form of the value
/// they hold. The parse is bounded: a repeated key is refused,
/// as a document that is not canonical, and nesting past
/// [`crate::json::MAX_DEPTH`] levels is a syntax error.
pub fn parse_canonical(bytes: &[u8]) -> Result<Value, CanonicalError> {
    let value = crate::json::parse_bounded(bytes, MAX_DOCUMENT_BYTES, crate::json::MAX_DEPTH)
        .map_err(|error| match error {
            crate::json::JsonError::RepeatedKey(_) => CanonicalError::NotCanonical,
            other => CanonicalError::Syntax(other.to_string()),
        })?;
    if to_canonical(&value)? != bytes {
        return Err(CanonicalError::NotCanonical);
    }
    Ok(value)
}

fn write_value(value: &Value, out: &mut Vec<u8>) -> Result<(), CanonicalError> {
    match value {
        Value::Null => return Err(CanonicalError::Null),
        Value::Bool(true) => out.extend_from_slice(b"true"),
        Value::Bool(false) => out.extend_from_slice(b"false"),
        Value::Number(number) => match number.as_u64() {
            Some(n) if n <= MAX_INTEGER => out.extend_from_slice(n.to_string().as_bytes()),
            _ => return Err(CanonicalError::Number(number.to_string())),
        },
        Value::String(text) => write_string(text, out),
        Value::Array(items) => {
            out.push(b'[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                write_value(item, out)?;
            }
            out.push(b']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            if let Some(key) = keys.iter().find(|key| !key.is_ascii()) {
                return Err(CanonicalError::NonAsciiKey((*key).clone()));
            }
            // RFC 8785 §3.2.3 sorts by UTF-16 code units: for ASCII keys,
            // byte order.
            keys.sort_unstable_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
            out.push(b'{');
            for (i, key) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                write_string(key, out);
                out.push(b':');
                write_value(&map[key], out)?;
            }
            out.push(b'}');
        }
    }
    Ok(())
}

/// RFC 8785 §3.2.2.2: the two-character escapes, `\u00xx` (lowercase hex)
/// for the other control characters, every other character as its UTF-8
/// bytes. No Unicode normalization.
fn write_string(text: &str, out: &mut Vec<u8>) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    out.push(b'"');
    for &byte in text.as_bytes() {
        match byte {
            b'"' => out.extend_from_slice(b"\\\""),
            b'\\' => out.extend_from_slice(b"\\\\"),
            0x08 => out.extend_from_slice(b"\\b"),
            0x09 => out.extend_from_slice(b"\\t"),
            0x0a => out.extend_from_slice(b"\\n"),
            0x0c => out.extend_from_slice(b"\\f"),
            0x0d => out.extend_from_slice(b"\\r"),
            0x00..=0x1f => {
                out.extend_from_slice(b"\\u00");
                out.push(HEX[usize::from(byte >> 4)]);
                out.push(HEX[usize::from(byte & 0xf)]);
            }
            _ => out.push(byte),
        }
    }
    out.push(b'"');
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn canon(value: Value) -> String {
        String::from_utf8(to_canonical(&value).unwrap()).unwrap()
    }

    #[test]
    fn keys_are_sorted_by_bytes_at_every_level() {
        assert_eq!(
            canon(json!({"b": 1, "a": {"z": true, "Z": false, "_": []}, "A": "x"})),
            r#"{"A":"x","a":{"Z":false,"_":[],"z":true},"b":1}"#
        );
    }

    #[test]
    fn strings_escape_as_rfc_8785_says() {
        assert_eq!(
            canon(json!(
                "q\" b\\ \u{8}\t\n\u{c}\r \u{0}\u{1f} \u{7f} é ✓ 😀 \u{2028}"
            )),
            "\"q\\\" b\\\\ \\b\\t\\n\\f\\r \\u0000\\u001f \u{7f} é ✓ 😀 \u{2028}\""
        );
    }

    #[test]
    fn unicode_is_not_normalized() {
        // "é" precomposed and decomposed stay two different strings.
        let composed = canon(json!("\u{e9}"));
        let decomposed = canon(json!("e\u{301}"));
        assert_ne!(composed, decomposed);
        assert_eq!(decomposed.as_bytes(), b"\"e\xcc\x81\"");
    }

    #[test]
    fn integers_are_the_profile_ones() {
        assert_eq!(
            canon(json!([0, 1, 10, MAX_INTEGER])),
            "[0,1,10,9007199254740991]"
        );
        for bad in [json!(-1), json!(1.5), json!(MAX_INTEGER + 1), json!(1e3)] {
            assert!(
                matches!(to_canonical(&bad), Err(CanonicalError::Number(_))),
                "{bad}"
            );
        }
        assert_eq!(to_canonical(&json!({"a": null})), Err(CanonicalError::Null));
        assert_eq!(
            to_canonical(&json!({"é": 1})),
            Err(CanonicalError::NonAsciiKey("é".into()))
        );
    }

    #[test]
    fn parse_accepts_only_the_exact_bytes() {
        let good = br#"{"a":[1,"x"],"b":true}"#;
        assert_eq!(
            parse_canonical(good).unwrap(),
            json!({"a": [1, "x"], "b": true})
        );
        for bad in [
            &br#"{"b":true,"a":[1,"x"]}"#[..],
            br#"{"a": [1,"x"],"b":true}"#,
            b"{\"a\":[1,\"x\"],\"b\":true}\n",
            b"\xef\xbb\xbf{\"a\":1}",
            br#"{"a":1,"a":1}"#,
            br#"{"a":"\u0041"}"#,
            br#"{"a":"\/"}"#,
            br#"{"a":1.0}"#,
            br#"{"a":01}"#,
            br#"{"a":-0}"#,
            br#"{"a":1e0}"#,
        ] {
            assert!(
                parse_canonical(bad).is_err(),
                "{}",
                String::from_utf8_lossy(bad)
            );
        }
        assert!(matches!(
            parse_canonical(b"{\"a\":\"\xff\"}"),
            Err(CanonicalError::Syntax(_))
        ));
        assert!(matches!(
            parse_canonical(br#"{"a":"\ud800"}"#),
            Err(CanonicalError::Syntax(_))
        ));
        assert_eq!(parse_canonical(br#"{"a":null}"#), Err(CanonicalError::Null));
    }

    #[test]
    fn a_control_character_must_be_escaped_its_canonical_way() {
        assert!(parse_canonical(br#""\u001f""#).is_ok());
        assert!(parse_canonical(br#""\u001F""#).is_err());
        assert!(parse_canonical(br#""\n""#).is_ok());
        assert!(parse_canonical(br#""\u000a""#).is_err());
    }
}
