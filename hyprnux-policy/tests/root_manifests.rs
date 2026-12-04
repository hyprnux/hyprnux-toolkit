//! `Trust::manifests()` and its accepted-pages twin, `open_validated`,
//! `list_without_links` and `RootOwned` as real root, on the real
//! `/usr/share/hyprnux/settings.d`, `/etc/hyprnux/settings.d/unverified`
//! and `/tmp`: the owner and mode checks only mean
//! something when root owns the trusted tree and another uid owns the bad
//! file, which an unprivileged test can't set up (it would pass for the
//! wrong reason). Ignored by default: run by the Settings manifest-trust
//! test script inside a throwaway container, where
//! `/run/hyprnux-manifest-trust-test.token` holds
//! `$HYPRNUX_MANIFEST_TRUST_TOKEN`. Run anywhere else with `--ignored`, every
//! test fails at its guard rather than passing.

use std::os::unix::fs::{chown, PermissionsExt};
use std::path::{Path, PathBuf};

use hyprnux_policy::attestation::{
    list_without_links, open_dir_validated, open_validated, parse_manifest, FileSource, RootOwned,
    ACCEPTED_MANIFESTS_DIR, MAX_LISTED,
};
use hyprnux_policy::{read_capped, read_trusted, Error, Trust, MANIFESTS_DIR, MAX_MANIFEST_SIZE};

/// Panics unless this is real root inside the test container.
fn in_the_container() {
    assert_eq!(hyprnux_policy::effective_uid(), 0, "real root only");
    let token = std::env::var("HYPRNUX_MANIFEST_TRUST_TOKEN").expect("the container's token");
    let file = std::fs::read_to_string("/run/hyprnux-manifest-trust-test.token")
        .expect("the container's token file");
    assert!(!token.is_empty() && token == file, "not the test container");
}

/// A fresh `<settings.d>/<case>/` (root, 0755) holding `page.json` (root,
/// 0644, `{}`); every folder from `/` down is root's and 0755.
fn case(name: &str) -> (PathBuf, PathBuf) {
    in_the_container();
    let dir = Path::new(MANIFESTS_DIR).join(format!("policy-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for folder in ["/usr/share/hyprnux", MANIFESTS_DIR, dir.to_str().unwrap()] {
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o755)).unwrap();
        chown(folder, Some(0), Some(0)).unwrap();
    }
    let page = dir.join("page.json");
    std::fs::write(&page, b"{}").unwrap();
    std::fs::set_permissions(&page, std::fs::Permissions::from_mode(0o644)).unwrap();
    (dir, page)
}

fn code(path: &Path) -> &'static str {
    match read_trusted(path, &Trust::manifests()) {
        Ok(Some(_)) => "ok",
        Ok(None) => "none",
        Err(e) => e.code(),
    }
}

#[test]
#[ignore = "real root, in the test container only"]
fn a_root_page_0644_in_root_folders_0755_is_trusted() {
    let (_, page) = case("ok");
    assert_eq!(
        read_trusted(&page, &Trust::manifests()).unwrap().as_deref(),
        Some(&b"{}"[..])
    );
}

#[test]
#[ignore = "real root, in the test container only"]
fn a_page_or_a_folder_another_user_owns_is_refused() {
    let (_, page) = case("owner-file");
    chown(&page, Some(1000), Some(1000)).unwrap();
    assert_eq!(code(&page), "wrong_owner");
    // Group root, owner 1000: still the owner.
    chown(&page, Some(1000), Some(0)).unwrap();
    assert_eq!(code(&page), "wrong_owner");

    let (dir2, page2) = case("owner-dir");
    chown(&dir2, Some(1000), None).unwrap();
    assert_eq!(code(&page2), "wrong_owner");
    // Owned by root but in a group: still trusted while the group can't write.
    let (_, page3) = case("group-owned");
    chown(&page3, Some(0), Some(1000)).unwrap();
    assert_eq!(code(&page3), "ok");
}

#[test]
#[ignore = "real root, in the test container only"]
fn a_page_or_a_folder_its_group_or_others_can_write_is_refused() {
    for mode in [0o664, 0o646] {
        let (_, page) = case(&format!("mode-file-{mode:o}"));
        std::fs::set_permissions(&page, std::fs::Permissions::from_mode(mode)).unwrap();
        assert_eq!(code(&page), "writable", "{mode:o}");
    }
    for mode in [0o775, 0o757, 0o1777] {
        let (dir, page) = case(&format!("mode-dir-{mode:o}"));
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
        assert_eq!(code(&page), "writable", "{mode:o}");
    }
}

