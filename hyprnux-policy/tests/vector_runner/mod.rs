// The library compiles this file too, as `test_data::vector_runner`
// (features `test-data` and `test-trust`): std, serde_json and
// hyprnux_policy only.
//! The runner of the shared vectors (`tests/vectors/index.json`, the
//! README describes the format): this crate's own test (`tests/vectors.rs`)
//! and every consumer's (Settings' own vector test, built in its
//! own dependency graph, through `test_data::vector_runner`) run the same
//! vectors through it.
//!
//! Each vector gets a directory standing in for `/` and is checked with
//! `Trust::for_tests(<your uid>, <that directory>)`.

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use hyprnux_policy::{read_locks, validate_path, LeafType, Schema, Trust};
use serde_json::{Map, Value};

/// `parent/run-<pid>`, created empty: one directory per run, so a debug
/// and a release run never share one.
fn fixtures_base(parent: &Path) -> PathBuf {
    let base = parent.join(format!("run-{}", std::process::id()));
    if fs::symlink_metadata(&base).is_ok() {
        // A pid reused from an earlier run that did not clean up.
        open_and_remove(&base);
    }
    fs::create_dir_all(&base).expect("create the fixtures directory");
    base
}

/// Removes `dir`, first giving back the search bit some vectors take away.
fn open_and_remove(dir: &Path) {
    let mut stack = vec![dir.to_owned()];
    while let Some(here) = stack.pop() {
        let Ok(meta) = fs::symlink_metadata(&here) else {
            continue;
        };
        if meta.is_dir() {
            fs::set_permissions(&here, fs::Permissions::from_mode(0o755)).unwrap();
            for entry in fs::read_dir(&here).unwrap() {
                stack.push(entry.unwrap().path());
            }
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn mode(v: &Value, default: u32) -> u32 {
    str_field(v, "mode").map_or(default, |m| u32::from_str_radix(m, 8).expect("octal mode"))
}

/// `/etc/x` → `<root>/etc/x`; anything not absolute is kept as is.
fn reroot(root: &Path, path: &str) -> PathBuf {
    match path.strip_prefix('/') {
        Some("") => root.to_owned(),
        Some(rest) => root.join(rest),
        None => PathBuf::from(path),
    }
}

/// Creates the missing directories from `root` to `dir`, mode 0755
/// whatever the umask.
fn make_dirs(root: &Path, dir: &Path) {
    let mut here = root.to_owned();
    for part in dir.strip_prefix(root).expect("below the root").components() {
        here.push(part);
        if fs::symlink_metadata(&here).is_err() {
            fs::create_dir(&here).unwrap();
            fs::set_permissions(&here, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
}

fn build_fixture(vectors: &Path, root: &Path, ops: &[Value], used: &mut BTreeSet<String>) {
    for op in ops {
        if let Some(p) = str_field(op, "file") {
            let path = reroot(root, p);
            make_dirs(root, path.parent().unwrap());
            let bytes = if let Some(from) = str_field(op, "from") {
                used.insert(from.to_owned());
                fs::read(vectors.join(from)).expect(from)
            } else if let Some(text) = str_field(op, "text") {
                text.as_bytes().to_vec()
            } else if let Some(size) = op.get("size").and_then(Value::as_u64) {
                let mut b = b"{}".to_vec();
                b.resize(size as usize, b' ');
                b
            } else {
                panic!("file op needs from, text or size: {op}");
            };
            fs::write(&path, bytes).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(mode(op, 0o644))).unwrap();
        } else if let Some(p) = str_field(op, "dir") {
            let path = reroot(root, p);
            make_dirs(root, &path);
            fs::set_permissions(&path, fs::Permissions::from_mode(mode(op, 0o755))).unwrap();
        } else if let Some(p) = str_field(op, "symlink") {
            let path = reroot(root, p);
            make_dirs(root, path.parent().unwrap());
            symlink(str_field(op, "target").expect("symlink target"), &path).unwrap();
        } else if let Some(p) = str_field(op, "fifo") {
            let path = reroot(root, p);
            make_dirs(root, path.parent().unwrap());
            let status = std::process::Command::new("mkfifo")
                .arg(&path)
                .status()
                .unwrap();
            assert!(status.success(), "mkfifo {}", path.display());
            fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        } else {
            panic!("unknown fixture op: {op}");
        }
    }
}

fn schema(index: &Value, vector: &Value) -> Schema {
    let spec = match &vector["schema"] {
        Value::String(name) => &index["schemas"][name.as_str()],
        inline => inline,
    };
    let entries = spec
        .as_object()
        .expect("schema object")
        .iter()
        .map(|(k, t)| {
            let ty = t
                .as_str()
                .and_then(LeafType::from_name)
                .expect("leaf type name");
            (k.clone(), ty)
        });
    Schema::new(entries).expect("valid schema")
}

/// The verdict as the index spells it.
fn verdict(
    result: Result<Option<hyprnux_policy::Locks>, hyprnux_policy::Error>,
    root: &Path,
) -> Value {
    match result {
        Ok(None) => serde_json::json!({ "verdict": "none" }),
        Ok(Some(locks)) => {
            let source = locks
                .source
                .strip_prefix(root)
                .map(|p| format!("/{}", p.display()));
            serde_json::json!({
                "verdict": "ok",
                "source": source.unwrap_or_else(|_| locks.source.display().to_string()),
                "locks": Value::Object(locks.values.into_iter().collect::<Map<_, _>>()),
            })
        }
        Err(e) => {
            // Every error renders a message naming its file.
            assert!(
                e.to_string().starts_with(&e.path().display().to_string()),
                "{e}"
            );
            serde_json::json!({ "verdict": "err", "kind": e.code() })
        }
    }
}

/// Runs every vector of `vectors_dir/index.json`, its fixtures built under
/// `fixtures/run-<pid>/` (removed after), and panics with every vector
/// whose verdict differs from its `expect`.
pub fn run_all(vectors_dir: &Path, fixtures: &Path) {
    let index: Value =
        serde_json::from_slice(&fs::read(vectors_dir.join("index.json")).unwrap()).unwrap();
    let base = fixtures_base(fixtures);
    let mut used = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut failures = Vec::new();
    let vectors = index["vectors"].as_array().expect("vectors array");

    for (i, vector) in vectors.iter().enumerate() {
        let name = str_field(vector, "name").expect("vector name");
        assert!(
            names.insert(name.to_owned()),
            "duplicate vector name {name}"
        );

        let got = if let Some(p) = str_field(vector, "validate") {
            match validate_path(Path::new(p), &Trust::system()) {
                Ok(()) => serde_json::json!({ "verdict": "ok" }),
                Err(e) => serde_json::json!({ "verdict": "err", "kind": e.code() }),
            }
        } else {
            let root = base.join(format!("{i:03}"));
            fs::create_dir(&root).unwrap();
            fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
            build_fixture(
                vectors_dir,
                &root,
                vector["fixture"].as_array().expect("fixture array"),
                &mut used,
            );

            let me = fs::metadata(&base).unwrap().uid();
            let owner = match str_field(vector, "owner") {
                None | Some("self") => me,
                Some("other") => me.wrapping_add(1),
                Some(o) => panic!("owner must be self or other, not {o}"),
            };
            let candidates: Vec<PathBuf> = vector
                .get("candidates")
                .unwrap_or(&index["default_candidates"])
                .as_array()
                .expect("candidates array")
                .iter()
                .map(|c| reroot(&root, c.as_str().expect("candidate string")))
                .collect();
            verdict(
                read_locks(
                    &candidates,
                    &schema(&index, vector),
                    &Trust::for_tests(owner, &root),
                ),
                &root,
            )
        };
        if got != vector["expect"] {
            failures.push(format!(
                "{i:03} {name}: expected {}, got {got}",
                vector["expect"]
            ));
        }
    }

    open_and_remove(&base);

    let on_disk: BTreeSet<String> = fs::read_dir(vectors_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n != "index.json")
        .collect();
    let unused: Vec<_> = on_disk.difference(&used).collect();
    assert!(unused.is_empty(), "vector files no vector uses: {unused:?}");
    assert!(
        failures.is_empty(),
        "{} of {} vectors failed:\n{}",
        failures.len(),
        vectors.len(),
        failures.join("\n")
    );
}
