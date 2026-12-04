//! The verifier end to end over an in-memory [`FileSource`] and a stand-in
//! `gpgv` ([`FakeGpgv`]): no file of the machine, no process.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

use hyprnux_settings_attest::canonical::to_canonical;
use hyprnux_settings_attest::ids::Timestamp;
use hyprnux_settings_attest::page::{compute, PageFiles, PageSource};
use hyprnux_settings_attest::verify::Outcome;
use serde_json::{json, Value};

use super::*;

const SUB: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
const PRIMARY: &str = "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB";
const PUB_SUB: &str = "CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC";
const PUB_PRIMARY: &str = "DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDD";
const NOW: &str = "2026-11-01T00:00:00Z";
const PKG: &str = "/usr/share/hyprnux/settings.d/netbox";

fn now() -> UnixTime {
    Timestamp::parse(NOW).unwrap().time()
}

/// Files by absolute path; a folder lists the files directly in it.
#[derive(Default)]
struct FakeFiles {
    files: BTreeMap<PathBuf, Vec<u8>>,
    /// Entries listed as not regular (symbolic links).
    links: BTreeSet<PathBuf>,
    /// Paths whose read fails (a wrong owner, say).
    refused: BTreeSet<PathBuf>,
}

impl FakeFiles {
    fn put(&mut self, path: impl Into<PathBuf>, bytes: impl Into<Vec<u8>>) {
        self.files.insert(path.into(), bytes.into());
    }
}

impl FileSource for FakeFiles {
    fn read(&self, path: &Path, limit: u64) -> Result<Option<Vec<u8>>, Unreadable> {
        if self.refused.contains(path) || self.links.contains(path) {
            return Err(Unreadable {
                path: path.to_owned(),
                why: "refused".into(),
            });
        }
        match self.files.get(path) {
            Some(bytes) if bytes.len() as u64 > limit => Err(Unreadable {
                path: path.to_owned(),
                why: "too large".into(),
            }),
            found => Ok(found.cloned()),
        }
    }

    fn list(&self, dir: &Path) -> Result<Option<Vec<Entry>>, Unreadable> {
        let entries: Vec<Entry> = self
            .files
            .keys()
            .chain(&self.links)
            .filter(|path| path.parent() == Some(dir))
            .map(|path| Entry {
                name: path.file_name().unwrap().to_string_lossy().into_owned(),
                regular: !self.links.contains(path.as_path()),
            })
            .collect();
        Ok((!entries.is_empty()).then_some(entries))
    }
}

/// A key as the stand-in keyrings hold it.
fn keyring(signing: &str, primary: &str) -> Vec<u8> {
    format!("KEY {signing} {primary}\n").into_bytes()
}

/// A stand-in detached signature: one old-format signature packet whose
/// body names the document's digest and the signing keys.
fn signature(document: &[u8], signing: &str, primary: &str) -> Vec<u8> {
    let body = format!("{} {signing} {primary}", Digest::of(document));
    let mut packet = vec![0x88, u8::try_from(body.len()).unwrap()];
    packet.extend_from_slice(body.as_bytes());
    packet
}

/// Answers like `gpgv` would for [`signature`]s and [`keyring`]s.
#[derive(Default)]
struct FakeGpgv {
    calls: Cell<usize>,
    timeout: bool,
}