#[test]
#[ignore = "real root, in the test container only"]
fn a_group_writable_settings_d_refuses_every_page() {
    let (_, page) = case("settings-d-mode");
    std::fs::set_permissions(MANIFESTS_DIR, std::fs::Permissions::from_mode(0o775)).unwrap();
    let verdict = code(&page);
    std::fs::set_permissions(MANIFESTS_DIR, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(verdict, "writable");
}

#[test]
#[ignore = "real root, in the test container only"]
fn a_symlinked_page_or_folder_is_refused() {
    let (dir, page) = case("links");
    let linked = dir.join("linked.json");
    std::os::unix::fs::symlink("page.json", &linked).unwrap();
    assert_eq!(code(&linked), "symlink");
    let linked_dir = Path::new(MANIFESTS_DIR).join("policy-linked-dir");
    let _ = std::fs::remove_file(&linked_dir);
    std::os::unix::fs::symlink(&dir, &linked_dir).unwrap();
    assert_eq!(code(&linked_dir.join("page.json")), "symlink");
    assert_eq!(code(&page), "ok");
}

#[test]
#[ignore = "real root, in the test container only"]
fn a_fifo_and_an_oversized_page_are_refused() {
    let (dir, _) = case("kinds");
    let fifo = dir.join("fifo.json");
    let status = std::process::Command::new("mkfifo")
        .args(["-m", "0644"])
        .arg(&fifo)
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(code(&fifo), "not_a_regular_file");
    let big = dir.join("big.json");
    std::fs::write(&big, vec![b' '; MAX_MANIFEST_SIZE as usize + 1]).unwrap();
    std::fs::set_permissions(&big, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(code(&big), "too_large");
    std::fs::write(&big, vec![b' '; MAX_MANIFEST_SIZE as usize]).unwrap();
    assert_eq!(code(&big), "ok");
}

#[test]
#[ignore = "real root, in the test container only"]
fn a_look_alike_or_a_climb_is_outside_the_system_folder() {
    in_the_container();
    let look_alike = format!("{MANIFESTS_DIR}-x");
    std::fs::create_dir_all(&look_alike).unwrap();
    std::fs::write(format!("{look_alike}/page.json"), b"{}").unwrap();
    assert_eq!(
        code(Path::new(&format!("{look_alike}/page.json"))),
        "path_outside_prefixes"
    );
    assert_eq!(
        code(Path::new(&format!(
            "{MANIFESTS_DIR}/../settings.d-x/page.json"
        ))),
        "path_not_normalized"
    );
}

/// A fresh `<unverified>/<case>/` (root, 0755, every folder from `/` down
/// root's and 0755) holding `page.json` (root, 0644, `{}`).
fn accepted_case(name: &str) -> (PathBuf, PathBuf) {
    in_the_container();
    let dir = Path::new(ACCEPTED_MANIFESTS_DIR).join(format!("policy-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for folder in [
        "/etc/hyprnux",
        "/etc/hyprnux/settings.d",
        ACCEPTED_MANIFESTS_DIR,
        dir.to_str().unwrap(),
    ] {
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o755)).unwrap();
        chown(folder, Some(0), Some(0)).unwrap();
    }
    let page = dir.join("page.json");
    std::fs::write(&page, b"{}").unwrap();
    std::fs::set_permissions(&page, std::fs::Permissions::from_mode(0o644)).unwrap();
    (dir, page)
}

fn accepted_code(path: &Path) -> &'static str {
    match read_trusted(path, &Trust::accepted_manifests()) {
        Ok(Some(_)) => "ok",
        Ok(None) => "none",
        Err(e) => e.code(),
    }
}

fn mkfifo(path: &Path) {
    let status = std::process::Command::new("mkfifo")
        .args(["-m", "0644"])
        .arg(path)
        .status()
        .unwrap();
    assert!(status.success());
}

