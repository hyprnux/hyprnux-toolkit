use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use super::IconName;

/// A file that only the Hyprnux meta repository holds, from the crate's
/// folder `manifest`: the first of `candidates` that `exists` (a sibling
/// folder, or the meta repository's own layout). None there: an error
/// inside the meta repository (the crate's parent is `packages`, or the
/// folder two up is `components`), where the check must not vanish;
/// `Ok(None)` for this repository alone, whose test is then skipped with
/// the line [`skip_line`] gives.
fn meta_file(
    manifest: &Path,
    candidates: &[&str],
    exists: impl Fn(&Path) -> bool,
) -> Result<Option<PathBuf>, String> {
    let mut paths = candidates.iter().map(|c| manifest.join(c));
    if let Some(path) = paths.find(|p| exists(p.as_path())) {
        return Ok(Some(path));
    }
    let parent = manifest.parent();
    let in_meta = parent.and_then(Path::file_name) == Some(OsStr::new("packages"))
        || parent.and_then(Path::parent).and_then(Path::file_name)
            == Some(OsStr::new("components"));
    if in_meta {
        return Err(format!(
            "{}: none of {}, in the Hyprnux meta repository",
            manifest.display(),
            candidates.join(", ")
        ));
    }
    Ok(None)
}

/// The line a test prints on standard error when the file it compares
/// against, `relative`, is missing because only the meta repository has it.
fn skip_line(relative: &str) -> String {
    format!("skipped: {relative} is only in the Hyprnux meta repository")
}

/// `meta_file` on a made-up layout: either candidate found; none found is
/// an error inside the meta repository, in both of its layouts, and
/// `Ok(None)` for this repository alone.
#[test]
fn meta_file_fails_in_the_meta_repository_and_skips_alone() {
    let candidates = ["sibling/f", "meta/f"];
    let none = |_: &Path| false;
    for meta in ["/m/packages/c", "/m/components/hyprnux-toolkit/c"] {
        assert!(
            meta_file(Path::new(meta), &candidates, none).is_err(),
            "{meta}"
        );
    }
    let alone = Path::new("/alone/hyprnux-toolkit/c");
    assert_eq!(meta_file(alone, &candidates, none), Ok(None));
    let meta = Path::new("/m/components/hyprnux-toolkit/c");
    let second = meta.join("meta/f");
    let found = meta_file(meta, &candidates, |p: &Path| p == second.as_path());
    assert_eq!(found, Ok(Some(second)));
}

#[test]
fn every_name_reads_back_to_its_icon() {
    for icon in IconName::ALL {
        assert_eq!(IconName::from_name(icon.name()), Some(icon), "{icon:?}");
    }
    assert_eq!(IconName::from_name("house"), Some(IconName::House));
    assert_eq!(IconName::from_name("no-such-icon"), None);
    assert_eq!(IconName::from_name("House"), None);
}

#[test]
fn the_list_holds_every_icon_once_under_a_kebab_name() {
    let icons: HashSet<IconName> = IconName::ALL.into_iter().collect();
    let names: HashSet<&str> = IconName::ALL.iter().map(IconName::name).collect();
    assert_eq!(icons.len(), IconName::ALL.len());
    assert_eq!(names.len(), IconName::ALL.len());
    for name in names {
        assert!(
            !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
            "{name}"
        );
    }
}

/// The shell's icon map (`assets/icons/phosphor.json`, synced from this
/// table by `tools/phosphor-icon-map.py`) names the same icons with the
/// same glyphs, both ways: a catalog regenerated on one side only fails
/// here instead of showing missing icons. The map missing fails inside
/// the meta repository and skips for this repository alone (`meta_file`).
#[test]
fn the_shell_icon_map_matches_this_table() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    // hyprnux-inputs: packages/hyprnux-shell/assets/icons/phosphor.json
    let candidates = [
        "../hyprnux-shell/assets/icons/phosphor.json",
        "../../../packages/hyprnux-shell/assets/icons/phosphor.json",
    ];
    let found = meta_file(manifest, &candidates, Path::exists);
    let Some(path) = found.unwrap_or_else(|error| panic!("{error}")) else {
        eprintln!("{}", skip_line("hyprnux-shell/assets/icons/phosphor.json"));
        return;
    };
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let json: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
    let icons = json["icons"].as_object().expect("an `icons` map");
    assert_eq!(icons.len(), IconName::ALL.len());
    for icon in IconName::ALL {
        assert_eq!(
            icons.get(icon.name()).and_then(serde_json::Value::as_u64),
            Some(u64::from(u32::from(icon.codepoint()))),
            "{}",
            icon.name()
        );
    }
    for (name, codepoint) in icons {
        let icon = IconName::from_name(name).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(
            codepoint.as_u64(),
            Some(u64::from(u32::from(icon.codepoint())))
        );
    }
}

#[test]
fn keywords_carry_no_catalog_markers() {
    for icon in IconName::ALL {
        assert!(
            icon.keywords().iter().all(|word| !word.starts_with('*')),
            "{icon:?}"
        );
    }
    assert!(IconName::House.keywords().contains(&"homes"));
}
