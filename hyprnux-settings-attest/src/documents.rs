//! The signed documents (attestation, delegation certificate, revocation
//! list) and the anchors' fingerprint files, each read by a strict parser:
//! the bytes must be canonical JSON, `type` must be, byte for byte, the
//! one string the reader expects (the exact type rule), and every field
//! must be known and of its grammar.

use std::fmt;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::canonical::{parse_canonical, CanonicalError, MAX_INTEGER};
use crate::capabilities::Class;
use crate::ids::{
    checked_string, is_written_path, AppId, AppVersion, Digest, Fingerprint, PageId, Timestamp,
    DAY_SECONDS,
};

/// Defines the `type` marker of a document: it serializes as `$value` and
/// deserializes only from exactly `$value`.
macro_rules! tag {
    ($(#[$doc:meta])* $name:ident, $value:literal) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
        pub struct $name;

        impl $name {
            /// The string this marker stands for.
            pub const VALUE: &'static str = $value;
        }

        impl ::serde::Serialize for $name {
            fn serialize<S: ::serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str($value)
            }
        }

        impl<'de> ::serde::Deserialize<'de> for $name {
            fn deserialize<D: ::serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let value = <String as ::serde::Deserialize>::deserialize(deserializer)?;
                if value == $value {
                    Ok($name)
                } else {
                    Err(::serde::de::Error::custom(format!(
                        "type {value:?} is not {:?}",
                        $value
                    )))
                }
            }
        }
    };
}
pub(crate) use tag;

tag!(
    /// The `type` of an attestation.
    AttestationTag,
    "org.hyprnux.settings.attestation/1"
);
tag!(
    /// The `type` of a delegation certificate.
    DelegationTag,
    "org.hyprnux.settings.delegation/1"
);
tag!(
    /// The `type` of the revocation list.
    RevocationsTag,
    "org.hyprnux.settings.revocations/1"
);

/// The largest attestation file: 16 KiB.
pub const ATTESTATION_CAP: usize = 16 << 10;
/// The largest detached signature: 16 KiB.
pub const SIGNATURE_CAP: usize = 16 << 10;
/// The largest delegation certificate: 64 KiB.
pub const DELEGATION_CAP: usize = 64 << 10;
/// The largest revocation list: 1 MiB.
pub const REVOCATIONS_CAP: usize = 1 << 20;

/// The longest life of an attestation and of a certificate: 365 days.
pub const MAX_LIFETIME_DAYS: i64 = 365;
/// The longest life of the `system`/`root` part of a page, and of a
/// certificate granting those classes: 90 days.
pub const MAX_ROOT_LIFETIME_DAYS: i64 = 90;
/// The longest life of a revocation list: 45 days.
pub const MAX_REVOCATIONS_LIFETIME_DAYS: i64 = 45;

/// Why a document was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DocumentError {
    /// Over its size cap.
    #[error("larger than {0} bytes")]
    TooLarge(usize),
    /// Not canonical JSON.
    #[error("not canonical JSON: {0}")]
    Canonical(#[from] CanonicalError),
    /// `type` is not the one this reader expects.
    #[error("type {found:?} where {expected:?} is expected")]
    Type {
        /// The type expected here.
        expected: &'static str,
        /// The type found (`None`: no string `type`).
        found: Option<String>,
    },
    /// A field is unknown, missing or not of its grammar.
    #[error("{0}")]
    Schema(String),
    /// The fields are each valid, but break a rule of the document.
    #[error("{0}")]
    Rule(String),
}

/// Reads a document of type `expected`: size, canonical bytes, exact
/// `type`, then the strict schema.
pub(crate) fn parse_typed<T: DeserializeOwned>(
    bytes: &[u8],
    expected: &'static str,
    cap: usize,
) -> Result<T, DocumentError> {
    if bytes.len() > cap {
        return Err(DocumentError::TooLarge(cap));
    }
    let value = parse_canonical(bytes)?;
    let found = value.get("type").and_then(|it| it.as_str());
    if found != Some(expected) {
        return Err(DocumentError::Type {
            expected,
            found: found.map(str::to_owned),
        });
    }
    serde_json::from_value(value).map_err(|e| DocumentError::Schema(e.to_string()))
}

