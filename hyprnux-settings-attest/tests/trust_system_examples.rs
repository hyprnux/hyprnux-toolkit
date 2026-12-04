//! The schema and the examples of the system bypass file, published in the
//! Hyprnux meta repository (these tests skip without it), against
//! `system_trust`, the code both root helper and Settings read it with: the
//! schema must say what the struct accepts, and every example must be read
//! by the code and written back byte for byte.
//!
//! There is no JSON Schema engine in this crate, so the schema is checked
//! against the struct itself (its field names, its required fields, its
//! revocation reasons, its limits), and its two key patterns are pinned
//! next to the predicates that decide the same keys in Rust.

use std::path::{Path, PathBuf};

use hyprnux_settings_attest::documents::RevocationReason;
use hyprnux_settings_attest::ids::{is_app_key, is_entry_page_id, Digest, Timestamp};
use hyprnux_settings_attest::system_trust::{self, AppPins, Pin, SystemTrust};
use serde_json::Value;

/// A file of the Hyprnux meta repository, found from the crate's folder
/// `manifest`: the first of `candidates` that `exists`. `None` when none
/// does, as when the crate is built outside that repository.
fn meta_file(
    manifest: &Path,
    candidates: &[&str],
    exists: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    candidates
        .iter()
        .map(|c| manifest.join(c))
        .find(|p| exists(p.as_path()))
}

/// `meta_file` on a made-up layout: the first candidate found, `None` when
/// none is.
#[test]
fn meta_file_finds_the_first_candidate_and_is_none_without_one() {
    let candidates = ["sibling/f", "meta/f"];
    let none = |_: &Path| false;
    for dir in [
        "/m/packages/c",
        "/m/components/hyprnux-toolkit/c",
        "/alone/c",
    ] {
        assert_eq!(meta_file(Path::new(dir), &candidates, none), None, "{dir}");
    }
    let dir = Path::new("/m/components/hyprnux-toolkit/c");
    let second = dir.join("meta/f");
    let found = meta_file(dir, &candidates, |p: &Path| p == second.as_path());
    assert_eq!(found, Some(second));
}

/// The meta repository's `docs/standard` (`meta_file`). Without it, the
/// tests print a line on stderr and compare nothing.
fn standard() -> Option<PathBuf> {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    // hyprnux-inputs: docs/standard
    let candidates = ["../../docs/standard", "../../../docs/standard"];
    let found = meta_file(manifest, &candidates, Path::exists);
    if found.is_none() {
        eprintln!("skipped: docs/standard is only in the Hyprnux meta repository");
    }
    found
}

fn read(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn schema() -> Option<Value> {
    let standard = standard()?;
    let schema =
        serde_json::from_slice(&read(&standard.join("schema/trust-system-v1.schema.json")))
            .expect("the schema is JSON");
    Some(schema)
}

/// Every `examples/documents/trust-system*.json`, by name.
fn examples() -> Option<Vec<PathBuf>> {
    let dir = standard()?.join("examples/documents");
    let mut found: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let name = path.file_name().unwrap().to_string_lossy();
            name.starts_with("trust-system") && name.ends_with(".json")
        })
        .collect();
    found.sort();
    Some(found)
}

fn names(value: &Value) -> Vec<String> {
    let mut out: Vec<String> = value
        .as_object()
        .expect("an object")
        .keys()
        .cloned()
        .collect();
    out.sort();
    out
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("an array")
        .iter()
        .map(|v| v.as_str().expect("a string").to_string())
        .collect()
}

#[test]
fn there_are_examples_of_both_shapes() {
    let Some(found) = examples() else { return };
    assert!(found.len() >= 2, "{found:?}");
    let revoked = found
        .iter()
        .filter(|path| {
            String::from_utf8(read(path))
                .unwrap()
                .contains("\"revoked\"")
        })
        .count();
    assert!(revoked >= 1, "no example holds a pin with `revoked`");
}