impl GpgvRunner for FakeGpgv {
    fn run(&self, request: &GpgvRequest<'_>) -> Result<GpgvOutput, GpgvError> {
        self.calls.set(self.calls.get() + 1);
        if self.timeout {
            return Err(GpgvError::Timeout);
        }
        let body = String::from_utf8_lossy(&request.signature[2..]).into_owned();
        let parts: Vec<&str> = body.split(' ').collect();
        let (digest, signing, primary) = (parts[0], parts[1], parts[2]);
        let known = request
            .keyrings
            .iter()
            .any(|ring| *ring == keyring(signing, primary).as_slice());
        let status = if !known {
            format!(
                "[GNUPG:] NEWSIG\n[GNUPG:] ERRSIG 0000000000000000 22 10 00 1 9 {signing}\n\
                 [GNUPG:] NO_PUBKEY 0000000000000000\n"
            )
        } else if digest != Digest::of(request.document).as_str() {
            "[GNUPG:] NEWSIG\n[GNUPG:] BADSIG 0000000000000000 Test\n".to_owned()
        } else {
            format!(
                "[GNUPG:] NEWSIG\n[GNUPG:] GOODSIG 0000000000000000 Test\n\
                 [GNUPG:] VALIDSIG {signing} 2026-10-15 1 0 4 0 22 10 00 {primary}\n"
            )
        };
        Ok(GpgvOutput {
            success: known && digest == Digest::of(request.document).as_str(),
            status: status.into_bytes(),
        })
    }
}

fn manifest(app: &str) -> Vec<u8> {
    let script = Digest::of(b"#!/bin/sh\nhostname \"$1\"\n");
    format!(
        r#"{{"schemaVersion":1,"app":"{app}","id":"netbox","configFile":"~/.config/hyprnux/netbox/settings.json",
        "actions":{{"apply":{{"label":"A","as":"root","confirm":{{}},
          "run":{{"kind":"script","path":"bin/apply","sha256":"{script}","interpreter":"/usr/bin/sh",
                  "writes":["/etc/netbox/hostname.conf"]}}}}}},
        "sections":[{{"controls":[{{"type":"text","key":"hostName"}},{{"type":"action","id":"@apply"}}]}}]}}"#
    )
    .into_bytes()
}

/// A system with the packaged anchor, an empty revocation list and the
/// netbox page (manifest, script, catalog), without attestation.
fn system(app: &str) -> FakeFiles {
    let mut files = FakeFiles::default();
    let keys = Path::new("/usr/share/hyprnux/keys");
    files.put(keys.join("settings-manifests.gpg"), keyring(SUB, PRIMARY));
    files.put(
        keys.join("settings-manifests.fpr"),
        format!("{SUB} {PRIMARY}\n"),
    );
    let list = to_canonical(&json!({
        "type": "org.hyprnux.settings.revocations/1", "serial": 1,
        "issued": "2026-10-20T00:00:00Z", "expires": "2026-12-01T00:00:00Z",
        "attestations": [], "pages": [], "serialFloors": [],
        "delegations": [], "keys": [], "pipelines": []
    }))
    .unwrap();
    let list_path = Locations::system().revocations;
    files.put(
        with_suffix(&list_path, ".sig"),
        signature(&list, SUB, PRIMARY),
    );
    files.put(list_path, list);
    files.put(format!("{PKG}/netbox.json"), manifest(app));
    files.put(
        format!("{PKG}/bin/apply"),
        b"#!/bin/sh\nhostname \"$1\"\n".to_vec(),
    );
    files.put(format!("{PKG}/locales/en.json"), b"{}".to_vec());
    files
}

/// The body the attestation tool would compute for the page in `files`.
fn body_of(files: &FakeFiles) -> PageBody {
    let mut page = PageFiles::default();
    page.bound.insert(
        "bin/apply".into(),
        files.files[Path::new(&format!("{PKG}/bin/apply"))].clone(),
    );
    page.catalogs
        .insert("locales/en.json".into(), b"{}".to_vec());
    compute(
        &PageSource {
            manifest: &files.files[Path::new(&format!("{PKG}/netbox.json"))],
            package_folder: "netbox",
            page_path: "netbox.json",
        },
        &page,
    )
    .unwrap()
}

fn attestation(body: &PageBody) -> Value {
    json!({
        "type": "org.hyprnux.settings.attestation/1",
        "app": body.app, "pageId": body.page_id,
        "pageDigest": body.digest().unwrap(), "manifestSha256": body.manifest_sha256,
        "class": body.capabilities.class.name(), "appVersion": "1.4.0-1", "serial": 1,
        "issued": "2026-10-15T00:00:00Z", "expires": "2027-10-15T00:00:00Z",
        "rootExpires": "2027-01-01T00:00:00Z",
        "signer": {"kind": "hyprnux"},
        "pipeline": {"generation": 1, "checks": "1.0.0", "models": ["a", "b"], "prompts": Digest::of(b"p")}
    })
}

