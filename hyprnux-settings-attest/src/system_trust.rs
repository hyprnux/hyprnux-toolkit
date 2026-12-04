//! The system bypass file, `/etc/hyprnux/settings-trust.json`: the pages an
//! administrator accepted for this computer, each pinned to its page
//! digest. Written only by the root helper's verbs, read by the helper and
//! by Settings, both through [`parse`], so a file one refuses the other
//! refuses too.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::documents::RevocationReason;
use crate::ids::{is_app_key, is_entry_page_id, is_reserved_key, Digest, Timestamp};
use crate::json::{from_bounded, JsonError};

/// The cap on the file: 1 MiB.
pub const MAX_BYTES: usize = 1 << 20;

/// The nesting bound: the file is `{apps: {key: {pages: {id: {…}}}}}`.
pub const MAX_DEPTH: usize = 8;

/// The file's `version`.
pub const VERSION: u32 = 1;

/// Where it lives.
pub const PATH: &str = "/etc/hyprnux/settings-trust.json";

/// One pin: the exact page an administrator accepted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Pin {
    /// When the pin was made (informative only).
    pub accepted_at: Timestamp,
    /// Whether the page was copied into
    /// `/etc/hyprnux/settings.d/unverified/` (`true`) or pinned where the
    /// system package put it (`false`).
    pub copy: bool,
    /// The full `pageDigest` the pin is of.
    pub digest: Digest,
    /// The revocation the administrator saw before pinning a revoked page:
    /// the pin opens the page again only while its verdict is
    /// still this very revocation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked: Option<RevocationReason>,
}

/// The pins of one app (or of one `folder:<package folder>`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppPins {
    /// By page id.
    pub pages: BTreeMap<String, Pin>,
}

/// The file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SystemTrust {
    /// Always [`VERSION`].
    pub version: u32,
    /// By app id, or `folder:<package folder>` for a version 0 page.
    pub apps: BTreeMap<String, AppPins>,
}

/// Why the file is refused. The root helper never rewrites a file it
/// refuses, and Settings treats every root bypass as off.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TrustFileError {
    /// Not bounded JSON of the file's shape (too big, too deep, a repeated
    /// key, an unknown field…).
    #[error("{0}")]
    Json(#[from] JsonError),
    /// A `version` this build does not know.
    #[error("version {0} is not known")]
    Version(u32),
    /// A key that is neither an app id nor `folder:<package folder>`.
    #[error("{0:?} is not an app key")]
    Key(String),
    /// A page id the verbs could not have written.
    #[error("{0:?} is not a page id")]
    Page(String),
}

impl Default for SystemTrust {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemTrust {
    /// A file with no pin.
    pub fn new() -> Self {
        SystemTrust {
            version: VERSION,
            apps: BTreeMap::new(),
        }
    }

    /// The pin of a page, for `key` (an app id or `folder:<name>`). A
    /// reserved key never has one, whatever the file says: Hyprnux's
    /// own apps are open to root by signature only.
    pub fn pin(&self, key: &str, page: &str) -> Option<&Pin> {
        if is_reserved_key(key) {
            return None;
        }
        self.apps.get(key)?.pages.get(page)
    }

    /// Whether `key` has any pin.
    pub fn has_app(&self, key: &str) -> bool {
        self.apps.contains_key(key)
    }

    /// Drops every pin of `key`, and the key itself.
    pub fn forget(&mut self, key: &str) -> bool {
        self.apps.remove(key).is_some()
    }

