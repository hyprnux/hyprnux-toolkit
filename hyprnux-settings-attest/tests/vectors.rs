//! The vector tables of `tests/vectors/`: the
//! capability extraction over a sample of the shipped pages and one
//! synthetic page per right-bearing field, canonical JSON edge cases, the
//! delegation scope, the date rules and the exact type rule.
//!
//! `HYPRNUX_ATTEST_BLESS=1` rewrites the expected capabilities of the
//! corpus entries from the current extraction (review the diff by hand:
//! the synthetic entries are never rewritten).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use hyprnux_settings_attest::canonical::{parse_canonical, to_canonical, CanonicalError};
use hyprnux_settings_attest::capabilities::{extract, Capabilities, Class, Item, Right};
use hyprnux_settings_attest::documents::{Attestation, Delegation, Revocations};
use hyprnux_settings_attest::ids::{Digest, Timestamp};
use hyprnux_settings_attest::page::{compute, Kind, PageBody, PageFiles, PageSource, PageTag};
use hyprnux_settings_attest::verify::{
    check_attestation, check_delegation_dates, check_scope, Freshness,
};
use serde_json::{json, Value};

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")
}

fn load(name: &str) -> Value {
    let path = dir().join("vectors").join(name);
    serde_json::from_slice(&std::fs::read(&path).unwrap())
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn text<'a>(value: &'a Value, field: &str) -> &'a str {
    value[field]
        .as_str()
        .unwrap_or_else(|| panic!("{field} in {value}"))
}

#[test]
fn extraction() {
    let mut vectors = load("extraction.json");
    for vector in vectors["synthetic"].as_array().unwrap() {
        let found = serde_json::to_value(extract(&vector["manifest"])).unwrap();
        assert_eq!(found, vector["capabilities"], "{}", text(vector, "name"));
    }
    let bless = std::env::var_os("HYPRNUX_ATTEST_BLESS").is_some();
    for vector in vectors["corpus"].as_array_mut().unwrap() {
        let path = dir().join("fixtures").join(text(vector, "manifest"));
        let manifest: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let found = serde_json::to_value(extract(&manifest)).unwrap();
        if bless {
            vector["capabilities"] = found;
        } else {
            assert_eq!(found, vector["capabilities"], "{}", text(vector, "name"));
        }
    }
    if bless {
        let mut out = serde_json::to_string_pretty(&vectors).unwrap();
        out.push('\n');
        std::fs::write(dir().join("vectors/extraction.json"), out).unwrap();
    }
}

#[test]
fn every_corpus_extraction_is_canonical_and_parses_back() {
    for vector in load("extraction.json")["corpus"].as_array().unwrap() {
        let bytes = to_canonical(&vector["capabilities"]).unwrap();
        let value = parse_canonical(&bytes).unwrap();
        let caps: Capabilities = serde_json::from_value(value).unwrap();
        assert_eq!(serde_json::to_value(caps).unwrap(), vector["capabilities"]);
    }
}

/// The page body of the netbox root script example (`fixtures/netbox`): its
/// capabilities, written out by hand.
#[test]
fn the_netbox_example_body() {
    let root = dir().join("fixtures/netbox");
    let manifest = std::fs::read(root.join("action-root-script.json")).unwrap();
    let mut files = PageFiles::default();
    files.bound.insert(
        "settings-actions/set-hostname".into(),
        std::fs::read(root.join("settings-actions/set-hostname")).unwrap(),
    );
    files.catalogs.insert(
        "locales/en.json".into(),
        std::fs::read(root.join("locales/en.json")).unwrap(),
    );
    let body = compute(
        &PageSource {
            manifest: &manifest,
            package_folder: "netbox",
            page_path: "action-root-script.json",
        },
        &files,
    )
    .unwrap();
    assert_eq!(
        serde_json::to_value(&body.capabilities).unwrap(),
        json!({
            "class": "root",
            "items": [
                {"class": "root", "flags": ["confirm"], "ref": "action:hostName.apply", "right": "root"},
                {"class": "readOnly", "flags": [], "ref": "export:hostName.apply@1", "right": "own"},
                {"class": "user", "flags": [], "ref": "file:~/.config/hyprnux/netbox/settings.json", "right": "own"}
            ],
            "requires": ["actions@1", "exports@1", "root@1", "scripts@1"],
            "writes": ["/etc/netbox/hostname.conf", "~/.config/hyprnux/netbox/settings.json"]
        })
    );
    assert_eq!(
        body.scripts["settings-actions/set-hostname"].as_str(),
        "a675b1ef5382b0046eedb35ebfefbca391bbed2414604aff33956b70d6bfa75d"
    );
    assert_eq!(body.app, "com.example.netbox");
    assert_eq!(body.kind, Kind::Page);
    assert_eq!(body.catalogs.len(), 1);
    // The manifest's own `requires` is the derived set.
    let value: Value = serde_json::from_slice(&manifest).unwrap();
    assert_eq!(
        value["requires"],
        serde_json::to_value(&body.capabilities.requires).unwrap()
    );
    let bytes = body.canonical_bytes().unwrap();
    assert_eq!(PageBody::parse(&bytes).unwrap(), body);
    assert_eq!(body.digest().unwrap(), Digest::of(&bytes));
}