/// A serial: a whole number from 1 to 2^53 − 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u64", into = "u64")]
pub struct Serial(u64);

impl Serial {
    /// The number.
    pub fn get(self) -> u64 {
        self.0
    }
}

impl TryFrom<u64> for Serial {
    type Error = String;
    fn try_from(value: u64) -> Result<Self, String> {
        if (1..=MAX_INTEGER).contains(&value) {
            Ok(Serial(value))
        } else {
            Err(format!("{value} is not a serial (1 to 2^53 - 1)"))
        }
    }
}

impl From<Serial> for u64 {
    fn from(serial: Serial) -> u64 {
        serial.0
    }
}

/// Characters a display string never holds: controls, bidirectional
/// overrides and marks, zero-width characters.
fn is_hidden_or_control(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{061c}'
                | '\u{200b}'..='\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{2069}'
                | '\u{feff}'
        )
}

fn is_display(value: &str, max: usize) -> bool {
    let count = value.chars().count();
    (1..=max).contains(&count) && !value.chars().any(is_hidden_or_control)
}

checked_string!(
    /// A publisher's display name: 1 to 64 characters, no
    /// control, bidirectional or zero-width character.
    DisplayName,
    "display name",
    |value| is_display(value, 64)
);

checked_string!(
    /// A revocation note: English text, 1 to 200 characters.
    Note,
    "note",
    |value| is_display(value, 200)
);

checked_string!(
    /// A pipeline label (`checks` version, model id): 1 to 128 printable
    /// ASCII characters without a space.
    Label,
    "label",
    |value| (1..=128).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_graphic())
);

checked_string!(
    /// A written path of a certificate's `writesWithin`.
    WrittenPath,
    "written path",
    is_written_path
);

checked_string!(
    /// The base64 (RFC 4648, standard alphabet, padded) of a binary
    /// OpenPGP transferable public key.
    Base64Key,
    "base64 key",
    |value| decode_base64(value).is_some_and(|bytes| !bytes.is_empty())
);

impl Base64Key {
    /// The key's bytes (what `gpgv` gets as its only keyring).
    pub fn bytes(&self) -> Vec<u8> {
        decode_base64(self.as_str()).unwrap_or_default()
    }
}

/// Strict base64 (RFC 4648 §4, padded, no line breaks, zero pad bits).
pub fn decode_base64(text: &str) -> Option<Vec<u8>> {
    fn sextet(byte: u8) -> Option<u32> {
        Some(u32::from(match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        }))
    }
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for (index, chunk) in bytes.chunks(4).enumerate() {
        let last = index + 1 == bytes.len() / 4;
        let pad = chunk.iter().rev().take_while(|b| **b == b'=').count();
        if pad > 2 || (pad > 0 && !last) {
            return None;
        }
        let mut word = 0u32;
        for &byte in &chunk[..4 - pad] {
            word = (word << 6) | sextet(byte)?;
        }
        word <<= 6 * pad as u32;
        let decoded = [(word >> 16) as u8, (word >> 8) as u8, word as u8];
        let keep = 3 - pad;
        // Pad bits must be zero, so one text stands for one byte string.
        if decoded[keep..].iter().any(|b| *b != 0) {
            return None;
        }
        out.extend_from_slice(&decoded[..keep]);
    }
    Some(out)
}

