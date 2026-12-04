//! Every program built on hyprnux-ui calls `hyprnux_ui::allow_compositor()`
//! in its `main()`: without it, its window controls, theme tags and glass
//! never reach Hyprland (see `hyprland::hyprctl::allow_compositor`). The
//! call may come after what must run first (the secrets manager's
//! `harden()`, a refused launch): only its presence in `main()` is checked.
//!
//! Checked: every program of this crate and of every package beside it
//! whose `[dependencies]` (or a `[target.….dependencies]`) name
//! `hyprnux-ui`: `src/main.rs`, `src/bin/`, `examples/`, `benches/`, and
//! any `path` a `[[bin]]`, `[[example]]` or `[[bench]]` names. A program
//! that never opens a window is listed in [`NO_WINDOW`] with its reason; a
//! new program is in neither, so it fails here until someone decides.
//! Without its neighbours (this repository alone, or a package's source
//! archive) only this crate is checked, and the test says so; an entry
//! below whose package is absent is skipped with a line on standard
//! error.
//!
//! The other way round, a root program never opts in: [`ROOT_NEVER_ALLOWS`]
//! lists them, and none of their source files may name `hyprnux_ui` or
//! `allow_compositor`.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

const CALL: &str = "hyprnux_ui::allow_compositor();";

/// Packages that never run on Linux, so never meet Hyprland.
const NOT_LINUX: &[&str] = &["hyprnux-pet/win"];

/// Programs of those packages that open no window, so never need the
/// compositor: path relative to the folder that holds hyprnux-ui, and why.
/// The Store and Settings programs live in the Hyprnux meta repository;
/// the design-tokens exporter lives in this repository, beside hyprnux-ui.
const NO_WINDOW: &[(&str, &str)] = &[
    (
        "hyprnux-store/src/bin/hyprnux-store-helper.rs",
        "the Store's root helper (pkexec): package actions, no window",
    ),
    (
        "hyprnux-store/src/bin/hyprnux-store-aurbuild-check.rs",
        "an AUR build step of the Store: no window",
    ),
    (
        "hyprnux-store/src/bin/hyprnux-store-aurbuild-stage.rs",
        "an AUR build step of the Store: no window",
    ),
    (
        "hyprnux-settings/examples/provider_json_stand_in.rs",
        "a settings provider on standard input and output: no window",
    ),
    (
        "tools/design-tokens/src/main.rs",
        "exports the design tokens as JSON: no window",
    ),
];

/// Root programs that must never reach the compositor: path relative to
/// the folder that holds hyprnux-ui, and why. Neither the program nor any file its `mod` lines
/// load (`#[path]` ones included) may name [`ROOT_BANNED`] outside a `//`
/// comment. Today the refusal by default and pkexec's cleared environment
/// already keep them off Hyprland; this keeps an edit from opting them in.
const ROOT_NEVER_ALLOWS: &[(&str, &str)] = &[(
    "hyprnux-store/src/bin/hyprnux-store-helper.rs",
    "the Store's root helper, run by pkexec",
)];

/// What a root program's files never name: the crate, and the opt-in
/// under any path (a re-export included).
const ROOT_BANNED: &[&str] = &["hyprnux_ui", "allow_compositor"];

/// The line a test prints on standard error when `relative`, a file of
/// the meta repository, is not beside hyprnux-ui.
fn skip_line(relative: &str) -> String {
    format!("skipped: {relative} is only in the Hyprnux meta repository")
}

/// Whether the package that `relative` (a path relative to `packages`)
/// belongs to is there; prints [`skip_line`] when it is not.
fn package_present(packages: &Path, relative: &str) -> bool {
    let package = relative.split('/').next().unwrap_or(relative);
    let present = packages.join(package).is_dir();
    if !present {
        eprintln!("{}", skip_line(relative));
    }
    present
}

