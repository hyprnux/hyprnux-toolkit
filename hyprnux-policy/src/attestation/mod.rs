//! The I/O side of the page verifier: it reads the manifest's bound files,
//! the attestation candidates, the delegation certificates, the trust
//! anchors and the revocation list, runs `gpgv` on each signature, and hands the bytes and
//! the facts to the attestation core (`hyprnux-settings-attest`), which
//! takes every decision.
//!
//! Two seams keep the tests away from the machine: [`FileSource`] (the
//! reads; [`RootOwned`] is the root-owned one of the helper and of the
//! system tier) and [`GpgvRunner`] (the process; [`SystemGpgv`] is the
//! real one).

mod gpgv;
mod status;

use std::fmt;
use std::path::{Path, PathBuf};

use hyprnux_settings_attest::documents::{
    parse_fingerprints, Anchor, AnchorKey, AnchorName, Attestation, Delegation, LocalAnchorName,
    Signer, ATTESTATION_CAP, DELEGATION_CAP, REVOCATIONS_CAP, SIGNATURE_CAP,
};
use hyprnux_settings_attest::ids::{AppId, Digest, PageId, UnixTime};
use hyprnux_settings_attest::page::{
    compute, is_catalog_name, requests, BodyError, PageBody, PageFiles, PageSource, CATALOG_CAP,
};
use hyprnux_settings_attest::verify::{
    decide, revocation_state, CandidateEvidence, CertificateEvidence, RevocationEvidence,
    RevocationState, SignatureCheck, Verdict, VerifyInput,
};
use serde_json::Value;

pub use gpgv::{
    verify_detached, GpgvError, GpgvOutput, GpgvRequest, GpgvRunner, SystemGpgv, GPGV, LOG_CAP,
    STATUS_CAP, TIMEOUT,
};
pub use status::{parse_status, StatusRefusal, ValidSig, REFUSED, REQUIRED};

use crate::trust::{list_trusted, read_validated, validate_path, Trust};
pub use crate::trust::{
    list_without_links, open_dir_validated, open_validated, open_without_links, read_without_links,
    Listed, ACCEPTED_MANIFESTS_DIR, MAX_LISTED,
};
#[cfg(any(test, feature = "test-trust"))]
pub use crate::trust::{open_dir_validated_for_tests, open_validated_for_tests};

/// The largest anchor keyring read: 1 MiB.
pub const KEYRING_CAP: u64 = 1 << 20;
/// The largest anchor fingerprint file read: 64 KiB.
pub const FINGERPRINTS_CAP: u64 = 64 << 10;

/// A file that exists but could not be read the way its location requires.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable {
    /// The file.
    pub path: PathBuf,
    /// Why, for the log.
    pub why: String,
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} could not be read: {}", self.path.display(), self.why)
    }
}

impl std::error::Error for Unreadable {}

/// One entry of a folder, as [`FileSource::list`] gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Its name (lossily decoded: a name that is not UTF-8 never passes a
    /// grammar, so it fails closed).
    pub name: String,
    /// Whether it is a regular file (a symbolic link is not, whatever it
    /// points to).
    pub regular: bool,
}

/// Where the verifier's bytes come from: each read once, by descriptor,
/// with the trust its location requires.
pub trait FileSource {
    /// The bytes of `path`, at most `limit`; `Ok(None)` when it does not
    /// exist.
    fn read(&self, path: &Path, limit: u64) -> Result<Option<Vec<u8>>, Unreadable>;
    /// The entries of the folder `dir`; `Ok(None)` when it does not exist.
    fn list(&self, dir: &Path) -> Result<Option<Vec<Entry>>, Unreadable>;
}

/// Root-owned files only: every component from `/` down owned
/// by root, not writable by its group or others, no symbolic link, opened
/// by descriptor ([`crate::read_trusted`]'s walk).
///
/// Listing a folder reads its names from the folder's own open descriptor,
/// walked the same way (a link or a folder another user can write is
/// refused, at most [`MAX_LISTED`] entries); each file listed is then read
/// the trusted way, so a name added or removed in between only changes the
/// page body, which then no longer matches its attestation (fail closed).
#[derive(Debug, Clone)]
pub struct RootOwned {
    trust: Trust,
}

impl RootOwned {
    /// Root-owned files anywhere below `/`.
    pub fn new() -> Self {
        RootOwned {
            trust: Trust::root_owned(),
        }
    }

    /// TEST ONLY (`test-trust` feature or the crate's own tests): files
    /// owned by `owner_uid` below `root`, which stands in for `/`.
    #[cfg(any(test, feature = "test-trust"))]
    pub fn for_tests(owner_uid: u32, root: impl Into<PathBuf>) -> Self {
        RootOwned {
            trust: Trust::owned_for_tests(owner_uid, root, 0),
        }
    }
}