/// Whether `bytes` are exactly one binary OpenPGP signature packet (tag
/// 2), as a `.sig` file must be: not armored, not a
/// cleartext signature, no second packet. `gpgv` alone accepts an armored
/// signature, so the verifier checks this before running it.
pub fn is_single_signature_packet(bytes: &[u8]) -> bool {
    let at = |i: usize| bytes.get(i).copied().map(usize::from);
    let Some(first) = at(0) else {
        return false;
    };
    if first & 0x80 == 0 {
        return false;
    }
    let parsed = if first & 0x40 != 0 {
        // New format: the tag in the low six bits, then the length.
        let tag = first & 0x3f;
        match at(1) {
            Some(len) if len < 192 => Some((tag, 2, len)),
            Some(high) if high < 224 => at(2).map(|low| (tag, 3, ((high - 192) << 8) + low + 192)),
            Some(255) => (2..6)
                .map(at)
                .try_fold(0usize, |acc, b| b.map(|b| (acc << 8) | b))
                .map(|len| (tag, 6, len)),
            _ => None, // partial lengths: never one whole packet
        }
    } else {
        // Old format: the tag in bits 2 to 5, the length type in bits 0, 1.
        let tag = (first >> 2) & 0x0f;
        let width = match first & 0x03 {
            0 => 1,
            1 => 2,
            2 => 4,
            _ => return false, // indeterminate length
        };
        (1..=width)
            .map(at)
            .try_fold(0usize, |acc, b| b.map(|b| (acc << 8) | b))
            .map(|len| (tag, 1 + width, len))
    };
    parsed
        .is_some_and(|(tag, header, len)| tag == 2 && header.checked_add(len) == Some(bytes.len()))
}

/// Who signed an attestation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "SignerFields", into = "SignerFields")]
pub enum Signer {
    /// A Hyprnux anchor.
    Hyprnux,
    /// A delegated publisher.
    Delegated {
        /// The SHA-256 of its certificate file.
        delegation: Digest,
        /// Its namespace.
        publisher: AppId,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SignerFields {
    kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    delegation: Option<Digest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    publisher: Option<AppId>,
}

impl TryFrom<SignerFields> for Signer {
    type Error = String;
    fn try_from(fields: SignerFields) -> Result<Self, String> {
        match (fields.kind.as_str(), fields.delegation, fields.publisher) {
            ("hyprnux", None, None) => Ok(Signer::Hyprnux),
            ("delegated", Some(delegation), Some(publisher)) => Ok(Signer::Delegated {
                delegation,
                publisher,
            }),
            (kind, _, _) => Err(format!("signer of kind {kind:?} with the wrong fields")),
        }
    }
}

impl From<Signer> for SignerFields {
    fn from(signer: Signer) -> Self {
        match signer {
            Signer::Hyprnux => SignerFields {
                kind: "hyprnux".into(),
                delegation: None,
                publisher: None,
            },
            Signer::Delegated {
                delegation,
                publisher,
            } => SignerFields {
                kind: "delegated".into(),
                delegation: Some(delegation),
                publisher: Some(publisher),
            },
        }
    }
}

/// The pipeline of a Hyprnux attestation: the signing
/// service's review, or the package build that made it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Pipeline {
    /// The signing service's review of the page.
    Review(ReviewPipeline),
    /// The package build (`hyprnux-settings --attest`).
    Build(BuildPipeline),
}

impl Pipeline {
    /// The generation a revocation list's `pipelines` entry names: a
    /// review's only (a build has none).
    pub fn generation(&self) -> Option<Serial> {
        match self {
            Pipeline::Review(review) => Some(review.generation),
            Pipeline::Build(_) => None,
        }
    }
}

/// The signing service's review pipeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewPipeline {
    /// Its generation, revocable as a whole.
    pub generation: Serial,
    /// The version of the mechanical checks.
    pub checks: Label,
    /// The two models of the two passes.
    pub models: [Label; 2],
    /// The digest of the instruction set.
    pub prompts: Digest,
}

checked_string!(
    /// The tool and its version that made a build attestation
    /// (`hyprnux-settings --attest 0.1.0`): 1 to 128 printable ASCII
    /// characters, spaces included.
    Tool,
    "tool",
    |value| (1..=128).contains(&value.len()) && value.bytes().all(|b| (0x20..0x7f).contains(&b))
);

checked_string!(
    /// A package name (pacman's grammar): `^[a-z0-9@_+][a-z0-9@._+-]{0,127}$`.
    PackageName,
    "package name",
    |value| {
        let bytes = value.as_bytes();
        (1..=128).contains(&bytes.len())
            && !matches!(bytes[0], b'.' | b'-')
            && bytes
                .iter()
                .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'@' | b'.' | b'_' | b'+' | b'-'))
    }
);

/// The package a build attestation was made in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuiltPackage {
    /// Its name.
    pub name: PackageName,
    /// Its version (the attestation's `appVersion`).
    pub version: AppVersion,
}