#[test]
fn every_example_is_read_and_written_back_byte_for_byte() {
    let Some(found) = examples() else { return };
    for path in found {
        let bytes = read(&path);
        let trust =
            system_trust::parse(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(
            String::from_utf8(system_trust::format(&trust)).unwrap(),
            String::from_utf8(bytes).unwrap(),
            "{}: the helper writes this file in another form",
            path.display()
        );
    }
}

#[test]
fn the_revoked_example_is_read_with_its_reason() {
    let Some(standard) = standard() else { return };
    let trust = system_trust::parse(&read(
        &standard.join("examples/documents/trust-system-revoked.json"),
    ))
    .unwrap();
    let pin = trust.pin("com.example.netbox", "netbox-extras").unwrap();
    assert_eq!(pin.revoked, Some(RevocationReason::Vulnerable));
    assert!(pin.copy);
    assert_eq!(
        trust.pin("com.example.netbox", "netbox").unwrap().revoked,
        None
    );
    assert!(trust.pin("folder:my-pages", "keyboard.layout").is_some());
}

#[test]
fn the_schema_names_the_fields_the_code_writes() {
    let Some(schema) = schema() else { return };
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(
        schema["properties"]["version"]["const"],
        system_trust::VERSION
    );
    assert_eq!(strings(&schema["required"]), ["version", "apps"]);
    assert_eq!(names(&schema["properties"]), ["apps", "version"]);

    let app = &schema["properties"]["apps"]["additionalProperties"];
    assert_eq!(app["additionalProperties"], false);
    assert_eq!(strings(&app["required"]), ["pages"]);
    assert_eq!(names(&app["properties"]), ["pages"]);

    // The pin: the schema's fields are exactly the struct's, `revoked` set
    // so that it shows.
    let pin = &app["properties"]["pages"]["additionalProperties"];
    assert_eq!(pin["additionalProperties"], false);
    let full = serde_json::to_value(Pin {
        accepted_at: Timestamp::parse("2026-10-17T09:30:00Z").unwrap(),
        copy: true,
        digest: Digest::of(b"page"),
        revoked: Some(RevocationReason::Other),
    })
    .unwrap();
    assert_eq!(names(&pin["properties"]), names(&full));
    // `revoked` is the one optional field.
    assert_eq!(strings(&pin["required"]), ["acceptedAt", "copy", "digest"]);

    // The reasons are the revocation list's, in its order.
    let reasons: Vec<String> = RevocationReason::ALL
        .iter()
        .map(|r| {
            serde_json::to_value(r)
                .unwrap()
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(strings(&pin["properties"]["revoked"]["enum"]), reasons);

    // And the two forms of an app key, a page id, and the digest.
    let hex = &pin["properties"]["digest"];
    assert_eq!(hex["pattern"], "^[0-9a-f]{64}$");
    assert_eq!(hex["type"], "string");
    assert_eq!(
        pin["properties"]["acceptedAt"]["pattern"],
        "^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z$"
    );
}

#[test]
fn the_schema_keys_say_what_the_predicates_decide() {
    let Some(schema) = schema() else { return };
    let app = &schema["properties"]["apps"];
    let alternatives = app["propertyNames"]["anyOf"].as_array().unwrap();
    assert_eq!(alternatives.len(), 2);
    assert_eq!(
        alternatives[0]["pattern"],
        "^[a-z][a-z0-9]*(-[a-z0-9]+)*(\\.[a-z0-9]+(-[a-z0-9]+)*)+$"
    );
    assert_eq!(alternatives[0]["maxLength"], 128);
    assert_eq!(
        alternatives[1]["pattern"],
        "^folder:[A-Za-z0-9_+@][A-Za-z0-9._+@-]*$"
    );
    for key in [
        "com.example.app",
        "org.hyprnux.settings",
        "folder:my-pages",
        "folder:a.b_c",
    ] {
        assert!(is_app_key(key), "{key}");
    }
    for key in [
        "../x",
        "folder:",
        "folder:a/b",
        "folder:.hidden",
        "Com.Example",
        "single",
    ] {
        assert!(!is_app_key(key), "{key}");
    }

    let pages = &app["additionalProperties"]["properties"]["pages"];
    let page_key = &pages["propertyNames"];
    assert_eq!(
        page_key["pattern"],
        "^(?!builtin-)[A-Za-z0-9_+@][A-Za-z0-9._+@-]*$"
    );
    assert_eq!(page_key["maxLength"], 64);
    for page in ["netbox", "Keyboard.Layout", "a-b_c+d@e", &"x".repeat(64)] {
        assert!(is_entry_page_id(page), "{page}");
    }
    for page in [
        "",
        "a/b",
        "a:b",
        ".hidden",
        "builtin-avahi",
        &"x".repeat(65),
    ] {
        assert!(!is_entry_page_id(page), "{page}");
    }
}

#[test]
fn a_file_the_schema_describes_is_one_the_code_reads() {
    // A pin with every field, built from the code's own types, written and
    // read back: the shape the schema's `properties` describe.
    let mut trust = SystemTrust::new();
    trust.apps.insert(
        "com.example.app".to_string(),
        AppPins {
            pages: [(
                "page".to_string(),
                Pin {
                    accepted_at: Timestamp::parse("2026-10-17T09:30:00Z").unwrap(),
                    copy: false,
                    digest: Digest::of(b"page"),
                    revoked: Some(RevocationReason::KeyCompromise),
                },
            )]
            .into_iter()
            .collect(),
        },
    );
    let bytes = system_trust::format(&trust);
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    let pin = &value["apps"]["com.example.app"]["pages"]["page"];
    assert_eq!(pin["revoked"], "key-compromise");
    assert_eq!(system_trust::parse(&bytes).unwrap(), trust);
}

#[test]
fn the_pages_show_the_example_file_verbatim() {
    // `3-formats` holds the revoked example in a code block, in English and
    // in French: the same bytes as the file.
    let Some(standard) = standard() else { return };
    let file = String::from_utf8(read(
        &standard.join("examples/documents/trust-system-revoked.json"),
    ))
    .unwrap();
    for page in ["3-formats.md", "3-formats.fr.md"] {
        let text = String::from_utf8(read(&standard.join(page))).unwrap();
        assert!(
            text.contains(&format!("```json\n{file}```")),
            "{page} does not show examples/documents/trust-system-revoked.json as it is"
        );
    }
}