/// Puts a canonical attestation at `path`, signed by `signing`.
fn attest(files: &mut FakeFiles, path: &str, value: &Value, signing: (&str, &str)) {
    let bytes = to_canonical(value).unwrap();
    files.put(
        format!("{path}.sig"),
        signature(&bytes, signing.0, signing.1),
    );
    files.put(path, bytes);
}

fn verify(files: &FakeFiles, gpgv: &FakeGpgv) -> Verdict {
    let verifier = Verifier::new(files, gpgv, Locations::system(), now());
    let manifest_path = PathBuf::from(format!("{PKG}/netbox.json"));
    let manifest = files.files[&manifest_path].clone();
    verifier.verify(
        &PageToVerify {
            manifest: &manifest,
            manifest_path: &manifest_path,
            package_dir: Path::new(PKG),
        },
        now(),
    )
}

fn code(verdict: &Verdict) -> String {
    match verdict.outcome.reason() {
        Some(reason) => format!("{} {reason}", verdict.outcome.code()),
        None => verdict.outcome.code().to_owned(),
    }
}

#[test]
fn a_page_signed_next_to_its_manifest_verifies() {
    let mut files = system("com.example.netbox");
    let body = body_of(&files);
    attest(
        &mut files,
        &format!("{PKG}/netbox.json.att"),
        &attestation(&body),
        (SUB, PRIMARY),
    );
    let gpgv = FakeGpgv::default();
    let verdict = verify(&files, &gpgv);
    assert_eq!(code(&verdict), "verified-hyprnux");
    // The revocation list, then the attestation.
    assert_eq!(gpgv.calls.get(), 2);
}

#[test]
fn a_page_signed_in_the_attestations_package_verifies() {
    let mut files = system("com.example.netbox");
    let body = body_of(&files);
    let path = "/usr/share/hyprnux/settings-attestations/com.example.netbox/netbox.att";
    attest(&mut files, path, &attestation(&body), (SUB, PRIMARY));
    assert_eq!(
        code(&verify(&files, &FakeGpgv::default())),
        "verified-hyprnux"
    );
}

#[test]
fn a_changed_script_or_catalog_is_a_mismatch() {
    let mut files = system("com.example.netbox");
    let body = body_of(&files);
    attest(
        &mut files,
        &format!("{PKG}/netbox.json.att"),
        &attestation(&body),
        (SUB, PRIMARY),
    );
    let mut catalog = files;
    catalog.put(format!("{PKG}/locales/fr.json"), b"{}".to_vec());
    assert_eq!(
        code(&verify(&catalog, &FakeGpgv::default())),
        "invalid mismatch-files"
    );
    let mut script = catalog;
    script
        .files
        .remove(Path::new(&format!("{PKG}/locales/fr.json")));
    script.put(
        format!("{PKG}/bin/apply"),
        b"#!/bin/sh\nrm -rf /\n".to_vec(),
    );
    // The manifest's declared hash no longer matches the file.
    assert_eq!(
        code(&verify(&script, &FakeGpgv::default())),
        "invalid mismatch-files"
    );
}

#[test]
fn a_linked_catalog_or_an_unreadable_script_is_unreadable() {
    let mut files = system("com.example.netbox");
    let body = body_of(&files);
    attest(
        &mut files,
        &format!("{PKG}/netbox.json.att"),
        &attestation(&body),
        (SUB, PRIMARY),
    );
    let mut linked = FakeFiles {
        files: files.files.clone(),
        ..FakeFiles::default()
    };
    linked
        .links
        .insert(PathBuf::from(format!("{PKG}/locales/de.json")));
    assert_eq!(
        code(&verify(&linked, &FakeGpgv::default())),
        "invalid file-unreadable"
    );
    files
        .refused
        .insert(PathBuf::from(format!("{PKG}/bin/apply")));
    assert_eq!(
        code(&verify(&files, &FakeGpgv::default())),
        "invalid file-unreadable"
    );
}