/// The package build that made an attestation: the tool, the
/// package, the SHA-256 of the page and of every helper it pins, the time.
/// No model and no instructions: nothing reviewed it but the build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildPipeline {
    /// `hyprnux-settings --attest <version>`.
    pub tool: Tool,
    /// The package, its name and version.
    pub package: BuiltPackage,
    /// The page's SHA-256: its page digest, equal to `pageDigest`.
    pub page: Digest,
    /// Every helper the page pins (a `stream`'s, a `program`'s with a
    /// `sha256`): its path as written to its SHA-256.
    pub helpers: std::collections::BTreeMap<String, Digest>,
    /// When it was made: the attestation's `issued`.
    pub timestamp: Timestamp,
}

/// A page attestation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Attestation {
    /// `org.hyprnux.settings.attestation/1`.
    #[serde(rename = "type")]
    pub doc_type: AttestationTag,
    /// The page's app.
    pub app: AppId,
    /// The page's id.
    pub page_id: PageId,
    /// The digest of the page body.
    pub page_digest: Digest,
    /// The hash of the manifest.
    pub manifest_sha256: Digest,
    /// The page's class.
    pub class: Class,
    /// The app version signed for.
    pub app_version: AppVersion,
    /// Grows with each attestation of (`app`, `pageId`).
    pub serial: Serial,
    /// When it was signed.
    pub issued: Timestamp,
    /// When it stops counting.
    pub expires: Timestamp,
    /// When its `system` and `root` items stop counting (only with those
    /// classes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_expires: Option<Timestamp>,
    /// Who signed it.
    pub signer: Signer,
    /// The pipeline (only with a Hyprnux signer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pipeline: Option<Pipeline>,
}

impl Attestation {
    /// Reads an attestation file.
    pub fn parse(bytes: &[u8]) -> Result<Self, DocumentError> {
        parse_typed(bytes, AttestationTag::VALUE, ATTESTATION_CAP)
    }
}

/// The publisher a certificate is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Publisher {
    /// The registered publisher.
    pub id: AppId,
    /// Its display name.
    pub name: DisplayName,
}

/// The publisher's signing key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DelegatedKey {
    /// The signing key's fingerprint.
    pub fingerprint: Fingerprint,
    /// Its primary key's fingerprint.
    pub primary: Fingerprint,
    /// The transferable public key.
    pub openpgp: Base64Key,
}

/// A delegation certificate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Delegation {
    /// `org.hyprnux.settings.delegation/1`.
    #[serde(rename = "type")]
    pub doc_type: DelegationTag,
    /// Grows with each certificate of the namespace.
    pub serial: Serial,
    /// The publisher.
    pub publisher: Publisher,
    /// The apps it covers: this id and below.
    pub namespace: AppId,
    /// The publisher's key.
    pub key: DelegatedKey,
    /// What the publisher's pages may hold: sorted, unique, non-empty.
    pub classes: Vec<Class>,
    /// Where they may write (required and non-empty with `system` or
    /// `root`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writes_within: Option<Vec<WrittenPath>>,
    /// The longest life of an attestation it signs, in days.
    pub max_attestation_lifetime_days: u64,
    /// When it was issued.
    pub issued: Timestamp,
    /// When it stops counting.
    pub expires: Timestamp,
}

fn sorted_unique<T: Ord>(items: &[T]) -> bool {
    items.windows(2).all(|pair| pair[0] < pair[1])
}

impl Delegation {
    /// Reads a certificate file, with its own rules.
    pub fn parse(bytes: &[u8]) -> Result<Self, DocumentError> {
        let delegation: Delegation = parse_typed(bytes, DelegationTag::VALUE, DELEGATION_CAP)?;
        delegation.check().map_err(DocumentError::Rule)?;
        Ok(delegation)
    }

    /// Whether it grants `system` or `root`.
    pub fn grants_admin(&self) -> bool {
        self.classes.iter().any(|class| class.is_admin())
    }

    /// The paths of `writesWithin` (none when absent).
    pub fn writes_within(&self) -> &[WrittenPath] {
        self.writes_within.as_deref().unwrap_or_default()
    }