fn canonical_error(error: &CanonicalError) -> &'static str {
    match error {
        CanonicalError::Syntax(_) => "syntax",
        CanonicalError::Null => "null",
        CanonicalError::Number(_) => "number",
        CanonicalError::NonAsciiKey(_) => "non-ascii-key",
        CanonicalError::NotCanonical => "not-canonical",
    }
}

fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn canonical_json() {
    let vectors = load("canonical.json");
    for vector in vectors["serialize"].as_array().unwrap() {
        let name = text(vector, "name");
        let bytes = to_canonical(&vector["value"]).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(
            String::from_utf8(bytes.clone()).unwrap(),
            text(vector, "canonical"),
            "{name}"
        );
        assert_eq!(parse_canonical(&bytes).unwrap(), vector["value"], "{name}");
    }
    for vector in vectors["refuse"].as_array().unwrap() {
        let error = to_canonical(&vector["value"]).expect_err(text(vector, "name"));
        assert_eq!(
            canonical_error(&error),
            text(vector, "error"),
            "{}",
            text(vector, "name")
        );
    }
    for vector in vectors["parse"].as_array().unwrap() {
        let bytes = match vector.get("hex") {
            Some(digits) => hex(digits.as_str().unwrap()),
            None => text(vector, "text").as_bytes().to_vec(),
        };
        assert_eq!(
            parse_canonical(&bytes).is_ok(),
            vector["ok"].as_bool().unwrap(),
            "{}",
            text(vector, "name")
        );
    }
}

fn class(name: &str) -> Class {
    Class::from_name(name).unwrap()
}

fn sorted_names(values: &Value) -> Vec<String> {
    let mut names: Vec<String> = values
        .as_array()
        .unwrap()
        .iter()
        .map(|it| it.as_str().unwrap().to_owned())
        .collect();
    names.sort();
    names
}

fn certificate(fields: &Value) -> Delegation {
    let namespace = text(fields, "namespace");
    let value = json!({
        "type": "org.hyprnux.settings.delegation/1",
        "serial": 1,
        "publisher": {"id": namespace, "name": "Example"},
        "namespace": namespace,
        "key": {"fingerprint": "C".repeat(40), "primary": "D".repeat(40), "openpgp": "AAAA"},
        "classes": sorted_names(&fields["classes"]),
        "writesWithin": sorted_names(&fields["writesWithin"]),
        "maxAttestationLifetimeDays": 90,
        "issued": "2026-10-01T00:00:00Z",
        "expires": "2026-12-30T00:00:00Z"
    });
    Delegation::parse(&to_canonical(&value).unwrap()).unwrap()
}

fn body(app: &str, classes: &Value, writes: &Value) -> PageBody {
    let items: Vec<Item> = classes
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(i, name)| Item {
            class: class(name.as_str().unwrap()),
            flags: Vec::new(),
            reference: format!("item:{i}"),
            right: Right::Own,
        })
        .collect();
    PageBody {
        doc_type: PageTag,
        app: app.to_owned(),
        page_id: "page".into(),
        kind: Kind::Page,
        page_path: "page.json".into(),
        schema_version: 1,
        manifest_sha256: Digest::of(b""),
        catalogs: BTreeMap::new(),
        scripts: BTreeMap::new(),
        companions: BTreeMap::new(),
        providers: BTreeMap::new(),
        shortcut_catalogs: BTreeMap::new(),
        capabilities: Capabilities {
            class: items
                .iter()
                .map(|it| it.class)
                .max()
                .unwrap_or(Class::ReadOnly),
            items,
            requires: Vec::new(),
            writes: sorted_names(writes),
        },
    }
}

#[test]
fn delegation_scope() {
    for vector in load("scope.json").as_array().unwrap() {
        let body = body(text(vector, "app"), &vector["classes"], &vector["writes"]);
        let found = match check_scope(&body, &certificate(&vector["certificate"])) {
            Ok(()) => "ok",
            Err(reason) => reason.code(),
        };
        assert_eq!(found, text(vector, "expect"), "{}", text(vector, "name"));
    }
}

fn dated_certificate(fields: &Value) -> Delegation {
    let value = json!({
        "type": "org.hyprnux.settings.delegation/1",
        "serial": 1,
        "publisher": {"id": "com.example", "name": "Example"},
        "namespace": "com.example",
        "key": {"fingerprint": "C".repeat(40), "primary": "D".repeat(40), "openpgp": "AAAA"},
        "classes": ["readOnly", "root", "system", "user"],
        "writesWithin": ["/etc/x"],
        "maxAttestationLifetimeDays": fields.get("maxDays").cloned().unwrap_or(json!(90)),
        "issued": fields["issued"],
        "expires": fields["expires"]
    });
    Delegation::parse(&to_canonical(&value).unwrap()).unwrap()
}

