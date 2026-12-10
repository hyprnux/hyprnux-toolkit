//! The attestation core of the Hyprnux settings standard v1: one crate,
//! without I/O, shared by Settings, its root helper, the attestation tool
//! and the signing service (natively and in WebAssembly).
//!
//! - [`actions`]: the pure model of a declared action: the typed
//!   declaration, the inputs, the `pattern` subset, the root helper's
//!   command line and the rules for what may run as root;
//! - [`capabilities`]: the capability extraction and its
//!   [`tables`];
//! - [`imports`]: the `uses`, `technical` and `provider:<app>/<id>` rules of
//!   a page that uses, or exports, a live provider of another app;
//! - [`canonical`]: canonical JSON;
//! - [`json`]: bounded JSON parsing (size cap, depth bound, no repeated
//!   key) for every document read as root;
//! - [`page`]: the page body and its digest, over bytes
//!   the caller read;
//! - [`documents`]: the strict parsers of the attestation, the delegation
//!   certificate, the revocation list and the anchors' fingerprint files,
//!   with the exact type rule;
//! - [`system_trust`]: the system bypass file an administrator's pins live
//!   in, read by the root helper and by Settings the same way;
//! - [`bundle`]: the byte format `accept-page` reads on its standard input,
//!   written by Settings and parsed by the helper;
//! - [`status`]: the one-line answer of the root helper (`run-action/1
//!   <word>`) and its exit codes;
//! - [`builtin_digest`]: the digest and witness line of the built-in root
//!   actions table;
//! - [`lint`]: the root-script lint for `sh` and `bash`, which runs off-root
//!   only;
//! - [`verify`]: the scope and date rules and the
//!   verification decision, from the facts the caller
//!   reports about each signature.
//!
//! Nothing here reads a file, the environment or a clock, or starts a
//! process: `now` is passed in, files are passed as bytes, and `gpgv`'s
//! verdicts are passed as [`verify::SignatureCheck`]s.

pub mod actions;
pub mod builtin_digest;
pub mod bundle;
pub mod canonical;
pub mod capabilities;
pub mod documents;
pub mod ids;
pub mod imports;
pub mod json;
pub mod lint;
pub mod page;
pub mod status;
pub mod system_trust;
pub mod tables;
#[cfg(feature = "test-data")]
pub mod test_data;
pub mod verify;

pub use canonical::{parse_canonical, to_canonical, CanonicalError};
pub use capabilities::{
    action_class, executor_class, extract, Capabilities, Class, Flag, Item, Right,
};
pub use documents::{
    parse_fingerprints, Anchor, AnchorKey, AnchorName, Attestation, Delegation, DocumentError,
    Revocations, Signer,
};
pub use ids::{AppId, Digest, Fingerprint, PageId, Timestamp, UnixTime};
pub use json::{from_bounded, parse_bounded, JsonError};
pub use page::{compute, requests, BodyError, FileRequests, PageBody, PageFiles, PageSource};
pub use verify::{
    decide, revocation_state, CandidateEvidence, CertificateEvidence, Outcome, RevocationEvidence,
    RevocationState, SignatureCheck, SignatureFacts, Verdict, VerifyInput,
};