    /// Records a pin.
    pub fn set_pin(&mut self, key: &str, page: &str, pin: Pin) {
        self.apps
            .entry(key.to_string())
            .or_default()
            .pages
            .insert(page.to_string(), pin);
    }
}

/// Reads the file's bytes: at most [`MAX_BYTES`], [`MAX_DEPTH`] levels, no
/// repeated key, no unknown field, a known version, valid keys.
pub fn parse(bytes: &[u8]) -> Result<SystemTrust, TrustFileError> {
    let trust: SystemTrust = from_bounded(bytes, MAX_BYTES, MAX_DEPTH)?;
    if trust.version != VERSION {
        return Err(TrustFileError::Version(trust.version));
    }
    for (key, pins) in &trust.apps {
        if !is_app_key(key) {
            return Err(TrustFileError::Key(key.clone()));
        }
        if let Some(page) = pins.pages.keys().find(|page| !is_entry_page_id(page)) {
            return Err(TrustFileError::Page(page.clone()));
        }
    }
    Ok(trust)
}

/// The file's bytes: keys sorted, two-space indentation, a final newline.
/// What [`parse`] reads back is equal to `trust`.
pub fn format(trust: &SystemTrust) -> Vec<u8> {
    let mut bytes = serde_json::to_vec_pretty(trust).expect("the file's types serialize");
    bytes.push(b'\n');
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pin(copy: bool, revoked: Option<RevocationReason>) -> Pin {
        Pin {
            accepted_at: Timestamp::parse("2026-10-17T09:30:00Z").unwrap(),
            copy,
            digest: Digest::of(b"page"),
            revoked,
        }
    }

    #[test]
    fn a_file_round_trips_in_a_stable_form() {
        let mut trust = SystemTrust::new();
        trust.set_pin("com.example.zed", "wifi", pin(true, None));
        trust.set_pin(
            "com.example.app",
            "vpn",
            pin(false, Some(RevocationReason::Malicious)),
        );
        trust.set_pin("com.example.app", "dns", pin(true, None));
        trust.set_pin("folder:my-pages", "Keyboard.Layout", pin(true, None));
        let bytes = format(&trust);
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(text.ends_with("}\n"));
        // Keys come out sorted, `revoked` only where there is one.
        let app = text.find("com.example.app").unwrap();
        let zed = text.find("com.example.zed").unwrap();
        let folder = text.find("folder:my-pages").unwrap();
        assert!(app < zed && zed < folder);
        assert!(text.find("\"dns\"").unwrap() < text.find("\"vpn\"").unwrap());
        assert_eq!(text.matches("\"revoked\"").count(), 1);
        assert!(text.contains("\"revoked\": \"malicious\""));
        assert!(text.contains("\n  \"version\": 1,\n  \"apps\": {\n    \"com.example.app\": {"));
        assert_eq!(parse(&bytes).unwrap(), trust);
        // Writing it again gives the same bytes.
        assert_eq!(format(&parse(&bytes).unwrap()), bytes);
    }

    #[test]
    fn the_empty_file_is_valid() {
        let bytes = format(&SystemTrust::new());
        assert_eq!(bytes, b"{\n  \"version\": 1,\n  \"apps\": {}\n}\n");
        assert_eq!(parse(&bytes).unwrap(), SystemTrust::new());
    }

    #[test]
    fn a_reserved_key_never_has_a_pin() {
        let mut trust = SystemTrust::new();
        for key in ["org.hyprnux.settings", "hyprnux.x", "folder:hyprnux-pets"] {
            trust.set_pin(key, "page", pin(true, None));
            // The file parses (it is the administrator's) …
            assert!(parse(&format(&trust)).is_ok(), "{key}");
            // … and the pin is ignored.
            assert_eq!(trust.pin(key, "page"), None, "{key}");
        }
        trust.set_pin("com.example.app", "page", pin(true, None));
        assert!(trust.pin("com.example.app", "page").is_some());
        assert_eq!(trust.pin("com.example.app", "other"), None);
        assert_eq!(trust.pin("com.example.other", "page"), None);
    }

    #[test]
    fn what_is_refused() {
        let ok = |apps: &str| format!(r#"{{"version":1,"apps":{apps}}}"#);
        let page = r#"{"acceptedAt":"2026-10-17T09:30:00Z","copy":true,"digest":"0000000000000000000000000000000000000000000000000000000000000000"}"#;
        assert!(parse(ok("{}").as_bytes()).is_ok());
        assert!(parse(
            ok(&format!(
                r#"{{"com.example.app":{{"pages":{{"p":{page}}}}}}}"#
            ))
            .as_bytes()
        )
        .is_ok());
        let refused = [
            // Not the file's shape.
            r#"{"version":1}"#.to_string(),
            r#"{"apps":{}}"#.to_string(),
            r#"{"version":1,"apps":{},"extra":1}"#.to_string(),
            r#"{"version":2,"apps":{}}"#.to_string(),
            r#"{"version":0,"apps":{}}"#.to_string(),
            r#"[]"#.to_string(),
            String::new(),
            // A repeated key, at the top and deeper.
            r#"{"version":1,"version":1,"apps":{}}"#.to_string(),
            ok(&format!(
                r#"{{"com.example.app":{{"pages":{{"p":{page},"p":{page}}}}}}}"#
            )),
            ok(r#"{"com.example.app":{"pages":{}},"com.example.app":{"pages":{}}}"#),
            // Keys the verbs cannot have written.
            ok(r#"{"../x":{"pages":{}}}"#),
            ok(r#"{"folder:":{"pages":{}}}"#),
            ok(r#"{"folder:a/b":{"pages":{}}}"#),
            ok(r#"{"Com.Example":{"pages":{}}}"#),
            ok(&format!(
                r#"{{"com.example.app":{{"pages":{{"a/b":{page}}}}}}}"#
            )),
            ok(&format!(
                r#"{{"com.example.app":{{"pages":{{"":{page}}}}}}}"#
            )),
            ok(&format!(
                r#"{{"com.example.app":{{"pages":{{"builtin-avahi":{page}}}}}}}"#
            )),
            // A pin that is not one.
            ok(
                r#"{"com.example.app":{"pages":{"p":{"acceptedAt":"x","copy":true,"digest":"0"}}}}"#,
            ),
            ok(r#"{"com.example.app":{"pages":{"p":{"copy":true}}}}"#),
            ok(&format!(
                r#"{{"com.example.app":{{"pages":{{"p":{}}}}}}}"#,
                page.replace("true", "\"yes\"")
            )),
            ok(&format!(
                r#"{{"com.example.app":{{"pages":{{"p":{}}}}}}}"#,
                page.replace("}", r#","revoked":"bogus"}"#)
            )),
            ok(&format!(
                r#"{{"com.example.app":{{"pages":{{"p":{}}}}}}}"#,
                page.replace("}", r#","extra":1}"#)
            )),
            ok(r#"{"com.example.app":{}}"#),
            ok(r#"{"com.example.app":{"pages":{},"x":1}}"#),
        ];
        for text in refused {
            assert!(parse(text.as_bytes()).is_err(), "{text}");
        }
    }

    #[test]
    fn it_is_bounded() {
        let deep = format!(
            r#"{{"version":1,"apps":{}{}}}"#,
            "[".repeat(40),
            "]".repeat(40)
        );
        assert!(matches!(
            parse(deep.as_bytes()),
            Err(TrustFileError::Json(JsonError::TooDeep { .. }))
        ));
        let big = vec![b' '; MAX_BYTES + 1];
        assert!(matches!(
            parse(&big),
            Err(TrustFileError::Json(JsonError::TooLarge { .. }))
        ));
    }

    #[test]
    fn forgetting_drops_the_key() {
        let mut trust = SystemTrust::new();
        trust.set_pin("com.example.app", "a", pin(true, None));
        trust.set_pin("com.example.app", "b", pin(false, None));
        assert!(trust.has_app("com.example.app"));
        assert!(trust.forget("com.example.app"));
        assert!(!trust.forget("com.example.app"));
        assert_eq!(trust, SystemTrust::new());
    }
}
