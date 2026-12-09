//! File content on the wire (spec 8.4.3): base64 (RFC 4648, standard
//! alphabet, padded) in a string, `null` for a file that does not exist.

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use serde_json::Value;

use crate::{Fault, MAX_FILE};

/// `bytes` as the `bytes` field carries them: `null` for a file that does
/// not exist. The caller checks [`MAX_FILE`] before it sends anything.
pub fn encode_bytes(bytes: Option<&[u8]>) -> Value {
    match bytes {
        None => Value::Null,
        Some(bytes) => Value::String(STANDARD.encode(bytes)),
    }
}

/// A `bytes` field read back: `None` for `null`. Refused: anything but a
/// string or `null`, text that is not canonical padded standard base64
/// (no line breaks, no URL alphabet, no missing or extra padding, no stray
/// bits), and content over [`MAX_FILE`] bytes.
pub fn decode_bytes(value: &Value) -> Result<Option<Vec<u8>>, Fault> {
    let text = match value {
        Value::Null => return Ok(None),
        Value::String(text) => text,
        _ => return Err(Fault::Bytes("neither a base64 string nor null".into())),
    };
    // Four characters for three bytes: a longer text can only decode to
    // more than the limit, so it is refused before it is decoded.
    if text.len() > MAX_FILE.div_ceil(3) * 4 {
        return Err(Fault::Bytes(format!("over {MAX_FILE} bytes")));
    }
    let bytes = STANDARD
        .decode(text)
        .map_err(|e| Fault::Bytes(format!("not padded standard base64: {e}")))?;
    if bytes.len() > MAX_FILE {
        return Err(Fault::Bytes(format!("over {MAX_FILE} bytes")));
    }
    Ok(Some(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_round_trip_and_null_is_a_missing_file() {
        for bytes in [&b""[..], b"a", b"ab", b"abc", b"key=1\n", &[0, 255, 10]] {
            assert_eq!(
                decode_bytes(&encode_bytes(Some(bytes))).unwrap().as_deref(),
                Some(bytes)
            );
        }
        assert_eq!(encode_bytes(None), Value::Null);
        assert_eq!(decode_bytes(&Value::Null).unwrap(), None);
    }

    #[test]
    fn only_canonical_padded_standard_base64_is_read() {
        for bad in [
            "YQ",
            "YQ=",
            "Y Q==",
            "YQ==\n",
            "-_8=",
            "YR==",
            "a2V5PTEK=",
            "!",
        ] {
            assert!(
                decode_bytes(&Value::from(bad)).is_err(),
                "{bad:?} must be refused"
            );
        }
        assert!(decode_bytes(&Value::from(1)).is_err());
        assert!(decode_bytes(&serde_json::json!(["YQ=="])).is_err());
    }

    #[test]
    fn content_over_the_file_limit_is_refused() {
        let at_limit = vec![b'x'; MAX_FILE];
        assert_eq!(
            decode_bytes(&encode_bytes(Some(&at_limit)))
                .unwrap()
                .map(|b| b.len()),
            Some(MAX_FILE)
        );
        let over = vec![b'x'; MAX_FILE + 1];
        assert!(decode_bytes(&encode_bytes(Some(&over))).is_err());
    }
}