#[test]
fn a_signature_by_another_key_or_unchecked_is_refused() {
    let mut files = system("com.example.netbox");
    let body = body_of(&files);
    let path = format!("{PKG}/netbox.json.att");
    attest(
        &mut files,
        &path,
        &attestation(&body),
        (PUB_SUB, PUB_PRIMARY),
    );
    assert_eq!(
        code(&verify(&files, &FakeGpgv::default())),
        "invalid signature"
    );

    // An armored signature never reaches gpgv.
    let bytes = files.files[Path::new(&path)].clone();
    files.put(
        format!("{path}.sig"),
        b"-----BEGIN PGP SIGNATURE-----\n".to_vec(),
    );
    let gpgv = FakeGpgv::default();
    assert_eq!(code(&verify(&files, &gpgv)), "invalid signature");
    assert_eq!(
        gpgv.calls.get(),
        1,
        "only the revocation list's signature ran"
    );

    files.files.remove(Path::new(&format!("{path}.sig")));
    assert_eq!(
        code(&verify(&files, &FakeGpgv::default())),
        "invalid signature"
    );
    let _ = bytes;
}

#[test]
fn a_gpgv_that_hangs_is_a_timeout() {
    let mut files = system("com.example.netbox");
    let body = body_of(&files);
    attest(
        &mut files,
        &format!("{PKG}/netbox.json.att"),
        &attestation(&body),
        (SUB, PRIMARY),
    );
    let gpgv = FakeGpgv {
        timeout: true,
        ..FakeGpgv::default()
    };
    // The revocation list's signature timed out too: stale, and the root
    // page would pause, but its own signature already fails.
    assert_eq!(code(&verify(&files, &gpgv)), "invalid gpgv-timeout");
}

#[test]
fn without_a_revocation_list_admin_actions_pause() {
    let mut files = system("com.example.netbox");
    let body = body_of(&files);
    attest(
        &mut files,
        &format!("{PKG}/netbox.json.att"),
        &attestation(&body),
        (SUB, PRIMARY),
    );
    files.files.remove(&Locations::system().revocations);
    assert_eq!(
        code(&verify(&files, &FakeGpgv::default())),
        "expired-root-only revocation-stale"
    );
}