impl Default for RootOwned {
    fn default() -> Self {
        Self::new()
    }
}

impl FileSource for RootOwned {
    fn read(&self, path: &Path, limit: u64) -> Result<Option<Vec<u8>>, Unreadable> {
        let trust = self.trust.with_max_size(limit);
        validate_path(path, &trust)
            .and_then(|()| read_validated(path, &trust))
            .map_err(|error| Unreadable {
                path: path.to_owned(),
                why: error.to_string(),
            })
    }

    fn list(&self, dir: &Path) -> Result<Option<Vec<Entry>>, Unreadable> {
        let listed = list_trusted(dir, &self.trust).map_err(|error| Unreadable {
            path: dir.to_owned(),
            why: error.to_string(),
        })?;
        Ok(listed.map(|listed| {
            let mut found: Vec<Entry> = listed
                .into_iter()
                .map(|entry| Entry {
                    name: entry.name.to_string_lossy().into_owned(),
                    regular: entry.regular,
                })
                .collect();
            found.sort_by(|a, b| a.name.cmp(&b.name));
            found
        }))
    }
}

/// Where the verifier finds what is not next to the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Locations {
    /// The attestations package: `<app>/<pageId>.att`.
    pub attestations: PathBuf,
    /// Its certificates: `<namespace>.delegation`.
    pub delegations: PathBuf,
    /// The revocation list (its signature is `<list>.sig`).
    pub revocations: PathBuf,
    /// The packaged anchor's folder: `settings-manifests.gpg` and `.fpr`.
    pub packaged_keys: PathBuf,
    /// The local anchors: `<name>.gpg` and `<name>.fpr`.
    pub local_keys: PathBuf,
}

impl Locations {
    /// The locations of an installed system.
    pub fn system() -> Self {
        let attestations = PathBuf::from("/usr/share/hyprnux/settings-attestations");
        Locations {
            delegations: attestations.join("delegations"),
            revocations: attestations.join("settings-revocations.list"),
            attestations,
            packaged_keys: PathBuf::from("/usr/share/hyprnux/keys"),
            local_keys: PathBuf::from("/etc/hyprnux/settings-keys.d"),
        }
    }
}

/// The base name of the packaged anchor's two files.
pub const PACKAGED_ANCHOR: &str = "settings-manifests";

/// A trust anchor with its keyring bytes, for `gpgv`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedAnchor {
    /// The anchor as its fingerprint file states it.
    pub anchor: Anchor,
    /// Its keyring, read once.
    pub keyring: Vec<u8>,
}

/// `path` with `suffix` appended to its file name (`wifi.json` →
/// `wifi.json.att`).
pub fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// One page to verify: its manifest bytes, read once the trusted way for
/// its tier, where they lie, and the package folder holding them.
#[derive(Debug, Clone, Copy)]
pub struct PageToVerify<'a> {
    /// The manifest bytes.
    pub manifest: &'a [u8],
    /// The manifest's absolute path.
    pub manifest_path: &'a Path,
    /// The package folder (the first-level folder under its tier root).
    pub package_dir: &'a Path,
}

/// The verifier: the anchors and the revocation list, read once, and the
/// two seams.
pub struct Verifier<'a> {
    files: &'a dyn FileSource,
    gpgv: &'a dyn GpgvRunner,
    locations: Locations,
    anchors: Vec<LoadedAnchor>,
    revocations: RevocationState,
    problems: Vec<String>,
}

impl<'a> Verifier<'a> {
    /// Reads the anchors and checks the revocation list at `now` (once per
    /// start for the engine, once per action for the helper).
    pub fn new(
        files: &'a dyn FileSource,
        gpgv: &'a dyn GpgvRunner,
        locations: Locations,
        now: UnixTime,
    ) -> Self {
        let mut problems = Vec::new();
        let anchors = load_anchors(files, &locations, &mut problems);
        let mut verifier = Verifier {
            files,
            gpgv,
            locations,
            anchors,
            revocations: RevocationState::Stale(
                hyprnux_settings_attest::verify::StaleReason::Missing,
            ),
            problems,
        };
        let evidence = verifier.revocation_evidence();
        verifier.revocations = revocation_state(&evidence, &verifier.core_anchors(), now);
        verifier
    }

    /// The anchors read.
    pub fn anchors(&self) -> &[LoadedAnchor] {
        &self.anchors
    }

    /// The revocation list's state.
    pub fn revocations(&self) -> &RevocationState {
        &self.revocations
    }