#[test]
fn date_rules() {
    let vectors = load("dates.json");
    for vector in vectors["attestations"].as_array().unwrap() {
        let name = text(vector, "name");
        let delegated = text(vector, "signer") == "delegated";
        let mut value = json!({
            "type": "org.hyprnux.settings.attestation/1",
            "app": "com.example.netbox",
            "pageId": "netbox",
            "pageDigest": Digest::of(b"page"),
            "manifestSha256": Digest::of(b"manifest"),
            "class": vector["class"],
            "appVersion": "1.0-1",
            "serial": 1,
            "issued": vector["issued"],
            "expires": vector["expires"],
            "signer": if delegated {
                json!({"kind": "delegated", "delegation": Digest::of(b"cert"), "publisher": "com.example"})
            } else {
                json!({"kind": "hyprnux"})
            }
        });
        if let Some(root) = vector.get("rootExpires") {
            value["rootExpires"] = root.clone();
        }
        let pipeline = vector
            .get("pipeline")
            .and_then(Value::as_bool)
            .unwrap_or(!delegated);
        if pipeline {
            value["pipeline"] = json!({"generation": 1, "checks": "1", "models": ["a", "b"],
                                       "prompts": Digest::of(b"p")});
        }
        let attestation = Attestation::parse(&to_canonical(&value).unwrap())
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let certificate = vector.get("certificate").map(dated_certificate);
        let now = Timestamp::parse(text(vector, "now")).unwrap().time();
        let found = match check_attestation(&attestation, certificate.as_ref(), now) {
            Ok(Freshness::Current) => "current",
            Ok(Freshness::Expired) => "expired",
            Err(reason) => reason.code(),
        };
        assert_eq!(found, text(vector, "expect"), "{name}");
    }
    for vector in vectors["certificates"].as_array().unwrap() {
        let certificate = dated_certificate(vector);
        let now = Timestamp::parse(text(vector, "now")).unwrap().time();
        let found = match check_delegation_dates(&certificate, now) {
            Ok(()) => "ok",
            Err(reason) => reason.code(),
        };
        assert_eq!(found, text(vector, "expect"), "{}", text(vector, "name"));
    }
}

/// What a reader says of `bytes`: `ok`, `type` or another refusal.
fn read(reader: &str, bytes: &[u8]) -> String {
    use hyprnux_settings_attest::documents::DocumentError;
    let verdict = |result: Result<(), DocumentError>| match result {
        Ok(()) => "ok".to_owned(),
        Err(DocumentError::Type { .. }) => "type".to_owned(),
        Err(other) => format!("other: {other}"),
    };
    match reader {
        "attestation" => verdict(Attestation::parse(bytes).map(drop)),
        "delegation" => verdict(Delegation::parse(bytes).map(drop)),
        "revocations" => verdict(Revocations::parse(bytes).map(drop)),
        "page" => verdict(PageBody::parse(bytes).map(drop)),
        _ => panic!("no reader {reader}"),
    }
}

#[test]
fn the_exact_type_rule() {
    let vectors = load("types.json");
    let readers: Vec<&str> = vectors["readers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|it| it.as_str().unwrap())
        .collect();
    let documents = vectors["documents"].as_object().unwrap();
    assert_eq!(documents.len(), readers.len());
    for (kind, document) in documents {
        let bytes = to_canonical(document).unwrap();
        for reader in &readers {
            let expected = if *reader == kind.as_str() {
                "ok"
            } else {
                "type"
            };
            assert_eq!(read(reader, &bytes), expected, "{kind} read as {reader}");
        }
        for near in vectors["nearMisses"].as_array().unwrap() {
            let mut changed = document.clone();
            changed["type"] = near.clone();
            let bytes = to_canonical(&changed).unwrap();
            for reader in &readers {
                assert_eq!(
                    read(reader, &bytes),
                    "type",
                    "{kind} typed {near} read as {reader}"
                );
            }
        }
        let mut untyped = document.clone();
        untyped.as_object_mut().unwrap().remove("type");
        let mut numbered = document.clone();
        numbered["type"] = json!(1);
        for changed in [untyped, numbered] {
            let bytes = to_canonical(&changed).unwrap();
            for reader in &readers {
                assert_eq!(read(reader, &bytes), "type", "{kind} without a string type");
            }
        }
        // Valid as its own type, but not in canonical form: refused before
        // the type is even looked at.
        let pretty = serde_json::to_vec_pretty(document).unwrap();
        assert!(
            read(kind, &pretty).starts_with("other: not canonical"),
            "{kind}"
        );
    }
}