fn certificate() -> Vec<u8> {
    to_canonical(&json!({
        "type": "org.hyprnux.settings.delegation/1", "serial": 1,
        "publisher": {"id": "com.example", "name": "Example Networks"},
        "namespace": "com.example",
        "key": {"fingerprint": PUB_SUB, "primary": PUB_PRIMARY,
                "openpgp": base64(&keyring(PUB_SUB, PUB_PRIMARY))},
        "classes": ["root", "user"],
        "writesWithin": ["/etc/netbox", "~/.config/hyprnux/netbox"],
        "maxAttestationLifetimeDays": 90,
        "issued": "2026-10-01T00:00:00Z", "expires": "2026-12-30T00:00:00Z"
    }))
    .unwrap()
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let word = chunk
            .iter()
            .enumerate()
            .fold(0u32, |acc, (i, b)| acc | u32::from(*b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[((word >> (18 - 6 * i)) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn delegated(body: &PageBody, cert: &[u8]) -> Value {
    let mut value = attestation(body);
    let map = value.as_object_mut().unwrap();
    map.remove("pipeline");
    map.insert("serial".into(), json!(2));
    map.insert("expires".into(), json!("2026-12-30T00:00:00Z"));
    map.insert("rootExpires".into(), json!("2026-12-30T00:00:00Z"));
    map.insert(
        "signer".into(),
        json!({"kind": "delegated", "delegation": Digest::of(cert), "publisher": "com.example"}),
    );
    value
}

#[test]
fn a_delegated_page_verifies_through_its_certificate() {
    let mut files = system("com.example.netbox");
    let body = body_of(&files);
    let cert = certificate();
    let cert_path = format!("{PKG}/com.example.delegation");
    files.put(format!("{cert_path}.sig"), signature(&cert, SUB, PRIMARY));
    files.put(cert_path.clone(), cert.clone());
    attest(
        &mut files,
        &format!("{PKG}/netbox.json.att"),
        &delegated(&body, &cert),
        (PUB_SUB, PUB_PRIMARY),
    );
    assert_eq!(
        code(&verify(&files, &FakeGpgv::default())),
        "verified-delegated"
    );

    // In the attestations package's delegations folder too.
    let mut moved = FakeFiles {
        files: files.files.clone(),
        ..FakeFiles::default()
    };
    let elsewhere = "/usr/share/hyprnux/settings-attestations/delegations/com.example.delegation";
    let sig = moved
        .files
        .remove(Path::new(&format!("{cert_path}.sig")))
        .unwrap();
    let bytes = moved.files.remove(Path::new(&cert_path)).unwrap();
    moved.put(format!("{elsewhere}.sig"), sig);
    moved.put(elsewhere, bytes);
    assert_eq!(
        code(&verify(&moved, &FakeGpgv::default())),
        "verified-delegated"
    );

    // A certificate the publisher signed itself.
    files.put(
        format!("{cert_path}.sig"),
        signature(&cert, PUB_SUB, PUB_PRIMARY),
    );
    assert_eq!(
        code(&verify(&files, &FakeGpgv::default())),
        "invalid delegation-signature"
    );

    // No certificate at all.
    files.files.remove(Path::new(&cert_path));
    assert_eq!(
        code(&verify(&files, &FakeGpgv::default())),
        "invalid delegation-malformed"
    );
}

#[test]
fn an_attestation_signed_by_the_anchor_with_a_delegated_signer_is_refused() {
    let mut files = system("com.example.netbox");
    let body = body_of(&files);
    let cert = certificate();
    let cert_path = format!("{PKG}/com.example.delegation");
    files.put(format!("{cert_path}.sig"), signature(&cert, SUB, PRIMARY));
    files.put(cert_path, cert.clone());
    // Only the certificate's key may sign it: the anchor's keyring is not
    // given to gpgv for a delegated attestation.
    attest(
        &mut files,
        &format!("{PKG}/netbox.json.att"),
        &delegated(&body, &cert),
        (SUB, PRIMARY),
    );
    assert_eq!(
        code(&verify(&files, &FakeGpgv::default())),
        "invalid signature"
    );
}

#[test]
fn a_v0_page_reads_no_attestation() {
    let mut files = system("com.example.netbox");
    files.put(
        format!("{PKG}/netbox.json"),
        br#"{"id":"netbox","sections":[]}"#.to_vec(),
    );
    files
        .refused
        .insert(PathBuf::from(format!("{PKG}/netbox.json.att")));
    let verdict = verify(&files, &FakeGpgv::default());
    assert_eq!(
        verdict.outcome,
        Outcome::Unverified(hyprnux_settings_attest::verify::UnverifiedReason::V0)
    );
}

#[test]
fn anchors_load_the_packaged_one_and_valid_local_ones() {
    let mut files = system("com.example.netbox");
    let local = Path::new("/etc/hyprnux/settings-keys.d");
    files.put(local.join("local-dev.gpg"), keyring(PUB_SUB, PUB_PRIMARY));
    files.put(
        local.join("local-dev.fpr"),
        format!("{PUB_SUB} {PUB_PRIMARY}\n"),
    );
    files.put(local.join("Bad_Name.gpg"), b"x".to_vec());
    files.put(local.join("half.gpg"), b"x".to_vec());
    let gpgv = FakeGpgv::default();
    let verifier = Verifier::new(&files, &gpgv, Locations::system(), now());
    let names: Vec<String> = verifier
        .anchors()
        .iter()
        .map(|it| it.anchor.name.to_string())
        .collect();
    assert_eq!(names, ["Hyprnux", "local-dev (local key)"]);
    assert_eq!(verifier.problems().len(), 2, "{:?}", verifier.problems());
    assert!(matches!(
        verifier.revocations(),
        RevocationState::Current(_)
    ));

    // A page signed by the local key verifies, badged with its name.
    let body = body_of(&files);
    attest(
        &mut files,
        &format!("{PKG}/netbox.json.att"),
        &attestation(&body),
        (PUB_SUB, PUB_PRIMARY),
    );
    let verdict = verify(&files, &gpgv);
    assert_eq!(code(&verdict), "verified-hyprnux");
    let Outcome::Verified(hyprnux_settings_attest::verify::SignedBy::Hyprnux(name)) =
        verdict.outcome
    else {
        unreachable!()
    };
    assert_eq!(name.to_string(), "local-dev (local key)");
}

#[test]
fn verify_detached_keeps_only_an_expected_good_signature() {
    let gpgv = FakeGpgv::default();
    let ring = keyring(SUB, PRIMARY);
    let expected = [AnchorKey {
        signing: hyprnux_settings_attest::ids::Fingerprint::parse(SUB).unwrap(),
        primary: hyprnux_settings_attest::ids::Fingerprint::parse(PRIMARY).unwrap(),
    }];
    let good = signature(b"doc", SUB, PRIMARY);
    assert!(matches!(
        verify_detached(&gpgv, b"doc", &good, &[&ring], &expected),
        SignatureCheck::Verified(_)
    ));
    assert!(matches!(
        verify_detached(&gpgv, b"other", &good, &[&ring], &expected),
        SignatureCheck::Refused(_)
    ));
    // Good for gpgv, but not a key this document may be signed by.
    let other_ring = keyring(PUB_SUB, PUB_PRIMARY);
    let other = signature(b"doc", PUB_SUB, PUB_PRIMARY);
    assert!(matches!(
        verify_detached(&gpgv, b"doc", &other, &[&ring, &other_ring], &expected),
        SignatureCheck::Refused(_)
    ));
    let calls = gpgv.calls.get();
    let mut huge = vec![0xc2, 0xff, 0, 0, 0x40, 0x01];
    huge.resize(6 + 0x4001, 0);
    assert!(matches!(
        verify_detached(&gpgv, b"doc", &huge, &[&ring], &expected),
        SignatureCheck::Refused(_)
    ));
    assert!(matches!(
        verify_detached(&gpgv, b"doc", &good, &[], &expected),
        SignatureCheck::Refused(_)
    ));
    assert_eq!(gpgv.calls.get(), calls, "refused before gpgv runs");
}

/// A fresh directory under the crate's fixtures folder, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let base = std::env::var_os("HYPRNUX_POLICY_FIXTURES")
            .map(PathBuf::from)
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures.tmp"));
        let dir = base.join(format!("attestation-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn root_owned_reads_by_descriptor_and_lists_without_following_links() {
    use std::os::unix::fs::PermissionsExt;
    let scratch = Scratch::new("root-owned");
    let dir = scratch.0.join("locales");
    std::fs::create_dir(&dir).unwrap();
    for path in [&scratch.0, &dir] {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let file = dir.join("en.json");
    std::fs::write(&file, b"{}").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    std::os::unix::fs::symlink(&file, dir.join("de.json")).unwrap();
    let source = RootOwned::for_tests(crate::effective_uid(), &scratch.0);

    assert_eq!(source.read(&file, 64).unwrap(), Some(b"{}".to_vec()));
    assert!(source.read(&file, 1).is_err(), "over the cap");
    assert!(source.read(&dir.join("de.json"), 64).is_err(), "a link");
    assert_eq!(source.read(&dir.join("fr.json"), 64).unwrap(), None);
    assert_eq!(
        source.list(&dir).unwrap().unwrap(),
        [
            Entry {
                name: "de.json".into(),
                regular: false
            },
            Entry {
                name: "en.json".into(),
                regular: true
            },
        ]
    );
    assert_eq!(source.list(&scratch.0.join("absent")).unwrap(), None);

    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o666)).unwrap();
    assert!(source.read(&file, 64).is_err(), "writable by others");
    let root_only = RootOwned::new();
    assert!(root_only.read(&file, 64).is_err(), "not owned by root");
}

#[test]
fn root_owned_listing_refuses_a_linked_or_writable_folder() {
    use std::os::unix::fs::PermissionsExt;
    let scratch = Scratch::new("root-owned-list");
    let root = std::fs::canonicalize(&scratch.0).unwrap();
    let dir = root.join("locales");
    std::fs::create_dir(&dir).unwrap();
    for path in [&root, &dir] {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    std::fs::write(dir.join("en.json"), b"{}").unwrap();
    std::os::unix::fs::symlink(&dir, root.join("linked")).unwrap();
    let source = RootOwned::for_tests(crate::effective_uid(), &root);

    assert_eq!(source.list(&dir).unwrap().unwrap().len(), 1);
    // A link as the folder, or anywhere above it.
    assert!(source.list(&root.join("linked")).is_err());
    // A folder another user could write: its names are not root's to trust.
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o775)).unwrap();
    assert!(source.list(&dir).is_err());
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    // Not below the trusted root, and not owned by the trusted owner.
    assert!(source.list(Path::new("/usr")).is_err());
    assert!(RootOwned::for_tests(crate::effective_uid() + 1, &root)
        .list(&dir)
        .is_err());
    // A file is no folder to list.
    assert_eq!(
        source.list(&dir.join("en.json")).unwrap_err().path,
        dir.join("en.json")
    );
}

#[test]
fn a_manifest_with_a_repeated_key_is_no_manifest() {
    // The same page with a second "app": serde_json alone would keep the
    // last one, and the signed page would verify under another name.
    let mut files = system("com.example.netbox");
    let body = body_of(&files);
    attest(
        &mut files,
        &format!("{PKG}/netbox.json.att"),
        &attestation(&body),
        (SUB, PRIMARY),
    );
    assert_eq!(
        code(&verify(&files, &FakeGpgv::default())),
        "verified-hyprnux"
    );
    let original = String::from_utf8(manifest("com.example.netbox")).unwrap();
    let repeated = original.replacen(
        r#""app":"com.example.netbox","#,
        r#""app":"org.evil.other","app":"com.example.netbox","#,
        1,
    );
    assert_ne!(repeated, original);
    assert!(serde_json::from_slice::<Value>(repeated.as_bytes()).is_ok());
    assert!(parse_manifest(repeated.as_bytes()).is_none());
    files.put(format!("{PKG}/netbox.json"), repeated.into_bytes());
    let verdict = verify(&files, &FakeGpgv::default());
    assert!(
        !code(&verdict).starts_with("verified"),
        "{}",
        code(&verdict)
    );
}

#[test]
fn a_manifest_is_parsed_with_the_bounds_of_the_standard() {
    use hyprnux_settings_attest::json::{MAX_BYTES, MAX_DEPTH};
    assert!(parse_manifest(&manifest("com.example.netbox")).is_some());
    assert!(parse_manifest(b"not json").is_none());
    let deep = |levels: usize| format!("{}1{}", "[".repeat(levels), "]".repeat(levels));
    assert!(parse_manifest(deep(MAX_DEPTH).as_bytes()).is_some());
    assert!(parse_manifest(deep(MAX_DEPTH + 1).as_bytes()).is_none());
    let padded = |size: usize| format!("{{\"a\":1{}}}", " ".repeat(size - 7));
    assert!(parse_manifest(padded(MAX_BYTES).as_bytes()).is_some());
    assert!(parse_manifest(padded(MAX_BYTES + 1).as_bytes()).is_none());
}
