//! The library's tests, run as an ordinary user: a fixture folder stands
//! in for `/` (under `$ROOTFS_FIXTURES`, default `tests/fixtures.tmp/`),
//! the test's own uid and gid stand in for root's, and another owner is
//! stood in through the test host's ownership map.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::CStr;
use std::fs;
use std::os::fd::BorrowedFd;
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use rustix::fs::{FileType, Mode, Stat};

use crate::{
    check_dir, copy_file, create_new, cstring, fill_new, list, open_dir_at, open_path,
    open_regular, open_root, random_hex, read_file, rename_noreplace, stat_at, unlink_file,
    write_new, write_own, Host, Meta, Opened, Rule,
};

/// Another account's uid.
const FOREIGN: u32 = 5555;

/// The test's own uid and gid as root's, a fixture folder as `/`, and an
/// ownership stand-in keyed by the real (dev, ino).
struct TestHost {
    root: PathBuf,
    uid: u32,
    gid: u32,
    owners: RefCell<HashMap<(u64, u64), u32>>,
    /// Called instead of `fchown` when set (a failure stand-in).
    chown_hook: RefCell<Option<ChownHook>>,
}

/// A test's stand-in for `fchown`.
type ChownHook = Box<dyn FnMut() -> rustix::io::Result<()>>;

impl Host for TestHost {
    fn root(&self) -> &Path {
        &self.root
    }

    fn root_uid(&self) -> u32 {
        self.uid
    }

    fn root_gid(&self) -> u32 {
        self.gid
    }

    fn meta(&self, st: &Stat) -> Meta {
        let mut meta = Meta::from_stat(st);
        if let Some(uid) = self.owners.borrow().get(&(meta.dev, meta.ino)) {
            meta.uid = *uid;
        }
        meta
    }

    fn fchown(
        &self,
        fd: BorrowedFd<'_>,
        uid: Option<u32>,
        gid: Option<u32>,
    ) -> rustix::io::Result<()> {
        match self.chown_hook.borrow_mut().as_mut() {
            Some(hook) => hook(),
            None => rustix::fs::fchown(
                fd,
                uid.map(rustix::fs::Uid::from_raw),
                gid.map(rustix::fs::Gid::from_raw),
            ),
        }
    }
}

/// The folder fixtures go in.
fn base() -> PathBuf {
    std::env::var_os("ROOTFS_FIXTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures.tmp"))
}

/// A fixture root (0755) and the host that walks it.
struct Fx {
    root: PathBuf,
    host: TestHost,
}