    /// What could not be read while loading the anchors (for the log and a
    /// startup note).
    pub fn problems(&self) -> &[String] {
        &self.problems
    }

    fn core_anchors(&self) -> Vec<Anchor> {
        self.anchors.iter().map(|it| it.anchor.clone()).collect()
    }

    /// Every anchor key, and every anchor keyring.
    fn anchor_keys(&self) -> (Vec<AnchorKey>, Vec<&[u8]>) {
        let keys = self
            .anchors
            .iter()
            .flat_map(|it| it.anchor.keys.iter().cloned())
            .collect();
        let rings = self
            .anchors
            .iter()
            .map(|it| it.keyring.as_slice())
            .collect();
        (keys, rings)
    }

    /// `gpgv` over `document` with the anchors.
    fn signed_by_anchors(&self, document: &[u8], signature: Option<&[u8]>) -> SignatureCheck {
        let Some(signature) = signature else {
            return SignatureCheck::Missing;
        };
        let (keys, rings) = self.anchor_keys();
        verify_detached(self.gpgv, document, signature, &rings, &keys)
    }

    fn read(&self, path: &Path, limit: usize) -> Result<Option<Vec<u8>>, Unreadable> {
        self.files.read(path, limit as u64)
    }

    /// The detached signature of the document at `path`, its `.sig`
    /// neighbour, at most [`SIGNATURE_CAP`] bytes. One that cannot be read
    /// counts as absent: the check is then [`SignatureCheck::Missing`],
    /// which fails closed.
    fn read_signature(&self, path: &Path) -> Option<Vec<u8>> {
        self.read(&with_suffix(path, ".sig"), SIGNATURE_CAP)
            .ok()
            .flatten()
    }

    fn revocation_evidence(&self) -> RevocationEvidence {
        let path = &self.locations.revocations;
        let bytes = match self.read(path, REVOCATIONS_CAP) {
            Ok(None) => return RevocationEvidence::Missing,
            Ok(Some(bytes)) => bytes,
            Err(_) => {
                return RevocationEvidence::Present {
                    bytes: None,
                    signature: SignatureCheck::Missing,
                }
            }
        };
        let signature = self.read_signature(path);
        RevocationEvidence::Present {
            signature: self.signed_by_anchors(&bytes, signature.as_deref()),
            bytes: Some(bytes),
        }
    }

    /// Verifies one page at `now`.
    pub fn verify(&self, page: &PageToVerify<'_>, now: UnixTime) -> Verdict {
        let manifest = parse_manifest(page.manifest);
        let schema_version = schema_version(manifest.as_ref());
        let anchors = self.core_anchors();
        let body = page_body(self.files, page, manifest.as_ref());
        let candidates = if schema_version == 0 {
            Vec::new()
        } else {
            self.candidates(page, manifest.as_ref())
        };
        decide(&VerifyInput {
            schema_version,
            body: body.as_ref(),
            candidates: &candidates,
            anchors: &anchors,
            revocations: &self.revocations,
            now,
        })
    }

    /// The candidates of [`candidate_paths`]; absent ones are no candidates.
    fn candidates(
        &self,
        page: &PageToVerify<'_>,
        manifest: Option<&Value>,
    ) -> Vec<CandidateEvidence> {
        candidate_paths(page, manifest, &self.locations)
            .iter()
            .filter_map(|path| self.candidate(path, page))
            .collect()
    }

    /// One candidate, `None` when its file does not exist.
    fn candidate(&self, path: &Path, page: &PageToVerify<'_>) -> Option<CandidateEvidence> {
        let bytes = match self.read(path, ATTESTATION_CAP) {
            Ok(None) => return None,
            Ok(Some(bytes)) => bytes,
            Err(_) => {
                return Some(CandidateEvidence {
                    bytes: None,
                    signature: SignatureCheck::Missing,
                    certificate: None,
                })
            }
        };
        let signature = self.read_signature(path);
        let (signature, certificate) = match Attestation::parse(&bytes) {
            // The core reports why; nothing to check a signature for.
            Err(_) => (SignatureCheck::Missing, None),
            Ok(attestation) => match &attestation.signer {
                Signer::Hyprnux => (self.signed_by_anchors(&bytes, signature.as_deref()), None),
                Signer::Delegated {
                    delegation,
                    publisher,
                } => self.delegated(&bytes, signature.as_deref(), delegation, publisher, page),
            },
        };
        Some(CandidateEvidence {
            bytes: Some(bytes),
            signature,
            certificate,
        })
    }

