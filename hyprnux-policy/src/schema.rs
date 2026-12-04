//! The keys a locks file may pin, and the check of a parsed file against
//! them.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;

use serde_json::Value;

use crate::parse::Node;
use crate::{Error, MAX_DEPTH};

/// The type of a lockable key's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LeafType {
    /// `true` or `false`.
    Bool,
    /// A JSON integer literal (no fraction, no exponent) that fits `i64` or
    /// `u64`.
    Integer,
    /// Any JSON number, integer or not.
    Number,
    /// A JSON string.
    String,
    /// A JSON array whose items are all strings (empty allowed).
    StringArray,
}

impl LeafType {
    /// The snake_case name: `bool`, `integer`, `number`, `string`,
    /// `string_array`.
    pub fn name(self) -> &'static str {
        match self {
            LeafType::Bool => "bool",
            LeafType::Integer => "integer",
            LeafType::Number => "number",
            LeafType::String => "string",
            LeafType::StringArray => "string_array",
        }
    }

    /// The type for a [`name`](Self::name), if any.
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "bool" => LeafType::Bool,
            "integer" => LeafType::Integer,
            "number" => LeafType::Number,
            "string" => LeafType::String,
            "string_array" => LeafType::StringArray,
            _ => return None,
        })
    }

    pub(crate) fn description(self) -> &'static str {
        match self {
            LeafType::Bool => "true or false",
            LeafType::Integer => "a whole number",
            LeafType::Number => "a number",
            LeafType::String => "a string",
            LeafType::StringArray => "an array of strings",
        }
    }

    /// How many container levels the leaf adds below its object.
    fn extra_depth(self) -> usize {
        match self {
            LeafType::StringArray => 1,
            _ => 0,
        }
    }
}

/// Why a [`Schema`] could not be built. A programming error in the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SchemaError {
    /// The key is empty, or has an empty part (`a..b`, `.a`, `a.`).
    InvalidKey(String),
    /// The key is given twice.
    Duplicate(String),
    /// One key is a branch of the other (`a` and `a.b`): it cannot be both a
    /// value and an object.
    Conflict(String, String),
    /// The key nests deeper than a locks file may (see [`MAX_DEPTH`]).
    TooDeep(String),
}

impl fmt::Display for SchemaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SchemaError::InvalidKey(k) => write!(f, "schema key \"{k}\" has an empty part"),
            SchemaError::Duplicate(k) => write!(f, "schema key \"{k}\" is given twice"),
            SchemaError::Conflict(a, b) => {
                write!(
                    f,
                    "schema keys \"{a}\" and \"{b}\": one is a branch of the other"
                )
            }
            SchemaError::TooDeep(k) => {
                write!(f, "schema key \"{k}\" nests deeper than {MAX_DEPTH} levels")
            }
        }
    }
}

impl std::error::Error for SchemaError {}

/// The lockable keys: dotted full key (from the config root) → value type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schema {
    leaves: BTreeMap<String, LeafType>,
    branches: BTreeSet<String>,
}

impl Schema {
    /// Builds a schema from `(dotted key, type)` pairs, e.g.
    /// `("sources.aur.enabled", LeafType::Bool)`.
    pub fn new<I, K>(entries: I) -> Result<Self, SchemaError>
    where
        I: IntoIterator<Item = (K, LeafType)>,
        K: Into<String>,
    {
        let mut leaves = BTreeMap::new();
        let mut branches = BTreeSet::new();
        for (key, ty) in entries {
            let key: String = key.into();
            let parts: Vec<&str> = key.split('.').collect();
            if parts.iter().any(|p| p.is_empty()) {
                return Err(SchemaError::InvalidKey(key));
            }
            // The root object is level 1, each part one more level.
            if parts.len() + ty.extra_depth() > MAX_DEPTH {
                return Err(SchemaError::TooDeep(key));
            }
            for end in 1..parts.len() {
                branches.insert(parts[..end].join("."));
            }
            if leaves.insert(key.clone(), ty).is_some() {
                return Err(SchemaError::Duplicate(key));
            }
        }
        if let Some(both) = branches.iter().find(|b| leaves.contains_key(*b)) {
            let child = leaves
                .keys()
                .find(|k| {
                    k.starts_with(both.as_str()) && k.as_bytes().get(both.len()) == Some(&b'.')
                })
                .cloned()
                .unwrap_or_default();
            return Err(SchemaError::Conflict(both.clone(), child));
        }
        Ok(Schema { leaves, branches })
    }

    /// The type of a lockable key, if it is one.
    pub fn leaf(&self, key: &str) -> Option<LeafType> {
        self.leaves.get(key).copied()
    }

    /// Every lockable key and its type, in key order.
    pub fn leaves(&self) -> impl Iterator<Item = (&str, LeafType)> {
        self.leaves.iter().map(|(k, t)| (k.as_str(), *t))
    }

