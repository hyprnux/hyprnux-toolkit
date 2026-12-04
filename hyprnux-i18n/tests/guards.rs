//! Standing rules of this crate, checked over its own sources (security
//! review): it never reads the process environment, it forbids
//! `unsafe`, and serde_json keeps its default nesting limit.

use std::path::{Path, PathBuf};

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("src/ is readable")
        .map(|entry| entry.expect("a directory entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Every input (the language setting, the `locale.conf` text, a variable)
/// is handed in by the app: no `std::env` call, no `env::var`, no
/// `var_os`, anywhere under `src/`.
#[test]
fn the_crate_never_reads_the_process_environment() {
    let mut files = Vec::new();
    sources(&crate_dir().join("src"), &mut files);
    assert!(files.len() >= 10, "{files:?}");
    for file in files {
        let text = std::fs::read_to_string(&file).expect("a source file");
        for needle in [
            "std::env",
            "env::var",
            "var_os(",
            "env::current_dir",
            "env::args",
        ] {
            assert!(
                !text.contains(needle),
                "{} uses {needle}: the crate takes its inputs from the app",
                file.display()
            );
        }
    }
}

fn manifest() -> String {
    std::fs::read_to_string(crate_dir().join("Cargo.toml")).expect("Cargo.toml")
}

#[test]
fn unsafe_code_is_forbidden() {
    let manifest = manifest();
    let lints = manifest
        .split("[lints.rust]")
        .nth(1)
        .expect("a [lints.rust] table");
    let table = lints.split("\n[").next().unwrap_or_default();
    assert!(
        table
            .lines()
            .any(|line| line.replace(' ', "") == "unsafe_code=\"forbid\""),
        "[lints.rust] must say unsafe_code = \"forbid\""
    );
}

/// serde_json's default depth limit (128) is what bounds a catalog's
/// flattening recursion: its `unbounded_depth` feature stays off.
#[test]
fn serde_json_keeps_its_depth_limit() {
    let enabled = manifest()
        .lines()
        .map(|line| line.split('#').next().unwrap_or_default())
        .any(|line| line.contains("unbounded_depth"));
    assert!(
        !enabled,
        "serde_json's unbounded_depth feature must stay off"
    );
    // A feature another crate turns on would still unify into this one:
    // what counts is the parser's behaviour.
    let deep = format!("{}\"x\"{}", "{\"a\":".repeat(200), "}".repeat(200));
    let mut catalog = hyprnux_i18n::Catalog::default();
    catalog.add_json("deep/en.json".into(), "en", &deep, false);
    assert_eq!(catalog.problems().len(), 1, "a 200-deep file is refused");
    assert!(catalog.problems()[0].message.contains("recursion limit"));
}