    fn check(&self) -> Result<(), String> {
        if !self.publisher.id.covers(self.namespace.as_str()) {
            return Err("namespace is not the publisher's id nor below it".into());
        }
        if self.key.fingerprint == self.key.primary {
            return Err("the signing key must be a subkey, not the primary".into());
        }
        // Sorted as the canonical form sorts strings: by bytes of the names
        // (`readOnly`, `root`, `system`, `user`).
        let names: Vec<&str> = self.classes.iter().map(|class| class.name()).collect();
        if names.is_empty() || !sorted_unique(&names) {
            return Err("classes must be sorted, unique and non-empty".into());
        }
        if !sorted_unique(self.writes_within()) {
            return Err("writesWithin must be sorted and unique".into());
        }
        let admin = self.grants_admin();
        if admin && self.writes_within().is_empty() {
            return Err("writesWithin is required with system or root".into());
        }
        let max_days = if admin {
            MAX_ROOT_LIFETIME_DAYS
        } else {
            MAX_LIFETIME_DAYS
        };
        if !(1..=max_days as u64).contains(&self.max_attestation_lifetime_days) {
            return Err(format!(
                "maxAttestationLifetimeDays must be 1 to {max_days}"
            ));
        }
        let life = self.expires.seconds() - self.issued.seconds();
        if life <= 0 || life > max_days * DAY_SECONDS {
            return Err(format!(
                "expires must be after issued, at most {max_days} days"
            ));
        }
        Ok(())
    }
}

/// Why something was revoked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RevocationReason {
    /// Its signing key was exposed.
    KeyCompromise,
    /// It does something harmful.
    Malicious,
    /// This version has a security flaw.
    Vulnerable,
    /// A newer version replaces it.
    Superseded,
    /// It was checked by a faulty verification.
    PipelineDefect,
    /// Its publisher is no longer accepted.
    PublisherRemoved,
    /// See the details.
    Other,
}

impl RevocationReason {
    /// Every reason, in declaration order.
    pub const ALL: [RevocationReason; 7] = [
        RevocationReason::KeyCompromise,
        RevocationReason::Malicious,
        RevocationReason::Vulnerable,
        RevocationReason::Superseded,
        RevocationReason::PipelineDefect,
        RevocationReason::PublisherRemoved,
        RevocationReason::Other,
    ];

    /// The reason as the standard writes it (`key-compromise`): the word of
    /// the revocation list, the trust file's `revoked` and the root helper's
    /// `revoked-<reason>` entry token.
    pub fn name(self) -> &'static str {
        match self {
            RevocationReason::KeyCompromise => "key-compromise",
            RevocationReason::Malicious => "malicious",
            RevocationReason::Vulnerable => "vulnerable",
            RevocationReason::Superseded => "superseded",
            RevocationReason::PipelineDefect => "pipeline-defect",
            RevocationReason::PublisherRemoved => "publisher-removed",
            RevocationReason::Other => "other",
        }
    }

    /// The reason a word names (the inverse of [`Self::name`]).
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|reason| reason.name() == name)
    }
}

/// An entry naming a digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DigestEntry {
    /// The digest.
    pub digest: Digest,
    /// Why.
    pub reason: RevocationReason,
    /// English text for Advanced and the log.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<Note>,
}

/// An entry naming every attestation of a page below a serial.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SerialFloor {
    /// The page's app.
    pub app: AppId,
    /// The page's id.
    pub page_id: PageId,
    /// Every serial below this one is revoked.
    pub below: Serial,
    /// Why.
    pub reason: RevocationReason,
    /// English text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<Note>,
}

/// An entry naming a signing key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyEntry {
    /// The signing key's fingerprint.
    pub fingerprint: Fingerprint,
    /// Why.
    pub reason: RevocationReason,
    /// English text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<Note>,
}

/// An entry naming a pipeline generation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PipelineEntry {
    /// The generation.
    pub generation: Serial,
    /// Why.
    pub reason: RevocationReason,
    /// English text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<Note>,
}