    fn is_branch(&self, key: &str) -> bool {
        self.branches.contains(key)
    }

    /// Checks a parsed file and flattens it. Objects are walked in key
    /// order, so the first error reported does not depend on the file's
    /// key order.
    pub(crate) fn flatten(
        &self,
        path: &Path,
        root: Node,
    ) -> Result<BTreeMap<String, Value>, Error> {
        let Node::Object(map) = root else {
            return Err(Error::NotAnObject {
                path: path.to_owned(),
                key: String::new(),
            });
        };
        let mut out = BTreeMap::new();
        self.walk(path, "", map, &mut out)?;
        Ok(out)
    }

    fn walk(
        &self,
        path: &Path,
        prefix: &str,
        map: BTreeMap<String, Node>,
        out: &mut BTreeMap<String, Value>,
    ) -> Result<(), Error> {
        for (part, node) in map {
            let key = if prefix.is_empty() {
                part.clone()
            } else {
                format!("{prefix}.{part}")
            };
            // A part with a dot would make `{"a.b": 1}` read as `{"a": {"b": 1}}`.
            if part.is_empty() || part.contains('.') {
                return Err(Error::UnknownKey {
                    path: path.to_owned(),
                    key,
                });
            }
            match node {
                Node::Object(child) => {
                    if self.is_branch(&key) {
                        self.walk(path, &key, child, out)?;
                    } else if let Some(expected) = self.leaf(&key) {
                        return Err(Error::WrongType {
                            path: path.to_owned(),
                            key,
                            expected,
                        });
                    } else {
                        return Err(Error::UnknownKey {
                            path: path.to_owned(),
                            key,
                        });
                    }
                }
                other => {
                    if let Some(expected) = self.leaf(&key) {
                        let Some(value) = other.into_leaf(expected) else {
                            return Err(Error::WrongType {
                                path: path.to_owned(),
                                key,
                                expected,
                            });
                        };
                        out.insert(key, value);
                    } else if self.is_branch(&key) {
                        return Err(Error::NotAnObject {
                            path: path.to_owned(),
                            key,
                        });
                    } else {
                        return Err(Error::UnknownKey {
                            path: path.to_owned(),
                            key,
                        });
                    }
                }
            }
        }
        Ok(())
    }
}

impl Node {
    /// The value, if it has the type `ty`.
    fn into_leaf(self, ty: LeafType) -> Option<Value> {
        match (ty, self) {
            (LeafType::Bool, Node::Scalar(v @ Value::Bool(_))) => Some(v),
            (LeafType::Integer, Node::Scalar(Value::Number(n))) if n.is_i64() || n.is_u64() => {
                Some(Value::Number(n))
            }
            (LeafType::Number, Node::Scalar(v @ Value::Number(_))) => Some(v),
            (LeafType::String, Node::Scalar(v @ Value::String(_))) => Some(v),
            (LeafType::StringArray, Node::Array(items)) => items
                .into_iter()
                .map(|item| match item {
                    Node::Scalar(v @ Value::String(_)) => Some(v),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()
                .map(Value::Array),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_rejects_bad_keys() {
        assert_eq!(
            Schema::new([("a..b", LeafType::Bool)]),
            Err(SchemaError::InvalidKey("a..b".into()))
        );
        assert_eq!(
            Schema::new([("", LeafType::Bool)]),
            Err(SchemaError::InvalidKey("".into()))
        );
        assert_eq!(
            Schema::new([("a", LeafType::Bool), ("a", LeafType::Bool)]),
            Err(SchemaError::Duplicate("a".into()))
        );
        assert_eq!(
            Schema::new([("a.b", LeafType::Bool), ("a", LeafType::Bool)]),
            Err(SchemaError::Conflict("a".into(), "a.b".into()))
        );
        assert_eq!(
            Schema::new([("a.b.c.d.e.f.g.h", LeafType::StringArray)]),
            Err(SchemaError::TooDeep("a.b.c.d.e.f.g.h".into()))
        );
        assert!(Schema::new([("a.b.c.d.e.f.g.h", LeafType::Bool)]).is_ok());
        assert_eq!(
            Schema::new([("a.b.c.d.e.f.g.h.i", LeafType::Bool)]),
            Err(SchemaError::TooDeep("a.b.c.d.e.f.g.h.i".into()))
        );
    }

    #[test]
    fn leaf_type_names_round_trip() {
        for ty in [
            LeafType::Bool,
            LeafType::Integer,
            LeafType::Number,
            LeafType::String,
            LeafType::StringArray,
        ] {
            assert_eq!(LeafType::from_name(ty.name()), Some(ty));
        }
        assert_eq!(LeafType::from_name("object"), None);
    }
}