    /// The certificate whose file digest is `delegation`, its signature by
    /// the anchors, then the attestation's by its key alone.
    fn delegated(
        &self,
        attestation: &[u8],
        signature: Option<&[u8]>,
        delegation: &Digest,
        publisher: &AppId,
        page: &PageToVerify<'_>,
    ) -> (SignatureCheck, Option<CertificateEvidence>) {
        let found = certificate_paths(page, &self.locations, publisher)
            .into_iter()
            .find_map(|path| {
                let bytes = self.read(&path, DELEGATION_CAP).ok().flatten()?;
                (Digest::of(&bytes) == *delegation).then_some((path, bytes))
            });
        let Some((path, bytes)) = found else {
            return (SignatureCheck::Missing, None);
        };
        let cert_signature = self.read_signature(&path);
        let certificate = CertificateEvidence {
            signature: self.signed_by_anchors(&bytes, cert_signature.as_deref()),
            bytes: Some(bytes.clone()),
        };
        let check = match (Delegation::parse(&bytes), signature) {
            (Ok(cert), Some(signature)) => {
                let key = AnchorKey {
                    signing: cert.key.fingerprint.clone(),
                    primary: cert.key.primary.clone(),
                };
                let ring = cert.key.openpgp.bytes();
                verify_detached(self.gpgv, attestation, signature, &[&ring], &[key])
            }
            _ => SignatureCheck::Missing,
        };
        (check, Some(certificate))
    }
}

/// The manifest bytes as a JSON value, through the one bounded parser
/// ([`hyprnux_settings_attest::json::parse_bounded`]): at most 256 KiB,
/// nested at most [`hyprnux_settings_attest::json::MAX_DEPTH`] levels, and no repeated key
/// at any depth (`serde_json` alone keeps the last one, so what a reader
/// sees would not be what runs). `None` when the bytes are refused: the
/// verdict then reads the page as version 0, which fails closed. Every
/// caller that parses a manifest to hand to [`page_body`] must use this, so
/// the verifier and its caches agree on what a manifest is.
pub fn parse_manifest(bytes: &[u8]) -> Option<Value> {
    hyprnux_settings_attest::json::parse_bounded(
        bytes,
        hyprnux_settings_attest::json::MAX_BYTES,
        hyprnux_settings_attest::json::MAX_DEPTH,
    )
    .ok()
}

/// A manifest's `schemaVersion`: 0 when it has none, or is not JSON.
pub fn schema_version(manifest: Option<&Value>) -> u64 {
    manifest
        .and_then(|m| m.get("schemaVersion"))
        .and_then(Value::as_u64)
        .unwrap_or(0)
}

/// The page body of `page` (`manifest`, its bytes parsed), from
/// the files `files` reads: the manifest, the catalogs of its folders and
/// its bound files. A version 0 manifest has none. What
/// [`Verifier::verify`] checks an attestation against, and what a cache of
/// its verdicts recomputes to find one again.
pub fn page_body(
    files: &dyn FileSource,
    page: &PageToVerify<'_>,
    manifest: Option<&Value>,
) -> Result<PageBody, BodyError> {
    if schema_version(manifest) == 0 {
        return Err(BodyError::Malformed("version 0".into()));
    }
    let manifest = manifest.ok_or_else(|| BodyError::Malformed("not JSON".into()))?;
    let page_path = page
        .manifest_path
        .strip_prefix(page.package_dir)
        .ok()
        .and_then(Path::to_str)
        .ok_or_else(|| BodyError::BadPath(page.manifest_path.display().to_string()))?;
    let package_folder = page
        .package_dir
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| BodyError::BadPath(page.package_dir.display().to_string()))?;
    let wanted = requests(manifest, page_path)?;
    let mut read = PageFiles::default();
    for folder in &wanted.catalog_folders {
        let dir = page.package_dir.join(folder);
        let entries = files
            .list(&dir)
            .map_err(|_| BodyError::Missing(folder.clone()))?
            .unwrap_or_default();
        for entry in entries {
            if !entry.name.ends_with(".json") || entry.name.starts_with('.') {
                continue;
            }
            let path = format!("{folder}/{}", entry.name);
            // A link or a folder named like a catalog: unreadable.
            if !entry.regular || !is_catalog_name(&entry.name) {
                return Err(BodyError::Missing(path));
            }
            let bytes = files
                .read(&dir.join(&entry.name), CATALOG_CAP)
                .ok()
                .flatten()
                .ok_or_else(|| BodyError::Missing(path.clone()))?;
            read.catalogs.insert(path, bytes);
        }
    }
    // An unreadable bound file is left out here, with no error: `compute`
    // then refuses the body (`BodyError::Missing`, every requested file
    // must be there), so the page fails closed all the same. An unreadable
    // catalog is refused at once above: only the listing knows it exists.
    for file in &wanted.files {
        let at = if file.path.starts_with('/') {
            PathBuf::from(&file.path)
        } else {
            page.package_dir.join(&file.path)
        };
        if let Ok(Some(bytes)) = files.read(&at, file.role.cap()) {
            read.bound.insert(file.path.clone(), bytes);
        }
    }
    compute(
        &PageSource {
            manifest: page.manifest,
            package_folder,
            page_path,
        },
        &read,
    )
}