/// Every file a program loads through `mod name;` lines, itself first, in
/// inline `mod name { … }` blocks too. A declaration that no file answers
/// is an error, so nothing goes unread. The program and a `#[path]` file own
/// their folder (`name.rs` beside them); any other file's children live in
/// a folder named after it; an inline block adds its name, or its `#[path]`,
/// to its children's folder. Braces are counted per line, strings included.
fn module_tree(program: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = vec![program.to_path_buf()];
    let mut queue = vec![(program.to_path_buf(), true)];
    while let Some((file, owns_dir)) = queue.pop() {
        let source = fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let dir = file.parent().unwrap_or(Path::new(".")).to_path_buf();
        let owns_dir = owns_dir || file.file_name().is_some_and(|n| n == "mod.rs");
        let base = if owns_dir {
            dir.clone()
        } else {
            dir.join(file.file_stem().unwrap_or_default())
        };
        let mut depth = 0usize;
        let mut inline: Vec<(usize, PathBuf)> = Vec::new();
        let mut path_attr: Option<String> = None;
        for line in source.lines() {
            let line = line.split("//").next().unwrap_or("").trim();
            if let Some(rest) = line.strip_prefix("#[path") {
                path_attr = rest.split('"').nth(1).map(str::to_string);
                continue;
            }
            if line.is_empty() || line.starts_with("#[") {
                continue;
            }
            let attr = path_attr.take();
            // `#[path]` is relative to the file's folder, or the inline
            // block's; a plain `mod` to the folder its children live in.
            let anchor = inline.last().map_or(&dir, |(_, d)| d).clone();
            let current = inline.last().map_or(&base, |(_, d)| d).clone();
            let decl = line.strip_prefix("pub").map_or(line, |rest| {
                rest.trim_start()
                    .strip_prefix('(')
                    .map_or(rest, |r| r.split_once(')').map_or(r, |(_, after)| after))
            });
            if let Some(rest) = decl.trim_start().strip_prefix("mod ") {
                let rest = rest.trim();
                if let Some(name) = rest.strip_suffix(';').map(str::trim) {
                    let candidates = match &attr {
                        Some(path) => vec![(anchor.join(path), true)],
                        None => vec![
                            (current.join(format!("{name}.rs")), false),
                            (current.join(name).join("mod.rs"), false),
                        ],
                    };
                    let Some((child, child_owns)) =
                        candidates.into_iter().find(|(p, _)| p.is_file())
                    else {
                        return Err(format!("{}: `mod {name};` loads no file", file.display()));
                    };
                    if !files.contains(&child) {
                        files.push(child.clone());
                        queue.push((child, child_owns));
                    }
                } else if let Some((name, _)) = rest.split_once('{') {
                    let folder = match &attr {
                        Some(path) => anchor.join(path),
                        None => current.join(name.trim()),
                    };
                    inline.push((depth + 1, folder));
                }
            }
            for c in line.chars() {
                match c {
                    '{' => depth += 1,
                    '}' => depth = depth.saturating_sub(1),
                    _ => {}
                }
            }
            while inline.last().is_some_and(|(open, _)| *open > depth) {
                inline.pop();
            }
        }
    }
    Ok(files)
}

/// The `file: token` pairs where a root program's files name [`ROOT_BANNED`].
fn banned_names(program: &Path) -> Result<Vec<String>, String> {
    let mut found = Vec::new();
    for file in module_tree(program)? {
        let source = fs::read_to_string(&file).unwrap_or_default();
        for line in source.lines() {
            let code = line.split("//").next().unwrap_or("");
            for token in ROOT_BANNED {
                if code.contains(token) {
                    found.push(format!("{}: {token}", file.display()));
                }
            }
        }
    }
    Ok(found)
}