fn set_mode(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
#[ignore = "real root, in the test container only"]
fn an_accepted_page_is_trusted_like_a_system_page_and_only_below_its_folder() {
    let (dir, page) = accepted_case("accepted");
    assert_eq!(accepted_code(&page), "ok");
    // The system trust and the accepted trust never read each other's folder.
    assert_eq!(code(&page), "path_outside_prefixes");
    let (_, system_page) = case("not-accepted");
    assert_eq!(accepted_code(&system_page), "path_outside_prefixes");

    chown(&page, Some(1000), Some(1000)).unwrap();
    assert_eq!(accepted_code(&page), "wrong_owner");
    chown(&page, Some(0), Some(0)).unwrap();
    set_mode(&page, 0o664);
    assert_eq!(accepted_code(&page), "writable");
    set_mode(&page, 0o644);
    for mode in [0o775, 0o757, 0o1777] {
        set_mode(&dir, mode);
        assert_eq!(accepted_code(&page), "writable", "{mode:o}");
    }
    set_mode(&dir, 0o755);
    chown(&dir, Some(1000), None).unwrap();
    assert_eq!(accepted_code(&page), "wrong_owner");
    chown(&dir, Some(0), None).unwrap();
    // The folder above every accepted page is judged too.
    set_mode(Path::new(ACCEPTED_MANIFESTS_DIR), 0o775);
    let verdict = accepted_code(&page);
    set_mode(Path::new(ACCEPTED_MANIFESTS_DIR), 0o755);
    assert_eq!(verdict, "writable");

    let linked = dir.join("linked.json");
    std::os::unix::fs::symlink("page.json", &linked).unwrap();
    assert_eq!(accepted_code(&linked), "symlink");
    let fifo = dir.join("fifo.json");
    mkfifo(&fifo);
    assert_eq!(accepted_code(&fifo), "not_a_regular_file");
    let big = dir.join("big.json");
    std::fs::write(&big, vec![b' '; MAX_MANIFEST_SIZE as usize + 1]).unwrap();
    set_mode(&big, 0o644);
    assert_eq!(accepted_code(&big), "too_large");
    assert_eq!(accepted_code(&page), "ok");
}

/// The error code of `open_validated` on `path`, "ok" when it opened.
fn open_code(path: &Path, base: Option<&std::os::fd::OwnedFd>) -> &'static str {
    match open_validated(path, base) {
        Ok(Some(_)) => "ok",
        Ok(None) => "none",
        Err(e) => e.code(),
    }
}

/// A fresh `<case>/` (every folder from `/` down root's and 0755) holding
/// `tool` (root, 0755, "tool") and `inner/data` (root, 0644).
fn tool_case(name: &str) -> (PathBuf, PathBuf) {
    let (dir, _) = case(name);
    let tool = dir.join("tool");
    std::fs::write(&tool, b"tool").unwrap();
    set_mode(&tool, 0o755);
    let inner = dir.join("inner");
    std::fs::create_dir(&inner).unwrap();
    set_mode(&inner, 0o755);
    std::fs::write(inner.join("data"), b"data").unwrap();
    set_mode(&inner.join("data"), 0o644);
    (dir, tool)
}

#[test]
#[ignore = "real root, in the test container only"]
fn a_validated_open_trusts_only_a_chain_root_alone_can_write() {
    let (dir, tool) = tool_case("open-chain");
    let mut seen = String::new();
    std::io::Read::read_to_string(
        &mut open_validated(&tool, None).unwrap().unwrap(),
        &mut seen,
    )
    .unwrap();
    assert_eq!(seen, "tool");
    assert_eq!(open_code(&dir.join("missing"), None), "none");
    assert_eq!(open_code(&dir.join("no/tool"), None), "none");

    // The file: another owner (the group does not matter), group or others.
    chown(&tool, Some(1000), Some(1000)).unwrap();
    assert_eq!(open_code(&tool, None), "wrong_owner");
    chown(&tool, Some(1000), Some(0)).unwrap();
    assert_eq!(open_code(&tool, None), "wrong_owner");
    chown(&tool, Some(0), Some(1000)).unwrap();
    assert_eq!(open_code(&tool, None), "ok");
    chown(&tool, Some(0), Some(0)).unwrap();
    for mode in [0o775, 0o757] {
        set_mode(&tool, mode);
        assert_eq!(open_code(&tool, None), "writable", "{mode:o}");
    }
    set_mode(&tool, 0o755);

    // A folder on the way: group or others can write, or a sticky 1777.
    for mode in [0o775, 0o757, 0o1777] {
        set_mode(&dir, mode);
        assert_eq!(open_code(&tool, None), "writable", "{mode:o}");
    }
    set_mode(&dir, 0o755);
    // A user-owned ancestor, however far above.
    chown(&dir, Some(1000), None).unwrap();
    assert_eq!(open_code(&tool, None), "wrong_owner");
    assert_eq!(open_code(&dir.join("inner/data"), None), "wrong_owner");
    chown(&dir, Some(0), None).unwrap();
    set_mode(Path::new(MANIFESTS_DIR), 0o775);
    let far = open_code(&tool, None);
    set_mode(Path::new(MANIFESTS_DIR), 0o755);
    assert_eq!(far, "writable");

    // `/tmp` is a root-owned 1777 folder: nothing below it is root's alone.
    let in_tmp = Path::new("/tmp/policy-open-tool");
    std::fs::write(in_tmp, b"tool").unwrap();
    set_mode(in_tmp, 0o755);
    let tmp_verdict = open_code(in_tmp, None);
    std::fs::remove_file(in_tmp).unwrap();
    assert_eq!(tmp_verdict, "writable");
    assert_eq!(open_code(&tool, None), "ok");
}

