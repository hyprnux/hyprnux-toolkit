//! The digest of the root helper's built-in table: one
//! function, called by the helper (`run-action`, over the table compiled
//! into it) and by Settings (over the same files it compiles in), so a
//! helper built from another tree is caught both in a debug build and in
//! the built package.
//!
//! The helper keeps the digest in its binary as the line
//! `run-action builtin table: <hex>` ([`witness`]); Settings and the release
//! check read that line back ([`find_witness`]).

use crate::ids::Digest;

/// What the witness line starts with.
pub const WITNESS_PREFIX: &str = "run-action builtin table: ";

/// One source's built-in root actions: its declaration file and the
/// scripts it binds.
#[derive(Debug, Clone, Copy)]
pub struct BuiltinEntry<'a> {
    /// The source's name (`avahi`, `loginScreen`, `locale`).
    pub source: &'a str,
    /// The declaration file's text (`{"app", "source", "actions"}`).
    pub actions_json: &'a str,
    /// The scripts the actions bind: file name and bytes.
    pub scripts: &'a [(&'a str, &'a [u8])],
}

/// The SHA-256 over the entries, sorted by source (and a source's scripts
/// by name), each laid out as `source NUL actions_json NUL` and, for each
/// script, `name NUL length NUL bytes NUL` (the length, in decimal, keeps
/// the layout unambiguous for binary bytes). The order the caller lists
/// them in does not matter.
pub fn builtin_digest(entries: &[BuiltinEntry<'_>]) -> Digest {
    let mut sorted: Vec<&BuiltinEntry<'_>> = entries.iter().collect();
    sorted.sort_by(|a, b| a.source.cmp(b.source));
    let mut bytes = Vec::new();
    for entry in sorted {
        bytes.extend_from_slice(entry.source.as_bytes());
        bytes.push(0);
        bytes.extend_from_slice(entry.actions_json.as_bytes());
        bytes.push(0);
        let mut scripts: Vec<&(&str, &[u8])> = entry.scripts.iter().collect();
        scripts.sort_by(|a, b| a.0.cmp(b.0));
        for (name, content) in scripts {
            bytes.extend_from_slice(name.as_bytes());
            bytes.push(0);
            bytes.extend_from_slice(content.len().to_string().as_bytes());
            bytes.push(0);
            bytes.extend_from_slice(content);
            bytes.push(0);
        }
    }
    Digest::of(&bytes)
}

/// The line the helper keeps in its binary for `digest`.
pub fn witness(digest: &Digest) -> String {
    format!("{WITNESS_PREFIX}{digest}")
}

/// The digest of the witness line in `binary` (a bounded read the caller
/// made): the first `run-action builtin table: <64 hex>` it holds. A
/// line with a malformed digest does not count.
pub fn find_witness(binary: &[u8]) -> Option<Digest> {
    let prefix = WITNESS_PREFIX.as_bytes();
    let mut from = 0;
    while let Some(at) = binary[from..]
        .windows(prefix.len())
        .position(|window| window == prefix)
    {
        let start = from + at + prefix.len();
        if let Some(hex) = binary.get(start..start + 64) {
            if let Some(digest) = std::str::from_utf8(hex)
                .ok()
                .and_then(|hex| Digest::parse(hex).ok())
            {
                return Some(digest);
            }
        }
        from = start;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCRIPT: &[u8] = b"#!/bin/sh\ntrue\n";

    fn entry<'a>(
        source: &'a str,
        json: &'a str,
        scripts: &'a [(&'a str, &'a [u8])],
    ) -> BuiltinEntry<'a> {
        BuiltinEntry {
            source,
            actions_json: json,
            scripts,
        }
    }

    #[test]
    fn the_digest_is_stable_and_order_free() {
        let a = [("a.sh", SCRIPT), ("b.sh", b"x".as_slice())];
        let b = [("b.sh", b"x".as_slice()), ("a.sh", SCRIPT)];
        let one = builtin_digest(&[entry("avahi", "{}", &a), entry("locale", "[]", &[])]);
        let two = builtin_digest(&[entry("locale", "[]", &[]), entry("avahi", "{}", &b)]);
        assert_eq!(one, two);
        // A fixed value: a change of layout is a change of the helper's
        // build check, so it is visible here.
        assert_eq!(
            one.to_string(),
            "6edb0a59a42fe50c6694d1f235387b4d44a641f963f8f15a95198df548be5b10"
        );
    }

    #[test]
    fn every_byte_counts() {
        let base = builtin_digest(&[entry("avahi", "{}", &[("a.sh", SCRIPT)])]);
        for other in [
            builtin_digest(&[entry("avahi2", "{}", &[("a.sh", SCRIPT)])]),
            builtin_digest(&[entry("avahi", "{ }", &[("a.sh", SCRIPT)])]),
            builtin_digest(&[entry("avahi", "{}", &[("b.sh", SCRIPT)])]),
            builtin_digest(&[entry("avahi", "{}", &[("a.sh", b"#!/bin/sh\nfalse\n")])]),
            builtin_digest(&[entry("avahi", "{}", &[])]),
            builtin_digest(&[]),
        ] {
            assert_ne!(base, other);
        }
    }

    #[test]
    fn the_layout_is_unambiguous() {
        // Moving a NUL between a script's name, length and bytes, or its
        // bytes into the next script, gives another digest.
        let one = builtin_digest(&[entry("s", "j", &[("a", b"b\0c\0d".as_slice())])]);
        let two = builtin_digest(&[entry(
            "s",
            "j",
            &[("a", b"b".as_slice()), ("c", b"d".as_slice())],
        )]);
        assert_ne!(one, two);
        let three = builtin_digest(&[entry("s", "j\0a", &[("b", b"".as_slice())])]);
        let four = builtin_digest(&[entry("s", "j", &[("a", b"b".as_slice())])]);
        assert_ne!(three, four);
    }

    #[test]
    fn the_witness_is_found_in_a_binary() {
        let digest = builtin_digest(&[entry("avahi", "{}", &[])]);
        let mut binary = b"\x7fELF....some bytes....".to_vec();
        binary.extend_from_slice(witness(&digest).as_bytes());
        binary.extend_from_slice(b"\0more bytes");
        assert_eq!(find_witness(&binary), Some(digest.clone()));
        // A malformed one before a good one is skipped.
        let mut with_bad =
            format!("{WITNESS_PREFIX}not a digest at all, not at all, not at all, no.")
                .into_bytes();
        with_bad.extend_from_slice(witness(&digest).as_bytes());
        assert_eq!(find_witness(&with_bad), Some(digest));
        assert_eq!(find_witness(b"no witness here"), None);
        assert_eq!(find_witness(WITNESS_PREFIX.as_bytes()), None);
        assert_eq!(find_witness(b""), None);
    }
}
