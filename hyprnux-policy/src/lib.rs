#![doc = include_str!("../README.md")]

// The shared vectors' runner names this crate as its users do.
#[cfg(feature = "test-data")]
extern crate self as hyprnux_policy;

#[cfg(feature = "attestation")]
pub mod attestation;
mod error;
mod parse;
mod schema;
#[cfg(feature = "test-data")]
pub mod test_data;
mod trust;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

pub use error::Error;
pub use schema::{LeafType, Schema, SchemaError};
pub use trust::{
    effective_uid, owned_and_not_writable, owned_checkout, read_capped, read_trusted,
    validate_path, CheckoutLevel, CheckoutReason, CheckoutUntrusted, Ownership, Trust, Untrusted,
    GROUP_OTHER_WRITE, GROUP_WRITE, MANIFESTS_DIR, OTHER_WRITE,
};

/// The largest locks file accepted, in bytes (64 KiB).
pub const MAX_FILE_SIZE: u64 = 64 * 1024;

/// The largest Settings page [`Trust::manifests`] accepts, in bytes
/// (256 KiB).
pub const MAX_MANIFEST_SIZE: u64 = 256 * 1024;

/// The deepest nesting accepted: the top-level object is level 1, each
/// object or array inside adds one.
pub const MAX_DEPTH: usize = 8;

/// The locks read from a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Locks {
    /// The candidate the locks come from.
    pub source: PathBuf,
    /// Dotted full key → imposed value (empty when the file is `{}`).
    pub values: BTreeMap<String, Value>,
}

/// Reads the locks from the first candidate that exists.
///
/// `Ok(None)` when no candidate exists (or there are none). Every
/// candidate path is validated first, so a bad list is an error whatever
/// is on disk.
pub fn read_locks<P: AsRef<Path>>(
    candidates: &[P],
    schema: &Schema,
    trust: &Trust,
) -> Result<Option<Locks>, Error> {
    for path in candidates {
        validate_path(path.as_ref(), trust)?;
    }
    for path in candidates {
        let path = path.as_ref();
        let Some(bytes) = trust::read_validated(path, trust)? else {
            continue;
        };
        let node = parse::parse(path, &bytes)?;
        let values = schema.flatten(path, node)?;
        return Ok(Some(Locks {
            source: path.to_owned(),
            values,
        }));
    }
    Ok(None)
}