/// The revocation list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Revocations {
    /// `org.hyprnux.settings.revocations/1`.
    #[serde(rename = "type")]
    pub doc_type: RevocationsTag,
    /// Grows with each list.
    pub serial: Serial,
    /// When it was issued.
    pub issued: Timestamp,
    /// When it goes stale.
    pub expires: Timestamp,
    /// Attestation files, by digest.
    pub attestations: Vec<DigestEntry>,
    /// Page bodies, by `pageDigest`.
    pub pages: Vec<DigestEntry>,
    /// Serial floors per page.
    pub serial_floors: Vec<SerialFloor>,
    /// Certificate files, by digest.
    pub delegations: Vec<DigestEntry>,
    /// Signing keys.
    pub keys: Vec<KeyEntry>,
    /// Pipeline generations.
    pub pipelines: Vec<PipelineEntry>,
}

impl Revocations {
    /// Reads the revocation list, with its own rules.
    pub fn parse(bytes: &[u8]) -> Result<Self, DocumentError> {
        let list: Revocations = parse_typed(bytes, RevocationsTag::VALUE, REVOCATIONS_CAP)?;
        list.check().map_err(DocumentError::Rule)?;
        Ok(list)
    }

    fn check(&self) -> Result<(), String> {
        let digests = |entries: &[DigestEntry]| {
            sorted_unique(&entries.iter().map(|e| &e.digest).collect::<Vec<_>>())
        };
        let ordered = digests(&self.attestations)
            && digests(&self.pages)
            && digests(&self.delegations)
            && sorted_unique(
                &self
                    .serial_floors
                    .iter()
                    .map(|e| (&e.app, &e.page_id))
                    .collect::<Vec<_>>(),
            )
            && sorted_unique(&self.keys.iter().map(|e| &e.fingerprint).collect::<Vec<_>>())
            && sorted_unique(
                &self
                    .pipelines
                    .iter()
                    .map(|e| e.generation)
                    .collect::<Vec<_>>(),
            );
        if !ordered {
            return Err("every array must be sorted by its first field, without duplicates".into());
        }
        let life = self.expires.seconds() - self.issued.seconds();
        if life <= 0 || life > MAX_REVOCATIONS_LIFETIME_DAYS * DAY_SECONDS {
            return Err(format!(
                "expires must be after issued, at most {MAX_REVOCATIONS_LIFETIME_DAYS} days"
            ));
        }
        Ok(())
    }
}

checked_string!(
    /// A local anchor's name: `^[a-z0-9][a-z0-9-]{0,31}$`.
    LocalAnchorName,
    "local anchor name",
    |value| {
        let bytes = value.as_bytes();
        (1..=32).contains(&bytes.len())
            && matches!(bytes[0], b'a'..=b'z' | b'0'..=b'9')
            && bytes
                .iter()
                .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
    }
);

/// Which anchor a document was signed by: what the badge names.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum AnchorName {
    /// The packaged anchor ("Hyprnux").
    Packaged,
    /// A local anchor of `/etc/hyprnux/settings-keys.d/`.
    Local(LocalAnchorName),
}

impl fmt::Display for AnchorName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AnchorName::Packaged => f.write_str("Hyprnux"),
            AnchorName::Local(name) => write!(f, "{name} (local key)"),
        }
    }
}

/// One line of an anchor's fingerprint file.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AnchorKey {
    /// The signing subkey.
    pub signing: Fingerprint,
    /// Its primary key.
    pub primary: Fingerprint,
}

/// A trust anchor, as its fingerprint file lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Anchor {
    /// Which anchor.
    pub name: AnchorName,
    /// Its keys (several during a rotation).
    pub keys: Vec<AnchorKey>,
}