/// Where the candidate attestations of `page` are, in order:
/// `F.att` next to the manifest, then the attestations package's entry
/// ([`packaged_attestation`]).
pub fn candidate_paths(
    page: &PageToVerify<'_>,
    manifest: Option<&Value>,
    locations: &Locations,
) -> Vec<PathBuf> {
    std::iter::once(with_suffix(page.manifest_path, ".att"))
        .chain(manifest.and_then(|manifest| packaged_attestation(locations, manifest)))
        .collect()
}

/// The attestations package's entry for `manifest`,
/// `<attestations>/<app>/<pageId>.att`: only when its `app` and `id` are of
/// their grammar, so no other text ever becomes a path.
pub fn packaged_attestation(locations: &Locations, manifest: &Value) -> Option<PathBuf> {
    let field = |name: &str| manifest.get(name).and_then(Value::as_str);
    let app = AppId::parse(field("app")?).ok()?;
    let id = PageId::parse(field("id")?).ok()?;
    Some(
        locations
            .attestations
            .join(app.as_str())
            .join(format!("{id}.att")),
    )
}

/// Where the delegation certificate of `publisher` may be, in
/// order: `<publisher>.delegation` in the page's package folder, then in
/// the attestations package's certificates.
pub fn certificate_paths(
    page: &PageToVerify<'_>,
    locations: &Locations,
    publisher: &AppId,
) -> [PathBuf; 2] {
    let name = format!("{publisher}.delegation");
    [
        page.package_dir.join(&name),
        locations.delegations.join(&name),
    ]
}

/// Reads one anchor's `<base>.gpg` and `<base>.fpr` in `dir`: `Ok(None)`
/// when neither exists.
fn load_anchor(
    files: &dyn FileSource,
    name: AnchorName,
    dir: &Path,
    base: &str,
) -> Result<Option<LoadedAnchor>, String> {
    let ring = files.read(&dir.join(format!("{base}.gpg")), KEYRING_CAP);
    let fpr = files.read(&dir.join(format!("{base}.fpr")), FINGERPRINTS_CAP);
    match (ring, fpr) {
        (Ok(None), Ok(None)) => Ok(None),
        (Ok(Some(keyring)), Ok(Some(fingerprints))) => {
            let keys = parse_fingerprints(&fingerprints)
                .map_err(|error| format!("anchor {name}: {error}"))?;
            Ok(Some(LoadedAnchor {
                anchor: Anchor { name, keys },
                keyring,
            }))
        }
        (Err(error), _) | (_, Err(error)) => Err(format!("anchor {name}: {error}")),
        _ => Err(format!("anchor {name}: its .gpg or its .fpr is missing")),
    }
}

/// Reads the packaged anchor and every local one. An anchor
/// whose files cannot be read, or whose fingerprint file is not valid, is
/// left out and named in `problems`.
fn load_anchors(
    files: &dyn FileSource,
    locations: &Locations,
    problems: &mut Vec<String>,
) -> Vec<LoadedAnchor> {
    let mut wanted = vec![(
        AnchorName::Packaged,
        locations.packaged_keys.clone(),
        PACKAGED_ANCHOR.to_owned(),
    )];
    match files.list(&locations.local_keys) {
        Ok(entries) => {
            for entry in entries.unwrap_or_default() {
                let Some(base) = entry.name.strip_suffix(".gpg") else {
                    continue;
                };
                match LocalAnchorName::parse(base) {
                    Ok(name) => wanted.push((
                        AnchorName::Local(name),
                        locations.local_keys.clone(),
                        base.to_owned(),
                    )),
                    Err(error) => problems.push(format!("local anchor {}: {error}", entry.name)),
                }
            }
        }
        Err(error) => problems.push(error.to_string()),
    }
    let mut anchors = Vec::new();
    for (name, dir, base) in wanted {
        match load_anchor(files, name, &dir, &base) {
            Ok(Some(anchor)) => anchors.push(anchor),
            Ok(None) => {}
            Err(problem) => problems.push(problem),
        }
    }
    anchors
}

#[cfg(test)]
mod tests;
