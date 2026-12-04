//! Strict JSON parsing: serde_json's parser with a visitor of our own that
//! refuses duplicate keys and nesting deeper than [`MAX_DEPTH`].
//!
//! Objects land in a `BTreeMap` whatever serde_json's features are
//! (`preserve_order` would change `serde_json::Map`), so the later checks
//! do not depend on key order.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use serde_core::de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde_json::{Number, Value};

use crate::{Error, MAX_DEPTH};

/// A parsed JSON value.
#[derive(Debug)]
pub(crate) enum Node {
    Object(BTreeMap<String, Node>),
    Array(Vec<Node>),
    /// `null`, a bool, a number or a string.
    Scalar(Value),
}

/// What the visitor refused, beyond plain syntax errors.
#[derive(Debug, Clone)]
enum Refusal {
    TooDeep,
    DuplicateKey(String),
}

/// Parses `bytes` (the whole file) into a [`Node`].
pub(crate) fn parse(path: &Path, bytes: &[u8]) -> Result<Node, Error> {
    let refusal = Cell::new(None);
    let mut de = serde_json::Deserializer::from_slice(bytes);
    let seed = NodeSeed {
        depth: 1,
        key: String::new(),
        refusal: &refusal,
    };
    let result = seed
        .deserialize(&mut de)
        .and_then(|node| de.end().map(|()| node));
    match result {
        Ok(node) => Ok(node),
        Err(err) => {
            let (line, column) = (err.line(), err.column());
            Err(match refusal.take() {
                Some(Refusal::TooDeep) => Error::TooDeep {
                    path: path.to_owned(),
                    line,
                    column,
                },
                Some(Refusal::DuplicateKey(key)) => Error::DuplicateKey {
                    path: path.to_owned(),
                    key,
                    line,
                    column,
                },
                None => Error::InvalidJson {
                    path: path.to_owned(),
                    message: err.to_string(),
                    line,
                    column,
                },
            })
        }
    }
}

/// Deserializes one value at `depth` (the root object is 1); `key` is the
/// dotted key of the value, for duplicate-key messages.
struct NodeSeed<'a> {
    depth: usize,
    key: String,
    refusal: &'a Cell<Option<Refusal>>,
}

impl NodeSeed<'_> {
    fn refuse<E: de::Error>(&self, why: Refusal) -> E {
        self.refusal.set(Some(why));
        E::custom("refused")
    }

    fn child(&self, key: String) -> Self {
        NodeSeed {
            depth: self.depth + 1,
            key,
            refusal: self.refusal,
        }
    }
}

impl<'de> DeserializeSeed<'de> for NodeSeed<'_> {
    type Value = Node;

    fn deserialize<D: de::Deserializer<'de>>(self, deserializer: D) -> Result<Node, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for NodeSeed<'_> {
    type Value = Node;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Node, E> {
        Ok(Node::Scalar(Value::Null))
    }

    fn visit_bool<E: de::Error>(self, v: bool) -> Result<Node, E> {
        Ok(Node::Scalar(Value::Bool(v)))
    }

    fn visit_i64<E: de::Error>(self, v: i64) -> Result<Node, E> {
        Ok(Node::Scalar(Value::Number(v.into())))
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Node, E> {
        Ok(Node::Scalar(Value::Number(v.into())))
    }

    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Node, E> {
        Number::from_f64(v)
            .map(|n| Node::Scalar(Value::Number(n)))
            .ok_or_else(|| E::custom("number is not finite"))
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<Node, E> {
        Ok(Node::Scalar(Value::String(v.to_owned())))
    }

    fn visit_string<E: de::Error>(self, v: String) -> Result<Node, E> {
        Ok(Node::Scalar(Value::String(v)))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Node, A::Error> {
        if self.depth > MAX_DEPTH {
            return Err(self.refuse(Refusal::TooDeep));
        }
        let mut items = Vec::new();
        while let Some(item) = seq.next_element_seed(self.child(self.key.clone()))? {
            items.push(item);
        }
        Ok(Node::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Node, A::Error> {
        if self.depth > MAX_DEPTH {
            return Err(self.refuse(Refusal::TooDeep));
        }
        let mut out = BTreeMap::new();
        while let Some(part) = map.next_key::<String>()? {
            let key = if self.key.is_empty() {
                part.clone()
            } else {
                format!("{}.{part}", self.key)
            };
            if out.contains_key(&part) {
                return Err(self.refuse(Refusal::DuplicateKey(key)));
            }
            let value = map.next_value_seed(self.child(key))?;
            out.insert(part, value);
        }
        Ok(Node::Object(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(bytes: &[u8]) -> &'static str {
        match parse(Path::new("/etc/x"), bytes) {
            Ok(_) => "ok",
            Err(e) => e.code(),
        }
    }

    #[test]
    fn depth_counts_objects_and_arrays_from_the_root() {
        let nest = |n: usize| "[".repeat(n - 1) + "{}" + &"]".repeat(n - 1);
        assert_eq!(code(nest(8).as_bytes()), "ok");
        assert_eq!(code(nest(9).as_bytes()), "too_deep");
        // A deep nest stops at our limit, far below serde_json's own.
        assert_eq!(code(nest(10_000).as_bytes()), "too_deep");
    }

    #[test]
    fn duplicate_keys_compare_unescaped() {
        assert_eq!(code(br#"{"a": 1, "a": 2}"#), "duplicate_key");
        match parse(Path::new("/etc/x"), br#"{"s": {"x": 1, "x": 2}}"#) {
            Err(Error::DuplicateKey { key, .. }) => assert_eq!(key, "s.x"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn syntax_and_trailing_data() {
        assert_eq!(code(b"{} {}"), "invalid_json");
        assert_eq!(code(b"\xef\xbb\xbf{}"), "invalid_json");
        assert_eq!(code(b"{\"a\": \"\xff\"}"), "invalid_json");
        assert_eq!(code(br#"{"a": "\ud800"}"#), "invalid_json");
        assert_eq!(code(b""), "invalid_json");
        assert_eq!(code(b" {}\n"), "ok");
    }
}