/// Reads a fingerprint file: one or more lines `<signing> <primary>\n`,
/// each fingerprint uppercase hex, the two different.
pub fn parse_fingerprints(bytes: &[u8]) -> Result<Vec<AnchorKey>, DocumentError> {
    let bad = |why: &str| DocumentError::Schema(format!("fingerprint file: {why}"));
    let text = std::str::from_utf8(bytes).map_err(|_| bad("not UTF-8"))?;
    let body = text
        .strip_suffix('\n')
        .ok_or_else(|| bad("no final newline"))?;
    if body.is_empty() {
        return Err(bad("empty"));
    }
    body.split('\n')
        .map(|line| {
            let (signing, primary) = line
                .split_once(' ')
                .ok_or_else(|| bad("a line without two fingerprints"))?;
            let signing = Fingerprint::parse(signing).map_err(|e| bad(&e.to_string()))?;
            let primary = Fingerprint::parse(primary).map_err(|e| bad(&e.to_string()))?;
            if signing == primary {
                return Err(bad("the signing key must be a subkey, not the primary"));
            }
            Ok(AnchorKey { signing, primary })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_binary_signature_packet() {
        // gpg's own detached signature: old format, tag 2, one-byte length.
        let mut sig = vec![0x88, 0x03, 1, 2, 3];
        assert!(is_single_signature_packet(&sig));
        sig.push(0);
        assert!(!is_single_signature_packet(&sig), "trailing byte");
        assert!(!is_single_signature_packet(&[
            0x88, 0x03, 1, 2, 3, 0x88, 0x00
        ]));
        assert!(
            is_single_signature_packet(&[0xc2, 0x02, 9, 9]),
            "new format"
        );
        assert!(
            is_single_signature_packet(&[0x89, 0x00, 0x01, 7]),
            "two-byte length"
        );
        let mut long = vec![0xc2, 0xc0, 0x00];
        long.extend(std::iter::repeat_n(0u8, 192));
        assert!(is_single_signature_packet(&long), "two-octet new length");
        for bad in [
            &b"-----BEGIN PGP SIGNATURE-----"[..],
            &[],
            &[0x88],
            &[0x8b, 0x00],
            &[0xc2, 0xe0, 0x00],
            &[0x90, 0x01, 0x00],
            &[0xc4, 0x01, 0x00],
        ] {
            assert!(!is_single_signature_packet(bad), "{bad:?}");
        }
    }

    #[test]
    fn base64_is_strict() {
        assert_eq!(decode_base64("").unwrap(), b"");
        assert_eq!(decode_base64("Zm9v").unwrap(), b"foo");
        assert_eq!(decode_base64("Zm8=").unwrap(), b"fo");
        assert_eq!(decode_base64("Zg==").unwrap(), b"f");
        for bad in [
            "Zg=", "Zg", "Zh==", "Zm8", "Z===", "Zg==Zg==", "Zm9v\n", "Zm-v", "Zm_v",
        ] {
            assert!(decode_base64(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn display_names_refuse_hidden_characters() {
        assert!(DisplayName::parse("Example Networks").is_ok());
        assert!(DisplayName::parse("Réseaux Exemple").is_ok());
        for bad in [
            "",
            "a\nb",
            "evil\u{202e}gnp",
            "zero\u{200b}width",
            "\u{feff}bom",
            &"x".repeat(65),
        ] {
            assert!(DisplayName::parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn fingerprint_files() {
        let a = "A".repeat(40);
        let b = "B".repeat(40);
        let keys = parse_fingerprints(format!("{a} {b}\n{b} {a}\n").as_bytes()).unwrap();
        assert_eq!(keys.len(), 2);
        for bad in [
            format!("{a} {b}"),
            format!("{a} {a}\n"),
            format!("{a}  {b}\n"),
            format!("{a} {b}\n\n"),
            "\n".to_owned(),
            format!("{} {b}\n", a.to_lowercase()),
        ] {
            assert!(parse_fingerprints(bad.as_bytes()).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn local_anchor_names() {
        assert!(LocalAnchorName::parse("local-dev").is_ok());
        for bad in ["", "-x", "X", "a_b", &"a".repeat(33)] {
            assert!(LocalAnchorName::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn revocation_reason_names_are_the_serde_words() {
        for reason in RevocationReason::ALL {
            let written = serde_json::to_value(reason).unwrap();
            assert_eq!(written, serde_json::json!(reason.name()));
            assert_eq!(RevocationReason::from_name(reason.name()), Some(reason));
        }
        assert_eq!(RevocationReason::from_name("Other"), None);
        assert_eq!(RevocationReason::from_name("revoked-other"), None);
    }
}