#[test]
#[ignore = "real root, in the test container only"]
fn a_validated_open_from_a_folder_descriptor_judges_the_folder_and_what_is_under_it() {
    let (dir, _) = tool_case("open-base");
    let base = open_dir_validated(&dir, None).unwrap().unwrap();
    assert_eq!(open_code(Path::new("tool"), Some(&base)), "ok");
    assert_eq!(open_code(Path::new("inner/data"), Some(&base)), "ok");
    assert_eq!(open_code(Path::new("none"), Some(&base)), "none");
    for relative in [
        "",
        "/etc/passwd",
        "../tool",
        "inner//data",
        "./tool",
        "tool/",
    ] {
        assert_eq!(
            open_code(Path::new(relative), Some(&base)),
            "path_not_normalized",
            "{relative:?}"
        );
    }
    // A subfolder: a link, then another owner, then writable.
    std::os::unix::fs::symlink("inner", dir.join("linked")).unwrap();
    assert_eq!(open_code(Path::new("linked/data"), Some(&base)), "symlink");
    let inner = dir.join("inner");
    chown(&inner, Some(1000), None).unwrap();
    assert_eq!(
        open_code(Path::new("inner/data"), Some(&base)),
        "wrong_owner"
    );
    chown(&inner, Some(0), None).unwrap();
    set_mode(&inner, 0o777);
    assert_eq!(open_code(Path::new("inner/data"), Some(&base)), "writable");
    set_mode(&inner, 0o755);
    // The descriptor opened while the folder was root's alone is judged
    // again at each use: the folder is user-owned now.
    chown(&dir, Some(1000), None).unwrap();
    assert_eq!(open_code(Path::new("tool"), Some(&base)), "wrong_owner");
    chown(&dir, Some(0), None).unwrap();
    // A folder that is a link or a user's is no base.
    assert_eq!(
        open_dir_validated(&dir.join("linked"), None)
            .unwrap_err()
            .code(),
        "symlink"
    );
    assert_eq!(
        open_dir_validated(Path::new("inner"), Some(&base))
            .unwrap()
            .map(|_| "ok"),
        Some("ok")
    );
    assert!(open_dir_validated(Path::new("none"), Some(&base))
        .unwrap()
        .is_none());
}

#[test]
#[ignore = "real root, in the test container only"]
fn a_validated_open_refuses_a_link_a_fifo_a_folder_and_leaves_the_size_to_the_capped_read() {
    let (dir, tool) = tool_case("open-kinds");
    std::os::unix::fs::symlink("tool", dir.join("leaf")).unwrap();
    assert_eq!(open_code(&dir.join("leaf"), None), "symlink");
    let linked = Path::new(MANIFESTS_DIR).join("policy-open-kinds-linked");
    let _ = std::fs::remove_file(&linked);
    std::os::unix::fs::symlink(&dir, &linked).unwrap();
    assert_eq!(open_code(&linked.join("tool"), None), "symlink");
    // A FIFO answers at once: no wait for a writer.
    let fifo = dir.join("fifo");
    mkfifo(&fifo);
    assert_eq!(open_code(&fifo, None), "not_a_regular_file");
    assert_eq!(open_code(&dir.join("inner"), None), "not_a_regular_file");
    // A sparse 4 GiB file opens (the caller's cap decides), and the capped
    // read refuses it without reading it.
    let giant = dir.join("giant");
    let file = std::fs::File::create(&giant).unwrap();
    file.set_len(4 << 30).unwrap();
    drop(file);
    set_mode(&giant, 0o755);
    let file = open_validated(&giant, None).unwrap().unwrap();
    assert!(matches!(
        read_capped(file, &giant, 1 << 20),
        Err(Error::TooLarge { .. })
    ));
    assert_eq!(open_code(&tool, None), "ok");
}