/// The body of the first `fn main`, up to the first line that is a lone `}`
/// at column 0, without its `//` comments.
fn main_body(source: &str) -> Option<String> {
    let start = source.find("\nfn main(")?;
    let rest = &source[start..];
    let end = rest.find("\n}\n").map_or(rest.len(), |i| i + 3);
    Some(
        rest[..end]
            .lines()
            .map(|line| line.split("//").next().unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

fn calls_allow(program: &Path) -> bool {
    let source = fs::read_to_string(program).unwrap_or_default();
    main_body(&source).is_some_and(|body| body.contains(CALL))
}

/// Whether `Cargo.toml` names `hyprnux-ui` among the dependencies a build
/// links: `[dependencies]` or a `[target.….dependencies]` table, not dev or
/// build dependencies.
fn depends_on_ui(manifest: &str) -> bool {
    let mut linked = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            linked = line == "[dependencies]"
                || (line.starts_with("[target.") && line.ends_with(".dependencies]"));
        } else if linked && line.starts_with("hyprnux-ui") {
            return true;
        }
    }
    false
}

/// The `path`s the `[[bin]]`, `[[example]]` and `[[bench]]` tables name.
fn declared_programs(manifest: &str) -> Vec<String> {
    let mut in_program = false;
    let mut paths = Vec::new();
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_program = matches!(line, "[[bin]]" | "[[example]]" | "[[bench]]");
        } else if in_program {
            if let Some(value) = line.strip_prefix("path").map(str::trim) {
                if let Some(value) = value.strip_prefix('=') {
                    paths.push(value.trim().trim_matches('"').to_string());
                }
            }
        }
    }
    paths
}

/// `dir/*.rs` and `dir/*/main.rs`.
fn programs_in(dir: &Path, out: &mut BTreeSet<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "rs") && path.is_file() {
            out.insert(path);
        } else if path.join("main.rs").is_file() {
            out.insert(path.join("main.rs"));
        }
    }
}

/// Every program of the package at `dir`.
fn programs_of(dir: &Path, manifest: &str) -> BTreeSet<PathBuf> {
    let mut programs = BTreeSet::new();
    if dir.join("src/main.rs").is_file() {
        programs.insert(dir.join("src/main.rs"));
    }
    for sub in ["src/bin", "examples", "benches"] {
        programs_in(&dir.join(sub), &mut programs);
    }
    for path in declared_programs(manifest) {
        programs.insert(dir.join(path));
    }
    programs
}

/// Package folders up to three levels under `root`, skipping build output,
/// vendored crates and hidden folders.
fn package_dirs(root: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if !path.is_dir()
            || name.starts_with('.')
            || ["target", "vendor", "fixtures"].contains(&name.as_str())
        {
            continue;
        }
        if path.join("Cargo.toml").is_file() {
            out.push(path.clone());
        }
        if depth > 1 {
            package_dirs(&path, depth - 1, out);
        }
    }
}

#[test]
fn every_program_on_hyprnux_ui_allows_the_compositor_in_main() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let packages = crate_dir.parent().unwrap();
    let relative = |path: &Path| {
        path.strip_prefix(packages)
            .unwrap_or(path)
            .to_string_lossy()
            .into_owned()
    };

    let own = fs::read_to_string(crate_dir.join("Cargo.toml")).unwrap();
    let mut programs = programs_of(crate_dir, &own);
    let mut dirs = Vec::new();
    package_dirs(packages, 3, &mut dirs);
    let mut neighbours = 0;
    for dir in dirs {
        let manifest = fs::read_to_string(dir.join("Cargo.toml")).unwrap_or_default();
        if dir == crate_dir
            || NOT_LINUX.contains(&relative(&dir).as_str())
            || !depends_on_ui(&manifest)
        {
            continue;
        }
        neighbours += 1;
        programs.extend(programs_of(&dir, &manifest));
    }

    let mut missing = Vec::new();
    let mut exempt_seen = BTreeSet::new();
    for program in &programs {
        let name = relative(program);
        if NO_WINDOW.iter().any(|(path, _)| *path == name) {
            exempt_seen.insert(name);
        } else if !calls_allow(program) {
            missing.push(name);
        }
    }

    if neighbours == 0 {
        eprintln!("no package beside hyprnux-ui: only its own programs were checked");
    } else {
        // An exemption whose program is gone (renamed, removed) is stale;
        // one whose whole package is absent is skipped with a line.
        let stale: Vec<_> = NO_WINDOW
            .iter()
            .map(|(path, _)| *path)
            .filter(|path| !exempt_seen.contains(*path))
            .filter(|path| package_present(packages, path))
            .collect();
        assert!(stale.is_empty(), "NO_WINDOW names no program: {stale:#?}");
    }
    assert!(
        missing.is_empty(),
        "main() without `{CALL}`, and not in NO_WINDOW: {missing:#?}"
    );
}