impl Drop for Fx {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl Fx {
    fn new(name: &str) -> Fx {
        fs::create_dir_all(base()).unwrap();
        let root = base()
            .canonicalize()
            .unwrap()
            .join(format!("{name}-{}", random_hex().unwrap()));
        fs::create_dir_all(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
        let host = TestHost {
            root: root.clone(),
            uid: rustix::process::getuid().as_raw(),
            gid: rustix::process::getgid().as_raw(),
            owners: RefCell::default(),
            chown_hook: RefCell::default(),
        };
        Fx { root, host }
    }

    fn p(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    fn dir(&self, rel: &str, mode: u32) {
        fs::create_dir_all(self.p(rel)).unwrap();
        fs::set_permissions(self.p(rel), fs::Permissions::from_mode(mode)).unwrap();
    }

    fn file(&self, rel: &str, bytes: &[u8], mode: u32) {
        fs::write(self.p(rel), bytes).unwrap();
        fs::set_permissions(self.p(rel), fs::Permissions::from_mode(mode)).unwrap();
    }

    fn read(&self, rel: &str) -> Option<String> {
        fs::read_to_string(self.p(rel)).ok()
    }

    /// Registers `rel` (never followed) as owned by `uid`.
    fn own(&self, rel: &str, uid: u32) {
        let meta = fs::symlink_metadata(self.p(rel)).unwrap();
        self.host
            .owners
            .borrow_mut()
            .insert((meta.dev(), meta.ino()), uid);
    }

    /// The fixture folder `rel` (one component), opened as trusted.
    fn open(&self, rel: &str) -> Opened {
        open_path(&self.host, &[&cstring(rel)], Rule::Trusted, Rule::Trusted)
            .unwrap()
            .unwrap()
    }
}

/// A directory's `Meta` with `uid`, `gid` and permission bits `perm`.
fn dir_meta(uid: u32, gid: u32, perm: u32) -> Meta {
    Meta {
        dev: 1,
        ino: 2,
        uid,
        gid,
        mode: FileType::Directory.as_raw_mode() | perm,
        blocks: 0,
    }
}

#[test]
fn the_trust_rules_judge_owner_and_write_bits() {
    let fx = Fx::new("rules");
    let (root, group) = (fx.host.uid, fx.host.gid);
    let other_group = group.wrapping_add(1);
    #[rustfmt::skip]
    let cases: &[(Rule, u32, u32, u32, bool)] = &[
        (Rule::Trusted, root, group, 0o755, true),
        (Rule::Trusted, root, group, 0o700, true),
        (Rule::Trusted, root, group, 0o1755, true),
        (Rule::Trusted, root, group, 0o775, false),
        (Rule::Trusted, root, group, 0o757, false),
        (Rule::Trusted, root, group, 0o1777, false),
        (Rule::Trusted, FOREIGN, group, 0o755, false),
        (Rule::RootDir, root, group, 0o755, true),
        (Rule::RootDir, root, group, 0o775, true),
        (Rule::RootDir, root, other_group, 0o775, false),
        (Rule::RootDir, root, group, 0o757, false),
        (Rule::RootDir, FOREIGN, group, 0o755, false),
        (Rule::Sticky, root, group, 0o1777, true),
        (Rule::Sticky, root, other_group, 0o1770, true),
        (Rule::Sticky, root, group, 0o755, true),
        (Rule::Sticky, root, group, 0o777, false),
        (Rule::Sticky, root, other_group, 0o770, false),
        (Rule::Sticky, FOREIGN, group, 0o1777, false),
        (Rule::Container, root, group, 0o700, true),
        (Rule::Container, root, group, 0o750, false),
        (Rule::Container, root, group, 0o755, false),
        (Rule::Container, root, group, 0o770, false),
        (Rule::Container, root, group, 0o1700, false),
        (Rule::Container, FOREIGN, group, 0o700, false),
    ];
    for &(rule, uid, gid, perm, ok) in cases {
        let got = check_dir(&fx.host, &dir_meta(uid, gid, perm), rule);
        assert_eq!(got.is_ok(), ok, "{rule:?} {uid} {gid} {perm:o}: {got:?}");
    }
    let file = Meta {
        mode: FileType::RegularFile.as_raw_mode() | 0o700,
        ..dir_meta(root, group, 0)
    };
    for rule in [Rule::Trusted, Rule::RootDir, Rule::Sticky, Rule::Container] {
        assert_eq!(
            check_dir(&fx.host, &file, rule),
            Err("not a directory".into())
        );
    }
}

#[test]
fn the_walk_checks_every_folder_and_never_follows_a_link() {
    let fx = Fx::new("walk");
    fx.dir("a", 0o755);
    fx.dir("a/b", 0o700);
    fx.dir("open", 0o775);
    fx.dir("open/b", 0o700);
    fx.dir("theirs", 0o755);
    fx.own("theirs", FOREIGN);
    symlink(fx.p("a"), fx.p("link")).unwrap();
    let walk = |path: &[&CStr], last| open_path(&fx.host, path, Rule::Trusted, last);
    let b = walk(&[c"a", c"b"], Rule::Container).unwrap().unwrap();
    assert_eq!(b.meta.ino, fs::metadata(fx.p("a/b")).unwrap().ino());
    assert!(walk(&[c"a", c"b"], Rule::Trusted).is_ok());
    assert!(walk(&[c"a"], Rule::Container).is_err(), "0755 isn't 0700");
    assert!(walk(&[c"open", c"b"], Rule::Container).is_err(), "group");
    assert!(walk(&[c"theirs"], Rule::Trusted).is_err(), "another owner");
    assert!(walk(&[c"link"], Rule::Trusted).is_err(), "a link, last");
    assert!(
        walk(&[c"link", c"b"], Rule::Container).is_err(),
        "a link, mid"
    );
    assert!(walk(&[c"a", c"none"], Rule::Trusted).unwrap().is_none());
    assert!(walk(&[c"none", c"b"], Rule::Trusted).unwrap().is_none());
    fx.file("a/f", b"x", 0o644);
    assert!(walk(&[c"a", c"f"], Rule::Trusted).is_err(), "a file");
    let a = fx.open("a");
    assert!(open_dir_at(&fx.host, a.fd(), c"b", Rule::Container)
        .unwrap()
        .is_some());
}

#[test]
fn the_walk_starts_only_from_a_trusted_root_that_isnt_a_link() {
    let fx = Fx::new("walk-root");
    assert!(open_root(&fx.host).is_ok());
    fs::set_permissions(&fx.root, fs::Permissions::from_mode(0o775)).unwrap();
    assert!(open_root(&fx.host).is_err(), "group-writable /");
    fs::set_permissions(&fx.root, fs::Permissions::from_mode(0o755)).unwrap();
    fx.dir("real", 0o755);
    symlink(fx.p("real"), fx.p("as-root")).unwrap();
    let linked = TestHost {
        root: fx.p("as-root"),
        uid: fx.host.uid,
        gid: fx.host.gid,
        owners: RefCell::default(),
        chown_hook: RefCell::default(),
    };
    assert!(open_root(&linked).is_err(), "/ through a link");
}

#[test]
fn new_files_are_o_excl_and_never_through_a_link() {
    let fx = Fx::new("write-new");
    fx.dir("d", 0o700);
    fx.file("victim", b"untouched", 0o644);
    fx.file("d/taken", b"old", 0o600);
    symlink(fx.p("victim"), fx.p("d/link")).unwrap();
    symlink(fx.p("nowhere"), fx.p("d/dangling")).unwrap();
    let dir = fx.open("d");
    assert!(write_new(dir.fd(), c"taken", 0o600, None, b"new").is_err());
    assert!(write_new(dir.fd(), c"link", 0o600, None, b"new").is_err());
    assert!(write_new(dir.fd(), c"dangling", 0o600, None, b"new").is_err());
    assert!(create_new(dir.fd(), c"taken").is_err());
    assert!(create_new(dir.fd(), c"link").is_err());
    assert_eq!(fx.read("d/taken").unwrap(), "old");
    assert_eq!(fx.read("victim").unwrap(), "untouched");
    assert!(!fx.p("nowhere").exists(), "never created through a link");
    write_new(dir.fd(), c"fresh", 0o600, None, b"new").unwrap();
    assert_eq!(fx.read("d/fresh").unwrap(), "new");
    assert_eq!(
        fs::metadata(fx.p("d/fresh")).unwrap().mode() & 0o7777,
        0o600
    );
    write_new(dir.fd(), c"shared", 0o644, None, b"x").unwrap();
    assert_eq!(
        fs::metadata(fx.p("d/shared")).unwrap().mode() & 0o7777,
        0o644,
        "exactly perm, whatever the umask"
    );
}

/// Which step failed decides the unlink, never an error's text: a file
/// this call created and then failed to fill (here, a group it may not
/// give) is removed; a taken name (the create step) is left as it is.
#[test]
fn only_a_file_this_call_created_is_removed_on_failure() {
    assert_ne!(rustix::process::getuid().as_raw(), 0, "never as root");
    assert_ne!(rustix::process::getgid().as_raw(), 0, "not in root's group");
    let fx = Fx::new("write-own");
    fx.dir("etc", 0o755);
    let etc = fx.open("etc");
    let name = cstring(".pacman.conf.hyprnux-own");
    let fail = write_own(etc.fd(), &name, 0o644, Some(0), b"x\n").unwrap_err();
    assert!(fail.msg.starts_with("chown"), "{}", fail.msg);
    assert!(
        fx.read("etc/.pacman.conf.hyprnux-own").is_none(),
        "created here, removed"
    );
    fx.file("etc/.pacman.conf.hyprnux-own", b"theirs\n", 0o644);
    assert!(write_own(etc.fd(), &name, 0o644, None, b"x\n").is_err());
    assert_eq!(
        fx.read("etc/.pacman.conf.hyprnux-own").unwrap(),
        "theirs\n",
        "a taken name stays"
    );
}

/// `write_new` itself never removes anything: a fill that fails leaves the
/// new file for its caller (accounts-files writes into containers it then
/// removes whole).
#[test]
fn write_new_leaves_what_it_created_when_filling_fails() {
    assert_ne!(rustix::process::getgid().as_raw(), 0, "not in root's group");
    let fx = Fx::new("write-new-fail");
    fx.dir("d", 0o700);
    let d = fx.open("d");
    let fail = write_new(d.fd(), c"f", 0o644, Some(0), b"x").unwrap_err();
    assert!(fail.msg.starts_with("chown"), "{}", fail.msg);
    assert!(fx.p("d/f").exists());
    let fd = create_new(d.fd(), c"g").unwrap();
    fill_new(fd, c"g", 0o640, None, b"filled").unwrap();
    assert_eq!(fx.read("d/g").unwrap(), "filled");
    assert_eq!(fs::metadata(fx.p("d/g")).unwrap().mode() & 0o7777, 0o640);
}

#[test]
fn reads_are_root_files_never_through_a_link_and_bounded() {
    let fx = Fx::new("read");
    fx.dir("d", 0o755);
    fx.file("d/ok", b"text", 0o644);
    fx.file("d/exact", b"text", 0o600);
    fx.file("d/group", b"text", 0o664);
    fx.file("d/theirs", b"text", 0o644);
    fx.own("d/theirs", FOREIGN);
    fx.dir("d/sub", 0o755);
    symlink(fx.p("d/ok"), fx.p("d/link")).unwrap();
    rustix::fs::mkfifoat(rustix::fs::CWD, fx.p("d/fifo"), Mode::from_raw_mode(0o644)).unwrap();
    let d = fx.open("d");
    let read = |name: &CStr, perm| read_file(&fx.host, d.fd(), name, perm, 4);
    assert_eq!(read(c"ok", None).unwrap().unwrap(), b"text");
    assert_eq!(read(c"exact", Some(0o600)).unwrap().unwrap(), b"text");
    assert!(read(c"none", None).unwrap().is_none());
    assert!(read(c"ok", Some(0o600)).is_err(), "another mode");
    assert!(read(c"group", None).is_err(), "group-writable");
    assert!(read(c"theirs", None).is_err(), "another owner");
    assert!(read(c"theirs", Some(0o644)).is_err(), "another owner");
    assert!(read(c"link", None).is_err(), "a link");
    assert!(read(c"fifo", None).is_err(), "a FIFO, never waited on");
    assert!(read(c"sub", None).is_err(), "a folder");
    assert!(read_file(&fx.host, d.fd(), c"ok", None, 3).is_err(), "over");
}

#[test]
fn a_regular_file_is_opened_for_a_copy_never_through_a_link() {
    let fx = Fx::new("regular");
    fx.dir("d", 0o755);
    fx.file("d/f", b"data", 0o640);
    fx.dir("d/sub", 0o755);
    symlink(fx.p("d/f"), fx.p("d/link")).unwrap();
    let d = fx.open("d");
    let (_, meta) = open_regular(&fx.host, d.fd(), c"f").unwrap();
    assert_eq!(meta.ino, fs::metadata(fx.p("d/f")).unwrap().ino());
    assert_eq!(meta.perm(), 0o640);
    assert!(meta.is_file());
    assert!(open_regular(&fx.host, d.fd(), c"link").is_err());
    assert!(open_regular(&fx.host, d.fd(), c"sub").is_err());
    assert!(open_regular(&fx.host, d.fd(), c"none").is_err());
}

#[test]
fn a_copy_is_new_with_the_owner_and_mode_asked_and_removed_only_if_still_its_own() {
    let fx = Fx::new("copy");
    fx.dir("a", 0o700);
    fx.dir("b", 0o700);
    fx.file("a/f", b"data", 0o640);
    let (a, b) = (fx.open("a"), fx.open("b"));
    let mode = |rel: &str| fs::symlink_metadata(fx.p(rel)).unwrap().mode() & 0o7777;
    // No owner, no mode: 0600, both identities back.
    let (source, copy) = copy_file(&fx.host, a.fd(), c"f", b.fd(), c"f", None, None).unwrap();
    assert_eq!(source.ino, fs::metadata(fx.p("a/f")).unwrap().ino());
    assert_eq!(copy.ino, fs::metadata(fx.p("b/f")).unwrap().ino());
    assert_eq!(fx.read("b/f").as_deref(), Some("data"));
    assert_eq!(mode("b/f"), 0o600);
    assert_eq!(mode("a/f"), 0o640, "the source is left as it is");
    // An owner (the test's own ids: allowed) and a mode.
    let own = (fx.host.uid, fx.host.gid);
    copy_file(&fx.host, a.fd(), c"f", b.fd(), c"g", Some(own), Some(0o751)).unwrap();
    assert_eq!(mode("b/g"), 0o751);
    // Never over anything, never from a link.
    fx.file("b/taken", b"someone's", 0o644);
    assert!(copy_file(&fx.host, a.fd(), c"f", b.fd(), c"taken", None, None).is_err());
    assert_eq!(fx.read("b/taken").as_deref(), Some("someone's"));
    symlink(fx.p("a/f"), fx.p("a/link")).unwrap();
    assert!(copy_file(&fx.host, a.fd(), c"link", b.fd(), c"h", None, None).is_err());
    assert!(fs::symlink_metadata(fx.p("b/h")).is_err());
    // A failure after the copy was made removes it...
    *fx.host.chown_hook.borrow_mut() = Some(Box::new(|| Err(rustix::io::Errno::PERM)));
    assert!(copy_file(&fx.host, a.fd(), c"f", b.fd(), c"i", Some(own), None).is_err());
    assert!(
        fs::symlink_metadata(fx.p("b/i")).is_err(),
        "its own copy removed"
    );
    // ...but only while the name is still that very file.
    let (name, aside) = (fx.p("b/j"), fx.p("b/j.mine"));
    *fx.host.chown_hook.borrow_mut() = Some(Box::new(move || {
        fs::rename(&name, &aside).unwrap();
        fs::write(&name, b"planted meanwhile").unwrap();
        Err(rustix::io::Errno::PERM)
    }));
    assert!(copy_file(&fx.host, a.fd(), c"f", b.fd(), c"j", Some(own), None).is_err());
    assert_eq!(fx.read("b/j").as_deref(), Some("planted meanwhile"));
    assert_eq!(fx.read("b/j.mine").as_deref(), Some("data"));
}

#[test]
fn stat_rename_unlink_and_list_by_descriptor() {
    let fx = Fx::new("ops");
    fx.dir("d", 0o755);
    fx.file("d/a", b"a", 0o644);
    fx.file("d/b", b"b", 0o644);
    symlink(fx.p("d/a"), fx.p("d/link")).unwrap();
    let d = fx.open("d");
    let link = stat_at(&fx.host, d.fd(), c"link").unwrap().unwrap();
    assert_eq!(link.file_type(), FileType::Symlink, "never followed");
    assert!(stat_at(&fx.host, d.fd(), c"none").unwrap().is_none());
    let a = stat_at(&fx.host, d.fd(), c"a").unwrap().unwrap();
    assert!(a.same(&a) && !a.same(&link));
    assert!(rename_noreplace(d.fd(), c"a", d.fd(), c"b").is_err());
    assert_eq!(fx.read("d/b").unwrap(), "b", "never over anything");
    rename_noreplace(d.fd(), c"a", d.fd(), c"c").unwrap();
    let mut names = list(d.fd(), 3).unwrap();
    names.sort();
    assert_eq!(names, [c"b", c"c", c"link"]);
    assert!(list(d.fd(), 2).is_err(), "over the bound");
    unlink_file(d.fd(), c"c").unwrap();
    unlink_file(d.fd(), c"c").unwrap();
    assert!(!fx.p("d/c").exists());
}

#[test]
fn random_names_are_32_lowercase_hex() {
    let (a, b) = (random_hex().unwrap(), random_hex().unwrap());
    assert_eq!(a.len(), 32);
    assert!(a.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')));
    assert_ne!(a, b);
}

/// Every source file of the library.
fn sources() -> Vec<PathBuf> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out: Vec<PathBuf> = fs::read_dir(&src)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "rs"))
        .collect();
    out.sort();
    assert!(out.len() >= 4, "{out:?}");
    out
}

#[test]
fn no_process_is_ever_started_and_no_environment_read() {
    let forbidden = [
        "Command",
        "std::process",
        "process::Child",
        ".spawn(",
        "fork",
        "execv",
        "posix_spawn",
        "libc",
        "nix::",
        "env::var",
    ];
    for path in sources() {
        if path.ends_with("tests.rs") {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap();
        for (n, line) in text.lines().enumerate() {
            for word in forbidden {
                assert!(
                    !line.contains(word),
                    "{}:{}: {word:?} in {line:?}",
                    path.display(),
                    n + 1
                );
            }
        }
    }
}

#[test]
fn the_dependencies_are_rustix_and_hyprnux_policy_with_no_seam() {
    let manifest =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    let deps: Vec<&str> = manifest
        .split("[dependencies]")
        .nth(1)
        .unwrap()
        .split("\n[")
        .next()
        .unwrap()
        .lines()
        .filter(|l| !l.trim_start().starts_with('#') && l.contains('='))
        .map(|l| l.split('=').next().unwrap().trim())
        .collect();
    assert_eq!(deps, ["rustix", "hyprnux-policy"]);
    let policy = manifest
        .lines()
        .find(|l| l.starts_with("hyprnux-policy"))
        .unwrap();
    assert!(
        !policy.contains("features"),
        "never hyprnux-policy's test trust: {policy}"
    );
    assert!(!manifest.contains("[dev-dependencies]"));
    assert!(
        !manifest.contains("[features]"),
        "no feature can turn a seam on"
    );
}