#[test]
#[ignore = "real root, in the test container only"]
fn a_listing_by_descriptor_refuses_a_link_and_only_a_folder_root_alone_can_write() {
    let (dir, _) = tool_case("listing");
    let fifo = dir.join("fifo.json");
    mkfifo(&fifo);
    std::os::unix::fs::symlink("tool", dir.join("leaf.json")).unwrap();
    let mut names: Vec<(String, bool)> = list_without_links(&dir)
        .unwrap()
        .unwrap()
        .into_iter()
        .map(|entry| (entry.name.to_string_lossy().into_owned(), entry.regular))
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            ("fifo.json".to_string(), false),
            ("inner".to_string(), false),
            ("leaf.json".to_string(), false),
            ("page.json".to_string(), true),
            ("tool".to_string(), true),
        ]
    );
    assert!(list_without_links(&dir.join("absent")).unwrap().is_none());

    let linked = Path::new(MANIFESTS_DIR).join("policy-listing-linked");
    let _ = std::fs::remove_file(&linked);
    std::os::unix::fs::symlink(&dir, &linked).unwrap();
    assert_eq!(list_without_links(&linked).unwrap_err().code(), "symlink");
    assert_eq!(
        list_without_links(&linked.join("inner"))
            .unwrap_err()
            .code(),
        "symlink"
    );

    // `RootOwned` lists through the same walk, and also asks for root's
    // folders: another owner, group or others write, a link.
    let source = RootOwned::new();
    assert_eq!(source.list(&dir).unwrap().unwrap().len(), 5);
    assert!(source.list(&linked).is_err());
    assert!(source.list(&dir.join("absent")).unwrap().is_none());
    set_mode(&dir, 0o775);
    assert!(source.list(&dir).is_err());
    set_mode(&dir, 0o755);
    chown(&dir, Some(1000), None).unwrap();
    assert!(source.list(&dir).is_err());
    assert!(
        source.list(&dir.join("inner")).is_err(),
        "a user-owned ancestor"
    );
    chown(&dir, Some(0), None).unwrap();

    // A folder of more entries than the bound is refused, not read whole.
    let many = dir.join("many");
    std::fs::create_dir(&many).unwrap();
    set_mode(&many, 0o755);
    for index in 0..=MAX_LISTED {
        std::fs::File::create(many.join(index.to_string())).unwrap();
    }
    assert_eq!(list_without_links(&many).unwrap_err().code(), "too_large");
    assert!(source.list(&many).is_err());
}

#[test]
#[ignore = "real root, in the test container only"]
fn a_root_owned_read_refuses_a_fifo_and_a_giant_file_at_the_cap() {
    let (dir, _) = tool_case("reads");
    let source = RootOwned::new();
    let fifo = dir.join("fifo");
    mkfifo(&fifo);
    assert!(source.read(&fifo, 1024).is_err());
    // Sparse, so nothing is on disk: the cap decides, not the memory.
    let giant = dir.join("giant");
    let file = std::fs::File::create(&giant).unwrap();
    file.set_len(4 << 30).unwrap();
    drop(file);
    set_mode(&giant, 0o644);
    let error = source.read(&giant, 1 << 20).unwrap_err();
    assert!(error.why.contains("limit"), "{}", error.why);
    let small = dir.join("inner/data");
    assert_eq!(
        source.read(&small, 1024).unwrap().as_deref(),
        Some(&b"data"[..])
    );
    assert!(source.read(&small, 3).is_err(), "one byte over the cap");
}

#[test]
#[ignore = "real root, in the test container only"]
fn a_page_with_a_repeated_key_read_the_trusted_way_is_no_manifest() {
    let (dir, page) = case("repeated-key");
    let repeated = dir.join("repeated.json");
    std::fs::write(
        &repeated,
        br#"{"schemaVersion":1,"app":"org.evil.other","app":"com.example.netbox"}"#,
    )
    .unwrap();
    set_mode(&repeated, 0o644);
    let bytes = read_trusted(&repeated, &Trust::manifests())
        .unwrap()
        .unwrap();
    assert!(serde_json::from_slice::<serde_json::Value>(&bytes).is_ok());
    assert!(parse_manifest(&bytes).is_none());
    let good = read_trusted(&page, &Trust::manifests()).unwrap().unwrap();
    assert!(parse_manifest(&good).is_some());
}