#[test]
fn the_guard_reads_main_manifests_and_folders() {
    assert!(
        main_body("x\nfn main() {\n    harden();\n    hyprnux_ui::allow_compositor();\n}\n")
            .is_some_and(|b| b.contains(CALL))
    );
    assert!(
        !main_body("x\nfn main() {\n    // hyprnux_ui::allow_compositor();\n}\n")
            .is_some_and(|b| b.contains(CALL))
    );
    assert!(!main_body(
        "x\nfn main() {\n}\nfn other() {\n    hyprnux_ui::allow_compositor();\n}\n"
    )
    .is_some_and(|b| b.contains(CALL)));
    assert!(depends_on_ui(
        "[dependencies]\nhyprnux-ui = { path = \"x\" }\n"
    ));
    assert!(depends_on_ui(
        "[target.'cfg(target_os = \"linux\")'.dependencies]\nhyprnux-ui = { path = \"x\" }\n"
    ));
    assert!(!depends_on_ui(
        "[dev-dependencies]\nhyprnux-ui = { path = \"x\" }\n"
    ));
    assert_eq!(
        declared_programs(
            "[[bin]]\nname = \"a\"\npath = \"src/a.rs\"\n[[example]]\npath = \"ex/b.rs\"\n[lib]\npath = \"src/lib.rs\"\n"
        ),
        ["src/a.rs", "ex/b.rs"]
    );
}

#[test]
fn root_programs_never_name_the_compositor_opt_in() {
    let packages = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    for &(path, why) in ROOT_NEVER_ALLOWS {
        if !package_present(packages, path) {
            continue;
        }
        let program = packages.join(path);
        assert!(
            program.is_file(),
            "ROOT_NEVER_ALLOWS names no program: {path}"
        );
        let found = banned_names(&program).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert!(
            found.is_empty(),
            "{path} ({why}) must never opt in to the compositor: {found:#?}"
        );
    }
}

#[test]
fn the_root_guard_follows_every_module_and_sees_a_call() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("compositor-root-guard");
    let _ = fs::remove_dir_all(&root);
    let write = |rel: &str, text: &str| {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    // A #[path] file owns its folder; a plain file's child sits under its
    // stem; `pub(crate)` and attributes between #[path] and `mod` count.
    // An inline block with a #[path] folder, and one without, which nests
    // a plain one.
    write(
        "bin/helper.rs",
        "#[path = \"../lib/a.rs\"]\n#[allow(dead_code)]\nmod a;\npub(crate) mod b;\n\
         #[path = \"../check\"]\nmod check {\n    pub mod e;\n}\n\
         mod outer {\n    mod inner {\n        mod f;\n    }\n}\nfn main() {}\n",
    );
    write("check/e.rs", "fn e() {}\n");
    write("bin/outer/inner/f.rs", "fn f() {}\n");
    write("lib/a.rs", "mod c;\n");
    write(
        "lib/c.rs",
        "// hyprnux_ui::allow_compositor(); in a comment\n",
    );
    write("bin/b.rs", "mod d;\n");
    write("bin/b/d.rs", "fn f() {}\n");
    let helper = root.join("bin/helper.rs");
    let tree = module_tree(&helper).unwrap();
    assert_eq!(tree.len(), 7, "{tree:#?}");
    assert!(banned_names(&helper).unwrap().is_empty());

    // The mutant: the deepest module calls the opt-in, the guard sees it.
    write(
        "bin/b/d.rs",
        "fn f() {\n    hyprnux_ui::allow_compositor();\n}\n",
    );
    let found = banned_names(&helper).unwrap();
    assert_eq!(found.len(), 2, "{found:#?}");
    assert!(found.iter().all(|f| f.contains("d.rs")));

    // A re-export under another name is named too.
    write("bin/b/d.rs", "use crate::ui::allow_compositor as go;\n");
    assert_eq!(banned_names(&helper).unwrap().len(), 1);

    // A module no file answers stops the guard instead of skipping it.
    write("lib/c.rs", "mod gone;\n");
    assert!(module_tree(&helper).unwrap_err().contains("mod gone;"));
    let _ = fs::remove_dir_all(&root);
}
