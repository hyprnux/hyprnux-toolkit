//! Who a locks file must belong to, where it may live, and the race-free
//! open that checks it.

use std::ffi::OsStr;
use std::fmt;
use std::fs::File;
use std::io::Read;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use rustix::fs::{AtFlags, FileType, Mode, OFlags, Stat};
use rustix::io::Errno;

use crate::{Error, MAX_FILE_SIZE, MAX_MANIFEST_SIZE};

/// Where packages install their Settings pages: the one prefix of
/// [`Trust::manifests`].
pub const MANIFESTS_DIR: &str = "/usr/share/hyprnux/settings.d";

/// Where an administrator accepts a Settings page for this computer: the
/// one prefix of [`Trust::accepted_manifests`].
#[cfg(feature = "attestation")]
pub const ACCEPTED_MANIFESTS_DIR: &str = "/etc/hyprnux/settings.d/unverified";

/// The most entries [`list_without_links`] and the verifier's folder
/// listings read from one folder: a bound, so a folder holding millions of
/// names cannot exhaust memory (a catalog folder holds a few dozen files).
#[cfg(feature = "attestation")]
pub const MAX_LISTED: usize = 4096;

/// The `st_mode` bit that lets the group write.
pub const GROUP_WRITE: u32 = 0o020;
/// The `st_mode` bit that lets others write.
pub const OTHER_WRITE: u32 = 0o002;
/// The bits that let the group or others write: the bits
/// [`owned_and_not_writable`] refuses. Callers whose rule differs on
/// purpose build it from [`GROUP_WRITE`] and [`OTHER_WRITE`].
pub const GROUP_OTHER_WRITE: u32 = GROUP_WRITE | OTHER_WRITE;
/// Others may search a directory.
const OTHER_SEARCH: u32 = 0o001;
/// Others may read a file.
const OTHER_READ: u32 = 0o004;

/// In every binary that builds [`Trust::for_tests`] (see the README).
#[cfg(any(test, feature = "test-trust"))]
const TEST_TRUST_WITNESS: &str = "Trust::for_tests: test-only trust compiled in";

/// Whom a trusted file must belong to, where it may live and how large it
/// may be.
///
/// [`Trust::system`] (locks files) and [`Trust::manifests`] (Settings
/// pages) are the only constructors in a normal build: owner root (uid 0),
/// every directory checked from `/` down. There is no switch at run time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trust {
    owner: u32,
    /// The directory the walk starts from: `/`, or a stand-in in tests.
    root: PathBuf,
    /// The directories a trusted file must be below, each under `root`.
    prefixes: Vec<PathBuf>,
    /// The largest file accepted, in bytes.
    max_size: u64,
}

impl Trust {
    /// Root-owned locks files below `/etc/` or `/usr/lib/`, at most
    /// [`MAX_FILE_SIZE`].
    pub fn system() -> Self {
        Trust {
            owner: 0,
            root: PathBuf::from("/"),
            prefixes: vec![PathBuf::from("/etc"), PathBuf::from("/usr/lib")],
            max_size: MAX_FILE_SIZE,
        }
    }

    /// Root-owned Settings pages below `/usr/share/hyprnux/settings.d/`, at
    /// most [`MAX_MANIFEST_SIZE`]: the per-file trust of a system manifest,
    /// read with [`read_trusted`].
    pub fn manifests() -> Self {
        Trust {
            owner: 0,
            root: PathBuf::from("/"),
            prefixes: vec![PathBuf::from(MANIFESTS_DIR)],
            max_size: MAX_MANIFEST_SIZE,
        }
    }

    /// Root-owned Settings pages below `/etc/hyprnux/settings.d/unverified/`
    /// (the pages an administrator accepted for this computer), at
    /// most [`MAX_MANIFEST_SIZE`]: the same per-file trust as
    /// [`Trust::manifests`] for another folder, read with [`read_trusted`].
    #[cfg(feature = "attestation")]
    pub fn accepted_manifests() -> Self {
        Trust {
            owner: 0,
            root: PathBuf::from("/"),
            prefixes: vec![PathBuf::from(ACCEPTED_MANIFESTS_DIR)],
            max_size: MAX_MANIFEST_SIZE,
        }
    }

    /// TEST ONLY (`test-trust` feature or the crate's own tests):
    /// [`Trust::accepted_manifests`], trusting `owner_uid` instead of root,
    /// with `accepted_dir` standing in for
    /// `/etc/hyprnux/settings.d/unverified` (the walk checks `accepted_dir`
    /// and every directory below it, not the directories above it).
    ///
    /// # Panics
    ///
    /// When `accepted_dir` is not an absolute, normalized path.
    #[cfg(all(feature = "attestation", any(test, feature = "test-trust")))]
    pub fn accepted_manifests_for_tests(owner_uid: u32, accepted_dir: impl Into<PathBuf>) -> Self {
        Self::manifests_for_tests(owner_uid, accepted_dir)
    }

    /// TEST ONLY (`test-trust` feature or the crate's own tests):
    /// [`Trust::manifests`], trusting `owner_uid` instead of root, with
    /// `settings_d` standing in for `/usr/share/hyprnux/settings.d`: files
    /// must be below it, and the walk checks `settings_d` and every
    /// directory below it (not the directories above it).
    ///
    /// # Panics
    ///
    /// When `settings_d` is not an absolute, normalized path.
    #[cfg(any(test, feature = "test-trust"))]
    pub fn manifests_for_tests(owner_uid: u32, settings_d: impl Into<PathBuf>) -> Self {
        std::hint::black_box(TEST_TRUST_WITNESS);
        let settings_d = settings_d.into();
        assert!(
            segments(&settings_d).is_ok(),
            "Trust::for_tests: {} is not an absolute, normalized path",
            settings_d.display()
        );
        Trust {
            owner: owner_uid,
            prefixes: vec![settings_d.clone()],
            root: settings_d,
            max_size: MAX_MANIFEST_SIZE,
        }
    }

    /// TEST ONLY (`test-trust` feature or the crate's own tests): trusts
    /// `owner_uid` instead of root, and `root` stands in for `/`: files must
    /// be below `<root>/etc/` or `<root>/usr/lib/`, and the walk checks
    /// `root` and every directory below it (not the directories above it).
    ///
    /// # Panics
    ///
    /// When `root` is not an absolute, normalized path.
    #[cfg(any(test, feature = "test-trust"))]
    pub fn for_tests(owner_uid: u32, root: impl Into<PathBuf>) -> Self {
        // Kept in the binary whatever the optimizer proves about `root`, so
        // a release check can grep a binary for `Trust::for_tests:`.
        std::hint::black_box(TEST_TRUST_WITNESS);
        let root = root.into();
        assert!(
            segments(&root).is_ok(),
            "Trust::for_tests: {} is not an absolute, normalized path",
            root.display()
        );
        Trust {
            owner: owner_uid,
            prefixes: vec![root.join("etc"), root.join("usr/lib")],
            root,
            max_size: MAX_FILE_SIZE,
        }
    }

    /// Root-owned files anywhere below `/`: the trust of the attestation
    /// verifier's reads that must be root-owned
    /// (`crate::attestation::RootOwned`, which sets each read's cap with
    /// [`Trust::with_max_size`]) and of the walks of [`open_validated`] and
    /// [`open_dir_validated`], which read nothing. Its size cap is 0: a
    /// read that forgets to set one accepts no byte.
    #[cfg(feature = "attestation")]
    pub(crate) fn root_owned() -> Self {
        Trust {
            owner: 0,
            root: PathBuf::from("/"),
            prefixes: vec![PathBuf::from("/")],
            max_size: 0,
        }
    }

    /// TEST ONLY (`test-trust` feature or the crate's own tests):
    /// [`Trust::root_owned`], trusting `owner_uid` instead of root, every
    /// file below `root`, which stands in for `/` (the walk checks `root`
    /// and every directory below it).
    ///
    /// # Panics
    ///
    /// When `root` is not an absolute, normalized path.
    #[cfg(all(feature = "attestation", any(test, feature = "test-trust")))]
    pub(crate) fn owned_for_tests(owner_uid: u32, root: impl Into<PathBuf>, max_size: u64) -> Self {
        std::hint::black_box(TEST_TRUST_WITNESS);
        let root = root.into();
        assert!(
            segments(&root).is_ok(),
            "Trust::for_tests: {} is not an absolute, normalized path",
            root.display()
        );
        Trust {
            owner: owner_uid,
            prefixes: vec![root.clone()],
            root,
            max_size,
        }
    }

    /// The same trust with another size cap.
    #[cfg(feature = "attestation")]
    pub(crate) fn with_max_size(&self, max_size: u64) -> Self {
        Trust {
            max_size,
            ..self.clone()
        }
    }

    /// The owner every component must have.
    pub fn owner(&self) -> u32 {
        self.owner
    }

    /// The largest file accepted, in bytes.
    pub fn max_size(&self) -> u64 {
        self.max_size
    }
}

/// Which part of the owner and write-bit rule a file or directory failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Untrusted {
    /// Not owned by the expected user.
    Owner,
    /// Writable by its group or by others.
    Writable,
}

impl fmt::Display for Untrusted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Untrusted::Owner => "not owned by the expected user",
            Untrusted::Writable => "writable by its group or by others",
        })
    }
}

/// The owner and the raw `st_mode` of a file or directory: what
/// [`owned_and_not_writable`] judges.
///
/// Read them from the open descriptor (`fstat`) or from metadata that
/// never follows a symbolic link (`symlink_metadata`), never from a path
/// that is followed. Built from a rustix [`Stat`], from a std
/// [`Metadata`](std::fs::Metadata), or spelled out: the named fields keep
/// the file's uid apart from the expected owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ownership {
    /// The uid that owns the file or directory.
    pub uid: u32,
    /// Its raw `st_mode` (file type and permission bits).
    pub mode: u32,
}

impl From<&Stat> for Ownership {
    fn from(stat: &Stat) -> Self {
        Ownership {
            uid: stat.st_uid,
            mode: stat.st_mode,
        }
    }
}

impl From<&std::fs::Metadata> for Ownership {
    fn from(meta: &std::fs::Metadata) -> Self {
        use std::os::unix::fs::MetadataExt;
        Ownership {
            uid: meta.uid(),
            mode: meta.mode(),
        }
    }
}

/// The bare trust rule: `node` is owned by `owner` and has no group or
/// other write bit ([`GROUP_OTHER_WRITE`]). The owner is checked first: a
/// file of another user is refused for that, whatever its mode.
///
/// This is only the rule. The caller opens the file or directory without a
/// race (`node` should come from an `fstat` on the open descriptor, or from
/// metadata that never follows a link, not from a followed path) and does
/// its own type checks (regular file, directory, symbolic link).
pub fn owned_and_not_writable(node: impl Into<Ownership>, owner: u32) -> Result<(), Untrusted> {
    let node = node.into();
    if node.uid != owner {
        return Err(Untrusted::Owner);
    }
    if node.mode & GROUP_OTHER_WRITE != 0 {
        return Err(Untrusted::Writable);
    }
    Ok(())
}

/// The effective uid of this process: the owner a caller of
/// [`owned_checkout`] usually trusts.
pub fn effective_uid() -> u32 {
    rustix::process::geteuid().as_raw()
}

/// A folder of a source checkout `<root>/packages/<crate>` that
/// [`owned_checkout`] checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckoutLevel {
    /// The crate folder itself.
    Crate,
    /// The `packages/` folder holding it.
    Packages,
    /// The checkout root holding `packages/`.
    Root,
}

impl fmt::Display for CheckoutLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            CheckoutLevel::Crate => "the crate folder",
            CheckoutLevel::Packages => "the packages folder",
            CheckoutLevel::Root => "the checkout root",
        })
    }
}

/// Why [`owned_checkout`] refused a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckoutReason {
    /// The crate path is not absolute and normalized (no empty, `.` or
    /// `..` part, no trailing slash).
    NotNormalized,
    /// The path has no folder at this level (it is too short).
    Missing,
    /// Its metadata could not be read (the OS error number, 0 if none).
    Unreadable(i32),
    /// It is a symbolic link.
    Symlink,
    /// It is not a folder.
    NotAFolder,
    /// It fails [`owned_and_not_writable`].
    Untrusted(Untrusted),
}

/// Which folder of a source checkout [`owned_checkout`] refused, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckoutUntrusted {
    /// The level that failed.
    pub level: CheckoutLevel,
    /// That folder's path (the crate path when the level is missing).
    pub path: PathBuf,
    /// Why.
    pub reason: CheckoutReason,
}

impl fmt::Display for CheckoutUntrusted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({}) ", self.path.display(), self.level)?;
        match self.reason {
            CheckoutReason::NotNormalized => f.write_str("is not an absolute, normalized path"),
            CheckoutReason::Missing => f.write_str("has no folder at this level"),
            CheckoutReason::Unreadable(errno) => write!(
                f,
                "cannot be read: {}",
                std::io::Error::from_raw_os_error(errno)
            ),
            CheckoutReason::Symlink => f.write_str("is a symbolic link"),
            CheckoutReason::NotAFolder => f.write_str("is not a folder"),
            CheckoutReason::Untrusted(why) => write!(f, "is {why}"),
        }
    }
}

impl std::error::Error for CheckoutUntrusted {}

/// The trust anchor of a dev tier read from a source checkout
/// `<root>/packages/<crate>`: `crate_dir`, its `packages/` folder and the
/// checkout root are each a real folder (read with `symlink_metadata`,
/// never followed) that passes [`owned_and_not_writable`] for `uid`.
/// `crate_dir` must be absolute and normalized. Folders above the root are
/// not checked.
///
/// This reads paths, not open descriptors: it holds because a folder that
/// passes can only be changed by `uid` (or root) afterwards.
pub fn owned_checkout(crate_dir: &Path, uid: u32) -> Result<(), CheckoutUntrusted> {
    let refused = |level, path: &Path, reason| CheckoutUntrusted {
        level,
        path: path.to_owned(),
        reason,
    };
    if segments(crate_dir).is_err() {
        return Err(refused(
            CheckoutLevel::Crate,
            crate_dir,
            CheckoutReason::NotNormalized,
        ));
    }
    let mut folder = Some(crate_dir);
    for level in [
        CheckoutLevel::Crate,
        CheckoutLevel::Packages,
        CheckoutLevel::Root,
    ] {
        let Some(here) = folder else {
            return Err(refused(level, crate_dir, CheckoutReason::Missing));
        };
        let meta = std::fs::symlink_metadata(here).map_err(|err| {
            refused(
                level,
                here,
                CheckoutReason::Unreadable(err.raw_os_error().unwrap_or(0)),
            )
        })?;
        let kind = meta.file_type();
        if kind.is_symlink() {
            return Err(refused(level, here, CheckoutReason::Symlink));
        }
        if !kind.is_dir() {
            return Err(refused(level, here, CheckoutReason::NotAFolder));
        }
        owned_and_not_writable(&meta, uid)
            .map_err(|why| refused(level, here, CheckoutReason::Untrusted(why)))?;
        folder = here.parent();
    }
    Ok(())
}

/// A path part a normalized path never holds: empty (a doubled or
/// trailing slash), `.`, `..`, or one with a NUL.
fn is_bad_part(part: &[u8]) -> bool {
    part.is_empty() || part == b"." || part == b".." || part.contains(&0)
}

/// The parts of an absolute, normalized path, with the byte offset where
/// each one ends (to rebuild the component paths for errors).
fn segments(path: &Path) -> Result<Vec<(&[u8], usize)>, Error> {
    let bytes = path.as_os_str().as_bytes();
    if bytes.first() != Some(&b'/') {
        return Err(Error::PathNotAbsolute {
            path: path.to_owned(),
        });
    }
    if bytes == b"/" {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    let mut end = 0;
    for part in bytes[1..].split(|b| *b == b'/') {
        end += 1 + part.len();
        if is_bad_part(part) {
            return Err(Error::PathNotNormalized {
                path: path.to_owned(),
            });
        }
        out.push((part, end));
    }
    Ok(out)
}

/// Checks that `path` is a place a trusted file may live under `trust`:
/// absolute, normalized (no empty, `.` or `..` part, no trailing slash, no
/// NUL) and a file strictly below one of the trusted prefixes (`/etc/` and
/// `/usr/lib/` for [`Trust::system`], `/usr/share/hyprnux/settings.d/` for
/// [`Trust::manifests`]). Touches no file.
pub fn validate_path(path: &Path, trust: &Trust) -> Result<(), Error> {
    let parts = segments(path)?;
    if parts.is_empty() {
        return Err(Error::PathNotNormalized {
            path: path.to_owned(),
        });
    }
    let below = trust.prefixes.iter().any(|prefix| {
        // Prefixes are built normalized, so this cannot fail.
        let pre = segments(prefix).unwrap_or_default();
        parts.len() > pre.len() && parts.iter().zip(&pre).all(|(a, b)| a.0 == b.0)
    });
    if below {
        Ok(())
    } else {
        Err(Error::PathOutsidePrefixes {
            path: path.to_owned(),
            prefixes: trust.prefixes.clone(),
        })
    }
}

/// What the open of one component found.
enum Opened {
    Fd(OwnedFd),
    Absent,
}

/// Reads `path` when `trust` trusts it: [`validate_path`], then every
/// component opened from `/` (`openat` with `O_NOFOLLOW`) and checked on
/// its open descriptor (`fstat`): each directory owned by the trusted
/// owner, not writable by its group or others, searchable by everyone; the
/// file a regular one, owned and not writable the same way, readable by
/// everyone, at most [`Trust::max_size`] bytes. The bytes returned are
/// read from that checked descriptor: parse them, never the path again.
///
/// `Ok(None)` only when a component does not exist; any other refusal is
/// an error.
pub fn read_trusted(path: &Path, trust: &Trust) -> Result<Option<Vec<u8>>, Error> {
    validate_path(path, trust)?;
    read_validated(path, trust)
}

/// Opens and checks `path` (already validated) component by component,
/// then reads it. `Ok(None)` only when a component does not exist.
pub(crate) fn read_validated(path: &Path, trust: &Trust) -> Result<Option<Vec<u8>>, Error> {
    let parts = segments(path)?;
    let skip = segments(&trust.root)?.len();
    let bytes = path.as_os_str().as_bytes();
    let at = |end: usize| PathBuf::from(OsStr::from_bytes(&bytes[..end]));
    let Some(((leaf, _), dirs)) = parts[skip..].split_last() else {
        return Err(Error::PathOutsidePrefixes {
            path: path.to_owned(),
            prefixes: trust.prefixes.clone(),
        });
    };

    let dir_flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut dir = match open_component(path, &trust.root, None, &trust.root, dir_flags)? {
        Opened::Fd(fd) => fd,
        Opened::Absent => return Ok(None),
    };
    check_dir(
        path,
        &trust.root,
        &stat(path, &trust.root, &dir)?,
        trust,
        true,
    )?;

    for (name, end) in dirs {
        let here = at(*end);
        dir = match open_component(path, &here, Some(&dir), OsStr::from_bytes(name), dir_flags)? {
            Opened::Fd(fd) => fd,
            Opened::Absent => return Ok(None),
        };
        check_dir(path, &here, &stat(path, &here, &dir)?, trust, true)?;
    }

    let file_flags =
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC;
    let fd = match open_component(path, path, Some(&dir), OsStr::from_bytes(leaf), file_flags)? {
        Opened::Fd(fd) => fd,
        Opened::Absent => return Ok(None),
    };
    let st = stat(path, path, &fd)?;
    check_file(path, &st, trust)?;

    read_capped(File::from(fd), path, trust.max_size).map(Some)
}

/// Opens `path` for reading, whoever owns it, never through a symbolic
/// link: every component opened from `/` with `O_NOFOLLOW`, as
/// [`read_trusted`] walks it but with none of its owner or mode checks, the
/// file itself without blocking (a FIFO is no wait) and a regular one. The
/// descriptor returned is the one checked: read or run it, never the path
/// again.
///
/// `Ok(None)` only when a component does not exist.
#[cfg(feature = "attestation")]
pub fn open_without_links(path: &Path) -> Result<Option<File>, Error> {
    let parts = segments(path)?;
    let bytes = path.as_os_str().as_bytes();
    let at = |end: usize| PathBuf::from(OsStr::from_bytes(&bytes[..end]));
    let not_a_file = || Error::NotARegularFile {
        path: path.to_owned(),
    };
    let Some(((leaf, _), dirs)) = parts.split_last() else {
        return Err(not_a_file());
    };

    let dir_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let root = Path::new("/");
    let mut dir = match open_component(path, root, None, root, dir_flags)? {
        Opened::Fd(fd) => fd,
        Opened::Absent => return Ok(None),
    };
    for (name, end) in dirs {
        let here = at(*end);
        dir = match open_component(path, &here, Some(&dir), OsStr::from_bytes(name), dir_flags)? {
            Opened::Fd(fd) => fd,
            Opened::Absent => return Ok(None),
        };
    }

    let file_flags =
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC;
    let fd = match open_component(path, path, Some(&dir), OsStr::from_bytes(leaf), file_flags)? {
        Opened::Fd(fd) => fd,
        Opened::Absent => return Ok(None),
    };
    if FileType::from_raw_mode(stat(path, path, &fd)?.st_mode) != FileType::RegularFile {
        return Err(not_a_file());
    }
    Ok(Some(File::from(fd)))
}

/// Reads `path`, at most `limit` bytes, whoever owns it, never through a
/// symbolic link: [`open_without_links`], then [`read_capped`]. The
/// attestation verifier's read of a file outside the folders only root
/// writes (a symbolic link anywhere on the path makes the file
/// unreadable).
///
/// `Ok(None)` only when a component does not exist.
#[cfg(feature = "attestation")]
pub fn read_without_links(path: &Path, limit: u64) -> Result<Option<Vec<u8>>, Error> {
    match open_without_links(path)? {
        Some(file) => read_capped(file, path, limit).map(Some),
        None => Ok(None),
    }
}

/// One entry of a folder read by [`list_without_links`].
#[cfg(feature = "attestation")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// Its name, as the folder holds it.
    pub name: std::ffi::OsString,
    /// Whether it is a regular file (a symbolic link is not, whatever it
    /// points to).
    pub regular: bool,
}

/// Where a walk of folders starts.
#[cfg(feature = "attestation")]
#[derive(Clone, Copy)]
enum Start<'a> {
    /// The folder at this absolute path (`/`, or a stand-in in tests): the
    /// walk opens it from `/` and checks it too.
    Root(&'a Path),
    /// An open folder: the walk starts from a copy of that descriptor and
    /// checks it too.
    Base(&'a OwnedFd),
}

/// What a walk requires of every folder it opens.
#[cfg(feature = "attestation")]
#[derive(Clone, Copy)]
enum Judge<'a> {
    /// A real folder, not a link: nothing else (the caller reads names
    /// only).
    Folder,
    /// Owned by the trusted owner and not writable by its group or others;
    /// with `search`, also searchable by everyone.
    Owned { trust: &'a Trust, search: bool },
}

#[cfg(feature = "attestation")]
fn judge_dir(path: &Path, here: &Path, st: &Stat, judge: Judge<'_>) -> Result<(), Error> {
    match judge {
        Judge::Folder => check_dir_kind(path, here, st),
        Judge::Owned { trust, search } => check_dir(path, here, st, trust, search),
    }
}

/// Opens the folder `names` lead to from `start`, one `openat` per
/// component with `O_NOFOLLOW`, each judged on its own descriptor (`fstat`).
/// `names` are the parts of `path` (the offsets say where each one ends in
/// it, for errors). `Ok(None)` only when a component does not exist.
#[cfg(feature = "attestation")]
fn open_dirs(
    path: &Path,
    start: Start<'_>,
    names: &[(&[u8], usize)],
    flags: OFlags,
    judge: Judge<'_>,
) -> Result<Option<OwnedFd>, Error> {
    let bytes = path.as_os_str().as_bytes();
    let at = |end: usize| PathBuf::from(OsStr::from_bytes(&bytes[..end]));
    let (mut dir, here) = match start {
        Start::Root(root) => match open_component(path, root, None, root, flags)? {
            Opened::Fd(fd) => (fd, root.to_owned()),
            Opened::Absent => return Ok(None),
        },
        Start::Base(base) => {
            let here = PathBuf::from(".");
            let fd = rustix::fs::openat(base, ".", flags, Mode::empty())
                .map_err(|e| io_error(path, &here, e.raw_os_error()))?;
            (fd, here)
        }
    };
    judge_dir(path, &here, &stat(path, &here, &dir)?, judge)?;
    for (name, end) in names {
        let here = at(*end);
        dir = match open_component(path, &here, Some(&dir), OsStr::from_bytes(name), flags)? {
            Opened::Fd(fd) => fd,
            Opened::Absent => return Ok(None),
        };
        judge_dir(path, &here, &stat(path, &here, &dir)?, judge)?;
    }
    Ok(Some(dir))
}

/// The parts of a relative, normalized path (no leading slash, no empty,
/// `.` or `..` part, no trailing slash, no NUL), with the byte offset where
/// each one ends.
#[cfg(feature = "attestation")]
fn relative_segments(path: &Path) -> Result<Vec<(&[u8], usize)>, Error> {
    let bytes = path.as_os_str().as_bytes();
    let mut out = Vec::new();
    let mut end = 0;
    for (index, part) in bytes.split(|b| *b == b'/').enumerate() {
        end += part.len() + usize::from(index > 0);
        if is_bad_part(part) {
            return Err(Error::PathNotNormalized {
                path: path.to_owned(),
            });
        }
        out.push((part, end));
    }
    Ok(out)
}

/// The folder walk of [`open_validated`] and [`open_dir_validated`]: the
/// descriptor of the file (`want_file`) or folder at `path` that `trust`
/// trusts, or `Ok(None)` when a component does not exist. Only `trust`'s
/// owner, root and prefixes count: unlike [`read_validated`], the walk
/// checks no read bit and no size, on purpose, since it reads nothing (the
/// caller reads at most the cap it needs from the descriptor), so
/// [`Trust::max_size`] is never looked at.
#[cfg(feature = "attestation")]
fn open_owned(
    path: &Path,
    base: Option<&OwnedFd>,
    trust: &Trust,
    want_file: bool,
) -> Result<Option<OwnedFd>, Error> {
    let (start, names) = match base {
        None => {
            validate_path(path, trust)?;
            let parts = segments(path)?;
            let skip = segments(&trust.root)?.len();
            (Start::Root(&trust.root), parts[skip..].to_vec())
        }
        Some(base) => (Start::Base(base), relative_segments(path)?),
    };
    let dir_flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let judge = Judge::Owned {
        trust,
        search: false,
    };
    if !want_file {
        return open_dirs(path, start, &names, dir_flags, judge);
    }
    let Some(((leaf, end), dirs)) = names.split_last() else {
        return Err(Error::NotARegularFile {
            path: path.to_owned(),
        });
    };
    let Some(dir) = open_dirs(path, start, dirs, dir_flags, judge)? else {
        return Ok(None);
    };
    let here = PathBuf::from(OsStr::from_bytes(&path.as_os_str().as_bytes()[..*end]));
    let file_flags =
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC;
    let fd = match open_component(path, &here, Some(&dir), OsStr::from_bytes(leaf), file_flags)? {
        Opened::Fd(fd) => fd,
        Opened::Absent => return Ok(None),
    };
    let st = stat(path, &here, &fd)?;
    check_file_kind(path, &st)?;
    check_owner_and_mode(path, &here, &st, trust)?;
    Ok(Some(fd))
}

/// Opens a file that root alone can have written, whatever it is for
/// (an ELF script or a companion a root program hashes and runs), and gives
/// back the descriptor that was checked: hash or run that descriptor, never
/// the path again.
///
/// With `base: None`, `path` is absolute and normalized and every component
/// is opened from `/`. With `Some(base)`, `path` is relative (normalized:
/// no leading slash, no empty, `.` or `..` part, no NUL) and every
/// component is opened from a copy of `base`, an open folder that
/// [`open_dir_validated`] returned. Each component is opened with
/// `O_NOFOLLOW` and judged on its own open descriptor: every folder (and
/// `base` itself) a real folder owned by root and not writable by its group
/// or others (a root-owned `1777` folder such as `/tmp` is refused as
/// [`Error::Writable`], a user's folder as [`Error::WrongOwner`]); the file
/// a regular one, owned by root and not writable by its group or others,
/// opened `O_RDONLY | O_NONBLOCK | O_CLOEXEC` (a FIFO is no wait). No size
/// is checked: the caller reads at most the cap it needs, whatever
/// `st_size` says.
///
/// `Ok(None)` only when a component does not exist.
#[cfg(feature = "attestation")]
pub fn open_validated(path: &Path, base: Option<&OwnedFd>) -> Result<Option<File>, Error> {
    open_owned(path, base, &Trust::root_owned(), true).map(|fd| fd.map(File::from))
}

/// Opens a folder the way [`open_validated`] checks every folder, and
/// gives back its descriptor (opened `O_PATH`, to be the `base` of later
/// [`open_validated`] calls: a package folder). With `base`, `path` is
/// relative to it; the folder itself is judged too.
///
/// `Ok(None)` only when a component does not exist.
#[cfg(feature = "attestation")]
pub fn open_dir_validated(path: &Path, base: Option<&OwnedFd>) -> Result<Option<OwnedFd>, Error> {
    open_owned(path, base, &Trust::root_owned(), false)
}

/// TEST ONLY (`test-trust` feature or the crate's own tests):
/// [`open_validated`] trusting `owner_uid` instead of root, with `root`
/// standing in for `/` when `base` is `None` (the walk checks `root` and
/// every folder below it).
///
/// # Panics
///
/// When `root` is not an absolute, normalized path.
#[cfg(all(feature = "attestation", any(test, feature = "test-trust")))]
pub fn open_validated_for_tests(
    owner_uid: u32,
    root: impl Into<PathBuf>,
    path: &Path,
    base: Option<&OwnedFd>,
) -> Result<Option<File>, Error> {
    open_owned(
        path,
        base,
        &Trust::owned_for_tests(owner_uid, root, 0),
        true,
    )
    .map(|fd| fd.map(File::from))
}

/// TEST ONLY (`test-trust` feature or the crate's own tests):
/// [`open_dir_validated`] trusting `owner_uid` instead of root, with `root`
/// standing in for `/` when `base` is `None`.
///
/// # Panics
///
/// When `root` is not an absolute, normalized path.
#[cfg(all(feature = "attestation", any(test, feature = "test-trust")))]
pub fn open_dir_validated_for_tests(
    owner_uid: u32,
    root: impl Into<PathBuf>,
    path: &Path,
    base: Option<&OwnedFd>,
) -> Result<Option<OwnedFd>, Error> {
    open_owned(
        path,
        base,
        &Trust::owned_for_tests(owner_uid, root, 0),
        false,
    )
}

/// Reads the names of the folder `dir`, whoever owns it, never through a
/// symbolic link: every component opened from `/` with `O_NOFOLLOW` (a link
/// anywhere on the path is [`Error::Symlink`]), the names read from that
/// open descriptor, never from the path. An entry is `regular` when its
/// type is a regular file (a link is not). At most [`MAX_LISTED`] entries
/// (more is [`Error::TooLarge`], `size` and `limit` counting entries), in
/// the folder's own order.
///
/// Only names: a caller that then reads a file the folder lists reads it
/// the trusted way, so a name added or removed in between changes nothing
/// it trusts.
///
/// `Ok(None)` only when a component does not exist.
#[cfg(feature = "attestation")]
pub fn list_without_links(dir: &Path) -> Result<Option<Vec<Listed>>, Error> {
    let parts = segments(dir)?;
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    match open_dirs(
        dir,
        Start::Root(Path::new("/")),
        &parts,
        flags,
        Judge::Folder,
    )? {
        Some(fd) => read_listing(dir, &fd).map(Some),
        None => Ok(None),
    }
}

/// [`list_without_links`] for a folder `trust` trusts: `dir` is `trust`'s
/// root or below it, and every folder from that root down (the listed one
/// included) is owned by the trusted owner, not writable by its group or
/// others and searchable by everyone, as [`read_trusted`] requires of a
/// file's folders.
#[cfg(feature = "attestation")]
pub(crate) fn list_trusted(dir: &Path, trust: &Trust) -> Result<Option<Vec<Listed>>, Error> {
    let parts = segments(dir)?;
    let root = segments(&trust.root)?;
    if parts.len() < root.len() || !parts.iter().zip(&root).all(|(a, b)| a.0 == b.0) {
        return Err(Error::PathOutsidePrefixes {
            path: dir.to_owned(),
            prefixes: trust.prefixes.clone(),
        });
    }
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let judge = Judge::Owned {
        trust,
        search: true,
    };
    match open_dirs(
        dir,
        Start::Root(&trust.root),
        &parts[root.len()..],
        flags,
        judge,
    )? {
        Some(fd) => read_listing(dir, &fd).map(Some),
        None => Ok(None),
    }
}

/// The entries of an open folder, bounded by [`MAX_LISTED`].
#[cfg(feature = "attestation")]
fn read_listing(dir: &Path, fd: &OwnedFd) -> Result<Vec<Listed>, Error> {
    let io = |e: Errno| io_error(dir, dir, e.raw_os_error());
    let mut found = Vec::new();
    for entry in rustix::fs::Dir::read_from(fd).map_err(io)? {
        let entry = entry.map_err(io)?;
        let name = entry.file_name();
        if name.to_bytes() == b"." || name.to_bytes() == b".." {
            continue;
        }
        if found.len() >= MAX_LISTED {
            return Err(Error::TooLarge {
                path: dir.to_owned(),
                size: found.len() as u64 + 1,
                limit: MAX_LISTED as u64,
            });
        }
        let kind = match entry.file_type() {
            // The folder's filesystem does not say: ask, without following.
            FileType::Unknown => rustix::fs::statat(fd, name, AtFlags::SYMLINK_NOFOLLOW)
                .map(|st| FileType::from_raw_mode(st.st_mode))
                .map_err(io)?,
            kind => kind,
        };
        found.push(Listed {
            name: OsStr::from_bytes(name.to_bytes()).to_owned(),
            regular: kind == FileType::RegularFile,
        });
    }
    Ok(found)
}

/// Reads an open regular file whole, at most `limit` bytes: the one bounded
/// read of [`read_trusted`], public so a caller reading a file it does not
/// trust (no owner or folder check) still never reads one without a cap.
///
/// A file whose size is already over `limit` (`fstat` of `file`) is refused
/// as [`Error::TooLarge`] before a byte is read. Otherwise at most
/// `limit + 1` bytes are read, so a file that grew since is refused too
/// (its `size` is then the bytes read). The caller opens `file` and checks
/// its kind (this reads whatever it is given; a FIFO would block, so open
/// one with `O_NONBLOCK` and refuse a non-regular file first). `path` only
/// names the file in errors.
pub fn read_capped(file: File, path: &Path, limit: u64) -> Result<Vec<u8>, Error> {
    let size = file
        .metadata()
        .map_err(|e| io_error(path, path, e.raw_os_error().unwrap_or(0)))?
        .len();
    if size > limit {
        return Err(Error::TooLarge {
            path: path.to_owned(),
            size,
            limit,
        });
    }
    // The capacity comes from the checked size, never above the limit.
    let mut buf = Vec::with_capacity(size as usize);
    file.take(limit.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|e| io_error(path, path, e.raw_os_error().unwrap_or(0)))?;
    if buf.len() as u64 > limit {
        return Err(Error::TooLarge {
            path: path.to_owned(),
            size: buf.len() as u64,
            limit,
        });
    }
    Ok(buf)
}

/// Opens `name` relative to `dir` (or by absolute path when `dir` is
/// `None`); `here` is the component's full path, for errors.
fn open_component(
    path: &Path,
    here: &Path,
    dir: Option<&OwnedFd>,
    name: impl AsRef<OsStr>,
    flags: OFlags,
) -> Result<Opened, Error> {
    let name = name.as_ref();
    let result = match dir {
        Some(dir) => rustix::fs::openat(dir, name, flags, Mode::empty()),
        None => rustix::fs::open(name, flags, Mode::empty()),
    };
    match result {
        Ok(fd) => Ok(Opened::Fd(fd)),
        Err(Errno::NOENT) => Ok(Opened::Absent),
        Err(Errno::LOOP) => Err(Error::Symlink {
            path: path.to_owned(),
            at: here.to_owned(),
        }),
        Err(Errno::ACCESS) => Err(Error::PermissionDenied {
            path: path.to_owned(),
            at: here.to_owned(),
        }),
        Err(Errno::NOTDIR) => {
            // Only says which refusal to report: the open already failed.
            let link = match dir {
                Some(dir) => rustix::fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW),
                None => rustix::fs::lstat(name),
            }
            .is_ok_and(|st| FileType::from_raw_mode(st.st_mode) == FileType::Symlink);
            Err(if link {
                Error::Symlink {
                    path: path.to_owned(),
                    at: here.to_owned(),
                }
            } else {
                Error::NotADirectory {
                    path: path.to_owned(),
                    at: here.to_owned(),
                }
            })
        }
        Err(e) => Err(io_error(path, here, e.raw_os_error())),
    }
}

fn stat(path: &Path, here: &Path, fd: &OwnedFd) -> Result<Stat, Error> {
    rustix::fs::fstat(fd).map_err(|e| io_error(path, here, e.raw_os_error()))
}

fn io_error(path: &Path, here: &Path, errno: i32) -> Error {
    Error::Io {
        path: path.to_owned(),
        at: here.to_owned(),
        errno,
    }
}

/// Owner and write bits, shared by directories and the file.
fn check_owner_and_mode(path: &Path, here: &Path, st: &Stat, trust: &Trust) -> Result<(), Error> {
    owned_and_not_writable(st, trust.owner).map_err(|failed| match failed {
        Untrusted::Owner => Error::WrongOwner {
            path: path.to_owned(),
            at: here.to_owned(),
            uid: st.st_uid,
            expected: trust.owner,
        },
        Untrusted::Writable => Error::Writable {
            path: path.to_owned(),
            at: here.to_owned(),
            mode: st.st_mode,
        },
    })
}

/// The node is a directory (not a link, not anything else).
fn check_dir_kind(path: &Path, here: &Path, st: &Stat) -> Result<(), Error> {
    match FileType::from_raw_mode(st.st_mode) {
        FileType::Directory => Ok(()),
        FileType::Symlink => Err(Error::Symlink {
            path: path.to_owned(),
            at: here.to_owned(),
        }),
        _ => Err(Error::NotADirectory {
            path: path.to_owned(),
            at: here.to_owned(),
        }),
    }
}

/// A trusted folder, the one rule of every walk: a real directory (not a
/// link), owned by `trust`'s owner and not writable by its group or
/// others; with `search`, also searchable by everyone.
fn check_dir(
    path: &Path,
    here: &Path,
    st: &Stat,
    trust: &Trust,
    search: bool,
) -> Result<(), Error> {
    check_dir_kind(path, here, st)?;
    check_owner_and_mode(path, here, st, trust)?;
    if search && st.st_mode & OTHER_SEARCH == 0 {
        return Err(Error::PermissionDenied {
            path: path.to_owned(),
            at: here.to_owned(),
        });
    }
    Ok(())
}

/// The node is a regular file (not a link, not anything else).
fn check_file_kind(path: &Path, st: &Stat) -> Result<(), Error> {
    match FileType::from_raw_mode(st.st_mode) {
        FileType::RegularFile => Ok(()),
        FileType::Symlink => Err(Error::Symlink {
            path: path.to_owned(),
            at: path.to_owned(),
        }),
        _ => Err(Error::NotARegularFile {
            path: path.to_owned(),
        }),
    }
}

fn check_file(path: &Path, st: &Stat, trust: &Trust) -> Result<(), Error> {
    check_file_kind(path, st)?;
    check_owner_and_mode(path, path, st, trust)?;
    if st.st_mode & OTHER_READ == 0 {
        return Err(Error::PermissionDenied {
            path: path.to_owned(),
            at: path.to_owned(),
        });
    }
    if st.st_size < 0 || st.st_size as u64 > trust.max_size {
        return Err(Error::TooLarge {
            path: path.to_owned(),
            size: st.st_size.max(0) as u64,
            limit: trust.max_size,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    /// A fresh directory under the crate's fixtures folder
    /// (`$HYPRNUX_POLICY_FIXTURES`, or `tests/fixtures.tmp/`), removed on drop.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let base = std::env::var_os("HYPRNUX_POLICY_FIXTURES")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures.tmp")
                });
            let dir = base.join(format!("unit-{}-{name}", std::process::id()));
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

    /// The `fstat` of a fresh file with `mode`, owned by the test's user.
    fn stat_with_mode(scratch: &Scratch, mode: u32) -> Stat {
        let path = scratch.0.join(format!("file-{mode:o}"));
        std::fs::write(&path, b"x").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        rustix::fs::fstat(File::open(&path).unwrap()).unwrap()
    }

    /// Verdict of the rule for a file of `mode` that the test's user owns,
    /// trusting `owner_offset` more than its real uid (0: the right owner).
    fn verdict(scratch: &Scratch, mode: u32, owner_offset: u32) -> Result<(), Untrusted> {
        let st = stat_with_mode(scratch, mode);
        owned_and_not_writable(&st, st.st_uid + owner_offset)
    }

    /// A file read without links: its bytes whoever owns it; nothing for
    /// a missing one; an error for a link anywhere on its path, a folder,
    /// a file over the cap or a relative path.
    #[cfg(feature = "attestation")]
    #[test]
    fn a_read_without_links_refuses_every_link_on_the_path() {
        let scratch = Scratch::new("no-links");
        let dir = scratch.0.join("pages");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("a.json"), b"{}").unwrap();
        std::os::unix::fs::symlink("a.json", dir.join("leaf.json")).unwrap();
        std::os::unix::fs::symlink(&dir, scratch.0.join("linked")).unwrap();
        assert_eq!(
            read_without_links(&dir.join("a.json"), 64).unwrap(),
            Some(b"{}".to_vec())
        );
        assert_eq!(
            read_without_links(&dir.join("none.json"), 64).unwrap(),
            None
        );
        assert!(matches!(
            read_without_links(&dir.join("leaf.json"), 64),
            Err(Error::Symlink { .. })
        ));
        assert!(matches!(
            read_without_links(&scratch.0.join("linked/a.json"), 64),
            Err(Error::Symlink { .. })
        ));
        assert!(matches!(
            read_without_links(&dir, 64),
            Err(Error::NotARegularFile { .. })
        ));
        assert!(matches!(
            read_without_links(&dir.join("a.json"), 1),
            Err(Error::TooLarge { .. })
        ));
        assert!(matches!(
            read_without_links(Path::new("pages/a.json"), 64),
            Err(Error::PathNotAbsolute { .. })
        ));
    }

    /// A fresh tree the test's own user owns, every folder `0755`:
    /// `<root>/pkg/{bin/tool (0755, "tool"), data.txt (0644, "data")}`.
    /// Returns the canonical `<root>`.
    #[cfg(feature = "attestation")]
    fn owned_tree(scratch: &Scratch) -> PathBuf {
        let root = std::fs::canonicalize(&scratch.0).unwrap();
        let bin = root.join("pkg/bin");
        std::fs::create_dir_all(&bin).unwrap();
        for dir in [&root, &root.join("pkg"), &bin] {
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        for (path, mode, bytes) in [
            (bin.join("tool"), 0o755, "tool"),
            (root.join("pkg/data.txt"), 0o644, "data"),
        ] {
            std::fs::write(&path, bytes).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        }
        root
    }

    /// The code of [`open_validated_for_tests`]'s verdict, trusting this
    /// test's own user.
    #[cfg(feature = "attestation")]
    fn open_code(root: &Path, path: &Path, base: Option<&OwnedFd>) -> &'static str {
        match open_validated_for_tests(effective_uid(), root, path, base) {
            Ok(Some(_)) => "ok",
            Ok(None) => "none",
            Err(error) => error.code(),
        }
    }

    #[cfg(feature = "attestation")]
    #[test]
    fn the_accepted_trust_is_root_below_the_unverified_folder_with_the_page_cap() {
        let trust = Trust::accepted_manifests();
        assert_eq!(trust.owner(), 0);
        assert_eq!(trust.max_size(), MAX_MANIFEST_SIZE);
        assert_eq!(ACCEPTED_MANIFESTS_DIR, "/etc/hyprnux/settings.d/unverified");
        let code = |path: &str| match validate_path(Path::new(path), &trust) {
            Ok(()) => "ok",
            Err(error) => error.code(),
        };
        assert_eq!(
            code("/etc/hyprnux/settings.d/unverified/app/page.json"),
            "ok"
        );
        assert_eq!(code("/etc/hyprnux/settings.d/unverified/page.json"), "ok");
        // The folder itself, a look-alike, a sibling, the system tier and a
        // climb out of it are not accepted pages.
        for outside in [
            "/etc/hyprnux/settings.d/unverified",
            "/etc/hyprnux/settings.d/unverified-x/page.json",
            "/etc/hyprnux/settings.d/page.json",
            "/usr/share/hyprnux/settings.d/app/page.json",
            "/etc/hyprnux/settings.d/unverified/../page.json",
        ] {
            assert!(
                matches!(
                    code(outside),
                    "path_outside_prefixes" | "path_not_normalized"
                ),
                "{outside}"
            );
        }
        // The system trust refuses the accepted folder, and the accepted
        // trust the system folder.
        assert_eq!(
            validate_path(
                Path::new("/etc/hyprnux/settings.d/unverified/app/page.json"),
                &Trust::manifests()
            )
            .unwrap_err()
            .code(),
            "path_outside_prefixes"
        );
    }

    #[cfg(feature = "attestation")]
    #[test]
    fn an_accepted_page_is_read_with_the_same_checks_as_a_system_page() {
        let scratch = Scratch::new("accepted-page-read");
        let root = owned_tree(&scratch);
        let trust =
            |offset: u32| Trust::accepted_manifests_for_tests(effective_uid() + offset, &root);
        let page = root.join("pkg/data.txt");
        assert_eq!(
            read_trusted(&page, &trust(0)).unwrap().as_deref(),
            Some(&b"data"[..])
        );
        assert_eq!(
            read_trusted(&page, &trust(1)).unwrap_err().code(),
            "wrong_owner"
        );
        std::fs::set_permissions(&page, std::fs::Permissions::from_mode(0o666)).unwrap();
        assert_eq!(
            read_trusted(&page, &trust(0)).unwrap_err().code(),
            "writable"
        );
        std::fs::set_permissions(&page, std::fs::Permissions::from_mode(0o644)).unwrap();
        std::fs::set_permissions(root.join("pkg"), std::fs::Permissions::from_mode(0o775)).unwrap();
        assert_eq!(
            read_trusted(&page, &trust(0)).unwrap_err().code(),
            "writable"
        );
        std::fs::set_permissions(root.join("pkg"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let big = root.join("pkg/big.json");
        std::fs::write(&big, vec![b' '; MAX_MANIFEST_SIZE as usize + 1]).unwrap();
        std::fs::set_permissions(&big, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(
            read_trusted(&big, &trust(0)).unwrap_err().code(),
            "too_large"
        );
    }

    #[cfg(feature = "attestation")]
    #[test]
    fn a_listing_by_descriptor_names_each_entry_and_refuses_every_link_on_the_path() {
        let scratch = Scratch::new("listing");
        let root = owned_tree(&scratch);
        let dir = root.join("pkg");
        std::os::unix::fs::symlink("data.txt", dir.join("link.json")).unwrap();
        std::os::unix::fs::symlink(&dir, root.join("linked")).unwrap();
        let fifo = dir.join("fifo.json");
        assert!(std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success());

        let mut listed = list_without_links(&dir).unwrap().unwrap();
        listed.sort_by(|a, b| a.name.cmp(&b.name));
        let seen: Vec<(String, bool)> = listed
            .iter()
            .map(|entry| (entry.name.to_string_lossy().into_owned(), entry.regular))
            .collect();
        assert_eq!(
            seen,
            [
                ("bin".to_string(), false),
                ("data.txt".to_string(), true),
                ("fifo.json".to_string(), false),
                ("link.json".to_string(), false),
            ]
        );
        assert_eq!(list_without_links(&dir.join("absent")).unwrap(), None);
        assert!(matches!(
            list_without_links(&root.join("linked")),
            Err(Error::Symlink { .. })
        ));
        assert!(matches!(
            list_without_links(&root.join("linked/bin")),
            Err(Error::Symlink { .. })
        ));
        assert!(matches!(
            list_without_links(&dir.join("data.txt")),
            Err(Error::NotADirectory { .. })
        ));
        assert!(matches!(
            list_without_links(Path::new("pkg")),
            Err(Error::PathNotAbsolute { .. })
        ));
        assert!(matches!(
            list_without_links(&dir.join("../pkg")),
            Err(Error::PathNotNormalized { .. })
        ));
        assert!(list_without_links(Path::new("/")).unwrap().is_some());
    }

    #[cfg(feature = "attestation")]
    #[test]
    fn a_listing_stops_at_the_entry_bound() {
        let scratch = Scratch::new("listing-bound");
        let root = owned_tree(&scratch);
        let dir = root.join("many");
        std::fs::create_dir(&dir).unwrap();
        for index in 0..MAX_LISTED {
            std::fs::File::create(dir.join(format!("{index}"))).unwrap();
        }
        assert_eq!(list_without_links(&dir).unwrap().unwrap().len(), MAX_LISTED);
        std::fs::File::create(dir.join("one-more")).unwrap();
        assert!(matches!(
            list_without_links(&dir),
            Err(Error::TooLarge { limit, .. }) if limit == MAX_LISTED as u64
        ));
    }

    #[cfg(feature = "attestation")]
    #[test]
    fn a_trusted_listing_checks_every_folder_down_to_the_listed_one() {
        let scratch = Scratch::new("listing-trusted");
        let root = owned_tree(&scratch);
        let trust = |offset: u32| Trust::owned_for_tests(effective_uid() + offset, &root, 0);
        let names = |dir: &Path, trust: &Trust| {
            list_trusted(dir, trust).map(|found| {
                found.map(|listed| {
                    let mut names: Vec<String> = listed
                        .into_iter()
                        .map(|entry| entry.name.to_string_lossy().into_owned())
                        .collect();
                    names.sort();
                    names
                })
            })
        };
        let pkg = root.join("pkg");
        assert_eq!(
            names(&pkg, &trust(0)).unwrap(),
            Some(vec!["bin".to_string(), "data.txt".to_string()])
        );
        assert_eq!(names(&root.join("nope"), &trust(0)).unwrap(), None);
        // The stand-in root itself may be listed.
        assert!(names(&root, &trust(0)).unwrap().is_some());
        assert_eq!(names(&pkg, &trust(1)).unwrap_err().code(), "wrong_owner");
        std::fs::set_permissions(&pkg, std::fs::Permissions::from_mode(0o775)).unwrap();
        assert_eq!(names(&pkg, &trust(0)).unwrap_err().code(), "writable");
        std::fs::set_permissions(&pkg, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(
            names(&pkg, &trust(0)).unwrap_err().code(),
            "permission_denied"
        );
        std::fs::set_permissions(&pkg, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Outside the trust's root.
        assert_eq!(
            names(Path::new("/usr"), &trust(0)).unwrap_err().code(),
            "path_outside_prefixes"
        );
        std::os::unix::fs::symlink(&pkg, root.join("linked")).unwrap();
        assert_eq!(
            names(&root.join("linked"), &trust(0)).unwrap_err().code(),
            "symlink"
        );
    }

    #[cfg(feature = "attestation")]
    #[test]
    fn a_validated_open_gives_the_descriptor_it_checked() {
        let scratch = Scratch::new("validated-open");
        let root = owned_tree(&scratch);
        let tool = root.join("pkg/bin/tool");
        let mut file = open_validated_for_tests(effective_uid(), &root, &tool, None)
            .unwrap()
            .unwrap();
        let mut seen = String::new();
        file.read_to_string(&mut seen).unwrap();
        assert_eq!(seen, "tool");

        // The path swapped for another file after the open: the descriptor
        // still reads what was checked.
        let other = root.join("pkg/bin/other");
        std::fs::write(&other, b"swapped").unwrap();
        std::fs::set_permissions(&other, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut file = open_validated_for_tests(effective_uid(), &root, &tool, None)
            .unwrap()
            .unwrap();
        std::fs::rename(&other, &tool).unwrap();
        let mut seen = String::new();
        file.read_to_string(&mut seen).unwrap();
        assert_eq!(seen, "tool");
        assert_eq!(
            open_code(&root, &root.join("pkg/bin/missing"), None),
            "none"
        );
        assert_eq!(open_code(&root, &root.join("nope/tool"), None), "none");
    }

    #[cfg(feature = "attestation")]
    #[test]
    fn a_validated_open_refuses_a_file_or_a_folder_root_alone_did_not_write() {
        let scratch = Scratch::new("validated-refusals");
        let root = owned_tree(&scratch);
        let tool = root.join("pkg/bin/tool");
        assert_eq!(open_code(&root, &tool, None), "ok");
        // Another owner: refused at the first folder (the stand-in root).
        assert_eq!(
            open_validated_for_tests(effective_uid() + 1, &root, &tool, None)
                .unwrap_err()
                .code(),
            "wrong_owner"
        );
        // Group or other write bit on the file, then on each folder.
        for mode in [0o775, 0o757, 0o777] {
            std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(mode)).unwrap();
            assert_eq!(open_code(&root, &tool, None), "writable", "{mode:o}");
        }
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        for folder in [root.clone(), root.join("pkg"), root.join("pkg/bin")] {
            for mode in [0o775, 0o757, 0o1777] {
                std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).unwrap();
                let error =
                    open_validated_for_tests(effective_uid(), &root, &tool, None).unwrap_err();
                assert_eq!(error.code(), "writable", "{} {mode:o}", folder.display());
                assert!(
                    matches!(&error, Error::Writable { at, .. } if *at == folder),
                    "{error}"
                );
            }
            std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        // A folder is no file, a FIFO is no wait, a link is no file.
        assert_eq!(
            open_code(&root, &root.join("pkg/bin"), None),
            "not_a_regular_file"
        );
        let fifo = root.join("pkg/fifo");
        assert!(std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success());
        assert_eq!(open_code(&root, &fifo, None), "not_a_regular_file");
        std::os::unix::fs::symlink("bin/tool", root.join("pkg/leaf")).unwrap();
        assert_eq!(open_code(&root, &root.join("pkg/leaf"), None), "symlink");
        std::os::unix::fs::symlink(root.join("pkg"), root.join("linked")).unwrap();
        assert_eq!(
            open_code(&root, &root.join("linked/bin/tool"), None),
            "symlink"
        );
        // Not below the stand-in root, not absolute, not normalized.
        assert_eq!(
            open_code(&root, Path::new("/usr/bin/true"), None),
            "path_outside_prefixes"
        );
        assert_eq!(
            open_code(&root, Path::new("pkg/bin/tool"), None),
            "path_not_absolute"
        );
        assert_eq!(
            open_code(&root, &root.join("pkg/../pkg/bin/tool"), None),
            "path_not_normalized"
        );
    }

    #[cfg(feature = "attestation")]
    #[test]
    fn a_validated_open_does_not_check_the_size_but_the_capped_read_does() {
        let scratch = Scratch::new("validated-size");
        let root = owned_tree(&scratch);
        let big = root.join("pkg/big");
        let file = std::fs::File::create(&big).unwrap();
        file.set_len(1 << 32).unwrap();
        drop(file);
        std::fs::set_permissions(&big, std::fs::Permissions::from_mode(0o755)).unwrap();
        let file = open_validated_for_tests(effective_uid(), &root, &big, None)
            .unwrap()
            .unwrap();
        assert!(matches!(
            read_capped(file, &big, 1024),
            Err(Error::TooLarge { .. })
        ));
    }

    #[cfg(feature = "attestation")]
    #[test]
    fn a_validated_open_from_a_folder_descriptor_walks_a_relative_path() {
        let scratch = Scratch::new("validated-base");
        let root = owned_tree(&scratch);
        let pkg = root.join("pkg");
        let base = open_dir_validated_for_tests(effective_uid(), &root, &pkg, None)
            .unwrap()
            .unwrap();
        let open = |relative: &str| {
            open_validated_for_tests(effective_uid(), &root, Path::new(relative), Some(&base))
        };
        let mut seen = String::new();
        open("bin/tool")
            .unwrap()
            .unwrap()
            .read_to_string(&mut seen)
            .unwrap();
        assert_eq!(seen, "tool");
        assert!(open("bin/missing").unwrap().is_none());
        assert!(open("nope/tool").unwrap().is_none());
        for relative in [
            "",
            "/bin/tool",
            "bin//tool",
            "bin/./tool",
            "../pkg/data.txt",
            "bin/tool/",
        ] {
            assert_eq!(
                open(relative).unwrap_err().code(),
                "path_not_normalized",
                "{relative:?}"
            );
        }
        assert_eq!(open("bin").unwrap_err().code(), "not_a_regular_file");

        // A link inside the folder, to a file or to a folder.
        std::os::unix::fs::symlink("bin/tool", pkg.join("leaf")).unwrap();
        std::os::unix::fs::symlink(pkg.join("bin"), pkg.join("linked")).unwrap();
        assert_eq!(open("leaf").unwrap_err().code(), "symlink");
        assert_eq!(open("linked/tool").unwrap_err().code(), "symlink");
        // A folder under it that another user could write.
        std::fs::set_permissions(pkg.join("bin"), std::fs::Permissions::from_mode(0o1777)).unwrap();
        assert_eq!(open("bin/tool").unwrap_err().code(), "writable");
        std::fs::set_permissions(pkg.join("bin"), std::fs::Permissions::from_mode(0o755)).unwrap();

        // The base itself is judged: it was fine when opened, not now.
        std::fs::set_permissions(&pkg, std::fs::Permissions::from_mode(0o775)).unwrap();
        assert_eq!(open("data.txt").unwrap_err().code(), "writable");
        std::fs::set_permissions(&pkg, std::fs::Permissions::from_mode(0o755)).unwrap();
        // A folder opened under a base.
        let bin =
            open_dir_validated_for_tests(effective_uid(), &root, Path::new("bin"), Some(&base))
                .unwrap()
                .unwrap();
        let mut seen = String::new();
        open_validated_for_tests(effective_uid(), &root, Path::new("tool"), Some(&bin))
            .unwrap()
            .unwrap()
            .read_to_string(&mut seen)
            .unwrap();
        assert_eq!(seen, "tool");
        assert_eq!(
            open_dir_validated_for_tests(effective_uid(), &root, Path::new("linked"), Some(&base))
                .unwrap_err()
                .code(),
            "symlink"
        );
        assert!(open_dir_validated_for_tests(
            effective_uid(),
            &root,
            Path::new("none"),
            Some(&base)
        )
        .unwrap()
        .is_none());
        assert_eq!(
            open_dir_validated_for_tests(
                effective_uid(),
                &root,
                Path::new("data.txt"),
                Some(&base)
            )
            .unwrap_err()
            .code(),
            "not_a_directory"
        );
    }

    #[test]
    fn the_write_mask_is_group_and_other_write() {
        assert_eq!(GROUP_OTHER_WRITE, 0o020 | 0o002);
    }

    #[test]
    fn an_owned_file_without_group_or_other_write_is_trusted() {
        let scratch = Scratch::new("accepted");
        for mode in [0o644, 0o755, 0o600, 0o444, 0o700, 0o400, 0o640, 0o604] {
            assert_eq!(verdict(&scratch, mode, 0), Ok(()), "{mode:o}");
        }
    }

    #[test]
    fn the_group_write_bit_alone_is_refused() {
        let scratch = Scratch::new("group-bit");
        for mode in [0o620, 0o660, 0o720, 0o664] {
            assert_eq!(
                verdict(&scratch, mode, 0),
                Err(Untrusted::Writable),
                "{mode:o}"
            );
        }
    }

    #[test]
    fn the_other_write_bit_alone_is_refused() {
        let scratch = Scratch::new("other-bit");
        for mode in [0o602, 0o646, 0o702, 0o642] {
            assert_eq!(
                verdict(&scratch, mode, 0),
                Err(Untrusted::Writable),
                "{mode:o}"
            );
        }
    }

    #[test]
    fn both_write_bits_are_refused() {
        let scratch = Scratch::new("both-bits");
        for mode in [0o622, 0o666, 0o777] {
            assert_eq!(
                verdict(&scratch, mode, 0),
                Err(Untrusted::Writable),
                "{mode:o}"
            );
        }
    }

    #[test]
    fn another_owner_is_refused_before_the_mode() {
        let scratch = Scratch::new("owner");
        // A mode that would pass, and ones that would not: always the owner.
        for mode in [0o644, 0o600, 0o620, 0o602, 0o666] {
            assert_eq!(
                verdict(&scratch, mode, 1),
                Err(Untrusted::Owner),
                "{mode:o}"
            );
        }
    }

    #[test]
    fn the_refusal_names_its_reason() {
        assert_eq!(
            Untrusted::Owner.to_string(),
            "not owned by the expected user"
        );
        assert_eq!(
            Untrusted::Writable.to_string(),
            "writable by its group or by others"
        );
    }

    #[test]
    fn the_exported_bits_are_the_group_and_the_other_write_bit() {
        assert_eq!(GROUP_WRITE, 0o020);
        assert_eq!(OTHER_WRITE, 0o002);
        assert_eq!(GROUP_OTHER_WRITE, GROUP_WRITE | OTHER_WRITE);
    }

    /// The rule takes a rustix `Stat`, a std `Metadata` or a spelled-out
    /// `Ownership`, with the same verdict for the same file.
    #[test]
    fn the_rule_reads_a_stat_a_metadata_or_an_ownership() {
        let scratch = Scratch::new("inputs");
        for mode in [0o644, 0o620, 0o602] {
            let path = scratch.0.join(format!("file-{mode:o}"));
            let stat = stat_with_mode(&scratch, mode);
            let meta = std::fs::symlink_metadata(&path).unwrap();
            let owner = stat.st_uid;
            assert_eq!(Ownership::from(&stat), Ownership::from(&meta));
            let expected = owned_and_not_writable(&stat, owner);
            assert_eq!(owned_and_not_writable(&meta, owner), expected);
            assert_eq!(
                owned_and_not_writable(
                    Ownership {
                        uid: stat.st_uid,
                        mode: stat.st_mode,
                    },
                    owner,
                ),
                expected
            );
            assert_eq!(
                owned_and_not_writable(&meta, owner + 1),
                Err(Untrusted::Owner)
            );
        }
    }

    #[test]
    fn an_ownership_is_judged_on_its_own_fields() {
        let rule = |uid, mode| owned_and_not_writable(Ownership { uid, mode }, 0);
        assert_eq!(rule(0, 0o100644), Ok(()));
        assert_eq!(rule(0, 0o040755), Ok(()));
        assert_eq!(rule(0, 0o100664), Err(Untrusted::Writable));
        assert_eq!(rule(0, 0o100646), Err(Untrusted::Writable));
        assert_eq!(rule(0, 0o041777), Err(Untrusted::Writable));
        assert_eq!(rule(1000, 0o100644), Err(Untrusted::Owner));
        assert_eq!(rule(1000, 0o100666), Err(Untrusted::Owner));
    }

    #[test]
    fn check_owner_and_mode_keeps_its_errors() {
        let scratch = Scratch::new("errors");
        let (path, here) = (Path::new("/etc/x"), Path::new("/etc"));
        let ok = stat_with_mode(&scratch, 0o644);
        let open = stat_with_mode(&scratch, 0o666);
        let mine = ok.st_uid;
        let trust = |owner| Trust::for_tests(owner, "/srv/fx");

        assert!(check_owner_and_mode(path, here, &ok, &trust(mine)).is_ok());
        match check_owner_and_mode(path, here, &open, &trust(mine)) {
            Err(Error::Writable { path: p, at, mode }) => {
                assert_eq!(
                    (p.as_path(), at.as_path(), mode),
                    (path, here, open.st_mode)
                );
            }
            other => panic!("expected Writable, got {other:?}"),
        }
        // The owner comes first, with the real and the expected uid.
        match check_owner_and_mode(path, here, &open, &trust(mine + 1)) {
            Err(Error::WrongOwner {
                path: p,
                at,
                uid,
                expected,
            }) => {
                assert_eq!(
                    (p.as_path(), at.as_path(), uid, expected),
                    (path, here, mine, mine + 1)
                );
            }
            other => panic!("expected WrongOwner, got {other:?}"),
        }
    }

    /// A stand-in `settings.d` in `scratch` (0755, canonical) holding
    /// `pkg/page.json` (0644) with `bytes`; returns the stand-in and the
    /// page's path.
    fn manifests_tree(scratch: &Scratch, bytes: &[u8]) -> (PathBuf, PathBuf) {
        let settings_d = std::fs::canonicalize(&scratch.0)
            .unwrap()
            .join("settings.d");
        let pkg = settings_d.join("pkg");
        std::fs::create_dir_all(&pkg).unwrap();
        for dir in [&settings_d, &pkg] {
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let page = pkg.join("page.json");
        std::fs::write(&page, bytes).unwrap();
        std::fs::set_permissions(&page, std::fs::Permissions::from_mode(0o644)).unwrap();
        (settings_d, page)
    }

    /// [`read_trusted`]'s verdict on `page` under the stand-in, trusting
    /// this test's own user (or `owner_offset` more).
    fn manifest_code(settings_d: &Path, page: &Path, owner_offset: u32) -> &'static str {
        let trust = Trust::manifests_for_tests(effective_uid() + owner_offset, settings_d);
        match read_trusted(page, &trust) {
            Ok(Some(_)) => "ok",
            Ok(None) => "none",
            Err(e) => e.code(),
        }
    }

    #[test]
    fn the_manifest_trust_is_root_below_settings_d_with_its_own_cap() {
        let trust = Trust::manifests();
        assert_eq!(trust.owner(), 0);
        assert_eq!(trust.max_size(), MAX_MANIFEST_SIZE);
        assert_eq!(MAX_MANIFEST_SIZE, 256 * 1024);
        assert_eq!(Trust::system().max_size(), MAX_FILE_SIZE);
        let verdict = |path: &str, trust: &Trust| match validate_path(Path::new(path), trust) {
            Ok(()) => "ok",
            Err(e) => e.code(),
        };
        let pages = "/usr/share/hyprnux/settings.d";
        assert_eq!(verdict(&format!("{pages}/a.json"), &trust), "ok");
        assert_eq!(verdict(&format!("{pages}/pkg/a.json"), &trust), "ok");
        assert_eq!(verdict(pages, &trust), "path_outside_prefixes");
        assert_eq!(
            verdict("/usr/share/hyprnux/settings.d-x/a.json", &trust),
            "path_outside_prefixes"
        );
        assert_eq!(
            verdict(&format!("{pages}/../settings.d-x/a.json"), &trust),
            "path_not_normalized"
        );
        assert_eq!(
            verdict("/home/u/.config/hyprnux/settings.d/a.json", &trust),
            "path_outside_prefixes"
        );
        assert_eq!(
            verdict("/etc/hyprnux/a.json", &trust),
            "path_outside_prefixes"
        );
        // Each trust keeps to its own folders.
        assert_eq!(
            verdict(&format!("{pages}/a.json"), &Trust::system()),
            "path_outside_prefixes"
        );
    }

    #[test]
    fn an_owned_page_nobody_else_can_write_is_read_from_its_descriptor() {
        let scratch = Scratch::new("manifest-ok");
        let (settings_d, page) = manifests_tree(&scratch, b"{\"id\": \"p\"}");
        let trust = Trust::manifests_for_tests(effective_uid(), &settings_d);
        assert_eq!(
            read_trusted(&page, &trust).unwrap().as_deref(),
            Some(&b"{\"id\": \"p\"}"[..])
        );
        assert_eq!(
            manifest_code(&settings_d, &settings_d.join("pkg/absent.json"), 0),
            "none"
        );
        // Outside the stand-in, or a climb out of it: never read.
        assert_eq!(
            manifest_code(&settings_d, &scratch.0.join("page.json"), 0),
            "path_outside_prefixes"
        );
        assert_eq!(
            manifest_code(&settings_d, &settings_d.join("pkg/../pkg/page.json"), 0),
            "path_not_normalized"
        );
    }

    #[test]
    fn a_page_of_another_owner_is_refused() {
        let scratch = Scratch::new("manifest-owner");
        let (settings_d, page) = manifests_tree(&scratch, b"{}");
        assert_eq!(manifest_code(&settings_d, &page, 1), "wrong_owner");
    }

    #[test]
    fn a_page_its_group_or_others_can_write_is_refused() {
        for mode in [0o664, 0o646, 0o666] {
            let scratch = Scratch::new(&format!("manifest-file-{mode:o}"));
            let (settings_d, page) = manifests_tree(&scratch, b"{}");
            std::fs::set_permissions(&page, std::fs::Permissions::from_mode(mode)).unwrap();
            assert_eq!(manifest_code(&settings_d, &page, 0), "writable", "{mode:o}");
        }
    }

    /// Group or other write on the package folder or on `settings.d`
    /// itself refuses every page below it.
    #[test]
    fn a_page_below_a_folder_its_group_or_others_can_write_is_refused() {
        for depth in [1, 2] {
            for mode in [0o775, 0o757, 0o1777] {
                let scratch = Scratch::new(&format!("manifest-dir-{depth}-{mode:o}"));
                let (settings_d, page) = manifests_tree(&scratch, b"{}");
                let folder = page.ancestors().nth(depth).unwrap().to_path_buf();
                std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).unwrap();
                match read_trusted(
                    &page,
                    &Trust::manifests_for_tests(effective_uid(), &settings_d),
                ) {
                    Err(Error::Writable { at, .. }) => assert_eq!(at, folder, "{mode:o}"),
                    other => panic!("{depth} {mode:o}: expected Writable, got {other:?}"),
                }
                std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
    }

    /// A package folder or `settings.d` itself that others cannot cross
    /// (no `o+x`) refuses every page below it, though its owner, this
    /// test's user, crosses it: the refusal is the walk's own, so root and
    /// an ordinary user reach the same verdict. With `o+x` it is crossed.
    #[test]
    fn a_page_below_a_folder_others_cannot_cross_is_refused() {
        for depth in [1, 2] {
            for (mode, crossed) in [
                (0o750, false),
                (0o754, false),
                (0o700, false),
                (0o751, true),
                (0o711, true),
            ] {
                let scratch = Scratch::new(&format!("manifest-search-{depth}-{mode:o}"));
                let (settings_d, page) = manifests_tree(&scratch, b"{}");
                let folder = page.ancestors().nth(depth).unwrap().to_path_buf();
                std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).unwrap();
                let read = read_trusted(
                    &page,
                    &Trust::manifests_for_tests(effective_uid(), &settings_d),
                );
                std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
                match (read, crossed) {
                    (Ok(Some(bytes)), true) => assert_eq!(bytes, b"{}", "{depth} {mode:o}"),
                    (Err(Error::PermissionDenied { at, .. }), false) => {
                        assert_eq!(at, folder, "{depth} {mode:o}")
                    }
                    (other, _) => panic!("{depth} {mode:o}: crossed {crossed}, got {other:?}"),
                }
            }
        }
    }

    #[test]
    fn a_symlinked_page_or_folder_is_refused() {
        let scratch = Scratch::new("manifest-links");
        let (settings_d, page) = manifests_tree(&scratch, b"{}");
        // The link and its target are both owned and in the trusted tree.
        let linked_page = settings_d.join("pkg/linked.json");
        std::os::unix::fs::symlink("page.json", &linked_page).unwrap();
        assert_eq!(manifest_code(&settings_d, &linked_page, 0), "symlink");
        let linked_dir = settings_d.join("linked");
        std::os::unix::fs::symlink("pkg", &linked_dir).unwrap();
        assert_eq!(
            manifest_code(&settings_d, &linked_dir.join("page.json"), 0),
            "symlink"
        );
        assert_eq!(manifest_code(&settings_d, &page, 0), "ok");
    }

    #[test]
    fn a_fifo_or_a_folder_is_no_page() {
        let scratch = Scratch::new("manifest-kinds");
        let (settings_d, _) = manifests_tree(&scratch, b"{}");
        let fifo = settings_d.join("pkg/fifo.json");
        rustix::fs::mknodat(
            rustix::fs::CWD,
            &fifo,
            FileType::Fifo,
            Mode::from_raw_mode(0o644),
            0,
        )
        .unwrap();
        // Opened non-blocking: refused at once, never waiting for a writer.
        assert_eq!(manifest_code(&settings_d, &fifo, 0), "not_a_regular_file");
        let folder = settings_d.join("pkg/folder.json");
        std::fs::create_dir(&folder).unwrap();
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(manifest_code(&settings_d, &folder, 0), "not_a_regular_file");
    }

    #[test]
    fn a_page_over_256_kib_is_refused_with_its_limit() {
        let scratch = Scratch::new("manifest-size");
        let cap = MAX_MANIFEST_SIZE as usize;
        let (settings_d, page) = manifests_tree(&scratch, &vec![b' '; cap]);
        assert_eq!(
            manifest_code(&settings_d, &page, 0),
            "ok",
            "exactly the cap"
        );
        std::fs::write(&page, vec![b' '; cap + 1]).unwrap();
        match read_trusted(
            &page,
            &Trust::manifests_for_tests(effective_uid(), &settings_d),
        ) {
            Err(e @ Error::TooLarge { .. }) => {
                assert_eq!(
                    e,
                    Error::TooLarge {
                        path: page.clone(),
                        size: cap as u64 + 1,
                        limit: MAX_MANIFEST_SIZE,
                    }
                );
                assert!(
                    e.to_string().ends_with(&format!("the limit is {cap}")),
                    "{e}"
                );
            }
            other => panic!("expected TooLarge, got {other:?}"),
        }
        // Refused on its size before any read: the size named is the
        // file's own, not the bytes a capped read would stop at.
        std::fs::write(&page, vec![b' '; cap + 4096]).unwrap();
        assert!(matches!(
            read_trusted(&page, &Trust::manifests_for_tests(effective_uid(), &settings_d)),
            Err(Error::TooLarge { size, .. }) if size == cap as u64 + 4096
        ));
        // A locks file keeps its own, smaller cap.
        let locks = Trust::for_tests(effective_uid(), std::fs::canonicalize(&scratch.0).unwrap());
        let file = std::fs::canonicalize(&scratch.0)
            .unwrap()
            .join("etc/x.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        for dir in [
            file.parent().unwrap(),
            &std::fs::canonicalize(&scratch.0).unwrap(),
        ] {
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        std::fs::write(&file, vec![b' '; MAX_FILE_SIZE as usize + 1]).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(matches!(
            read_trusted(&file, &locks),
            Err(Error::TooLarge { limit, .. }) if limit == MAX_FILE_SIZE
        ));
    }

    fn check(path: &str) -> &'static str {
        match validate_path(Path::new(path), &Trust::system()) {
            Ok(()) => "ok",
            Err(e) => e.code(),
        }
    }

    #[test]
    fn path_rules() {
        assert_eq!(check("/etc/hyprnux/store-locks.json"), "ok");
        assert_eq!(check("/usr/lib/hyprnux/store-locks.json"), "ok");
        assert_eq!(check("/etc/x"), "ok");
        assert_eq!(check(""), "path_not_absolute");
        assert_eq!(check("etc/x"), "path_not_absolute");
        assert_eq!(check("/"), "path_not_normalized");
        assert_eq!(check("/etc/"), "path_not_normalized");
        assert_eq!(check("/etc//x"), "path_not_normalized");
        assert_eq!(check("//etc/x"), "path_not_normalized");
        assert_eq!(check("/etc/./x"), "path_not_normalized");
        assert_eq!(check("/etc/../x"), "path_not_normalized");
        assert_eq!(check("/etc/x/"), "path_not_normalized");
        assert_eq!(check("/etc/x\0y"), "path_not_normalized");
        assert_eq!(check("/etc"), "path_outside_prefixes");
        assert_eq!(check("/usr/lib"), "path_outside_prefixes");
        assert_eq!(check("/usr/x"), "path_outside_prefixes");
        assert_eq!(check("/etcetera/x"), "path_outside_prefixes");
        assert_eq!(check("/usr/libexec/x"), "path_outside_prefixes");
        assert_eq!(check("/home/u/.config/x"), "path_outside_prefixes");
    }

    #[test]
    fn test_trust_reroots_the_prefixes() {
        let t = Trust::for_tests(1000, "/srv/fx");
        assert!(validate_path(Path::new("/srv/fx/etc/a.json"), &t).is_ok());
        assert!(validate_path(Path::new("/srv/fx/usr/lib/a.json"), &t).is_ok());
        assert!(validate_path(Path::new("/etc/a.json"), &t).is_err());
        assert!(validate_path(Path::new("/srv/fx/a.json"), &t).is_err());
    }

    /// The text of the refusal of `path` under `trust`.
    fn refusal(path: &str, trust: &Trust) -> String {
        validate_path(Path::new(path), trust)
            .expect_err("refused")
            .to_string()
    }

    /// The refusal names the prefixes of the trust in use, not a
    /// fixed pair: locks below `/etc/` and `/usr/lib/`, Settings pages below
    /// the one settings folder, a test trust its stand-in folders.
    #[test]
    fn a_refusal_for_a_prefix_names_the_prefixes_of_the_trust_in_use() {
        let locks = refusal("/home/u/x.json", &Trust::system());
        assert_eq!(
            locks,
            "/home/u/x.json: it must be a file below /etc/ or /usr/lib/"
        );
        let pages = refusal("/etc/x.json", &Trust::manifests());
        assert_eq!(
            pages,
            "/etc/x.json: it must be a file below /usr/share/hyprnux/settings.d/"
        );
        assert!(!pages.contains("/usr/lib/") && !locks.contains("settings.d"));
        assert_eq!(
            refusal("/etc/x.json", &Trust::for_tests(1000, "/srv/fx")),
            "/etc/x.json: it must be a file below /srv/fx/etc/ or /srv/fx/usr/lib/"
        );
        assert_eq!(
            refusal(
                "/etc/x.json",
                &Trust::manifests_for_tests(1000, "/srv/fx/settings.d")
            ),
            "/etc/x.json: it must be a file below /srv/fx/settings.d/"
        );
        // The same text on the reading route.
        let read = read_trusted(Path::new("/etc/x.json"), &Trust::manifests())
            .expect_err("refused")
            .to_string();
        assert_eq!(read, pages);
    }

    /// The other two path refusals say nothing about locks: the trust
    /// behind them may be a Settings page's.
    #[test]
    fn the_path_refusals_do_not_speak_of_a_locks_file() {
        for trust in [Trust::system(), Trust::manifests()] {
            for path in [
                "",
                "etc/x",
                "/etc//x",
                "/etc/../x",
                "/usr/share/hyprnux/settings.d/x/",
            ] {
                let text = refusal(path, &trust);
                assert!(!text.contains("locks"), "{text}");
            }
        }
        assert_eq!(
            refusal("etc/x", &Trust::manifests()),
            "etc/x: the path is not absolute"
        );
    }

    /// The one bounded read. Exactly the limit is read; one more
    /// is refused, and a file already over the limit is refused on its size
    /// before a byte is read (a sparse 1 GiB file names its own size, where
    /// a read stopped at the limit could only say limit + 1).
    #[test]
    fn read_capped_stops_at_the_limit_and_refuses_on_size_before_reading() {
        let scratch = Scratch::new("capped");
        let path = scratch.0.join("f");
        let read = |bytes: &[u8], limit: u64| {
            std::fs::write(&path, bytes).unwrap();
            read_capped(File::open(&path).unwrap(), &path, limit)
        };
        assert_eq!(read(b"12345", 5).unwrap(), b"12345");
        assert_eq!(read(b"", 5).unwrap(), b"");
        match read(b"123456", 5) {
            Err(Error::TooLarge { size, limit, .. }) => assert_eq!((size, limit), (6, 5)),
            other => panic!("expected TooLarge, got {other:?}"),
        }
        let sparse = File::create(&path).unwrap();
        sparse.set_len(1 << 30).unwrap();
        match read_capped(File::open(&path).unwrap(), &path, 1024) {
            Err(Error::TooLarge { size, limit, .. }) => assert_eq!((size, limit), (1 << 30, 1024)),
            other => panic!("expected TooLarge, got {other:?}"),
        }
        // A file that reports no size but streams past the limit is cut
        // at limit + 1 bytes.
        match read_capped(
            File::open("/dev/zero").unwrap(),
            Path::new("/dev/zero"),
            100,
        ) {
            Err(Error::TooLarge { size, limit, .. }) => assert_eq!((size, limit), (101, 100)),
            other => panic!("expected TooLarge, got {other:?}"),
        }
    }

    #[test]
    #[should_panic(expected = "not an absolute, normalized path")]
    fn test_trust_refuses_a_relative_root() {
        let _ = Trust::for_tests(1000, "fx");
    }

    /// A checkout of its own in `scratch` (the scratch folder is the
    /// root), every folder `0755`, and its crate folder.
    fn checkout(scratch: &Scratch) -> (PathBuf, PathBuf) {
        let root = std::fs::canonicalize(&scratch.0).unwrap();
        let krate = root.join("packages/hyprnux-settings");
        std::fs::create_dir_all(&krate).unwrap();
        for dir in [&root, &root.join("packages"), &krate] {
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        (root, krate)
    }

    fn reason(result: Result<(), CheckoutUntrusted>) -> (CheckoutLevel, CheckoutReason) {
        let refused = result.expect_err("refused");
        (refused.level, refused.reason)
    }

    #[test]
    fn the_effective_uid_owns_what_this_process_creates() {
        let scratch = Scratch::new("euid");
        let meta = std::fs::symlink_metadata(&scratch.0).unwrap();
        assert_eq!(Ownership::from(&meta).uid, effective_uid());
    }

    #[test]
    fn an_owned_checkout_nobody_else_can_write_is_trusted() {
        let scratch = Scratch::new("checkout-owned");
        let (_, krate) = checkout(&scratch);
        assert_eq!(owned_checkout(&krate, effective_uid()), Ok(()));
    }

    #[test]
    fn a_checkout_of_another_owner_is_refused_at_the_crate_folder() {
        let scratch = Scratch::new("checkout-owner");
        let (_, krate) = checkout(&scratch);
        let refused = owned_checkout(&krate, effective_uid() + 1).unwrap_err();
        assert_eq!(refused.level, CheckoutLevel::Crate);
        assert_eq!(refused.path, krate);
        assert_eq!(refused.reason, CheckoutReason::Untrusted(Untrusted::Owner));
    }

    /// Group or other write on any of the three folders refuses it, and
    /// the refusal names that folder.
    #[test]
    fn a_writable_folder_at_any_level_is_refused_there() {
        let levels = [
            CheckoutLevel::Crate,
            CheckoutLevel::Packages,
            CheckoutLevel::Root,
        ];
        for (depth, level) in levels.into_iter().enumerate() {
            for mode in [0o775, 0o757, 0o777] {
                let scratch = Scratch::new(&format!("checkout-writable-{depth}-{mode:o}"));
                let (_, krate) = checkout(&scratch);
                let folder = krate.ancestors().nth(depth).unwrap().to_path_buf();
                std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).unwrap();
                let refused = owned_checkout(&krate, effective_uid()).unwrap_err();
                assert_eq!(
                    (refused.level, refused.reason, refused.path.as_path()),
                    (
                        level,
                        CheckoutReason::Untrusted(Untrusted::Writable),
                        folder.as_path()
                    ),
                    "{level}, {mode:o}"
                );
                // Restored so the scratch folder can be removed.
                std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
    }

    #[test]
    fn a_symbolic_link_or_a_file_is_no_checkout_folder() {
        let scratch = Scratch::new("checkout-kinds");
        let (root, krate) = checkout(&scratch);
        let linked = root.join("packages/linked");
        std::os::unix::fs::symlink(&krate, &linked).unwrap();
        assert_eq!(
            reason(owned_checkout(&linked, effective_uid())),
            (CheckoutLevel::Crate, CheckoutReason::Symlink)
        );
        let file = root.join("packages/file");
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(
            reason(owned_checkout(&file, effective_uid())),
            (CheckoutLevel::Crate, CheckoutReason::NotAFolder)
        );
        let absent = root.join("packages/absent");
        assert_eq!(
            reason(owned_checkout(&absent, effective_uid())),
            (CheckoutLevel::Crate, CheckoutReason::Unreadable(2))
        );
    }

    #[test]
    fn a_crate_path_must_be_absolute_and_normalized() {
        let scratch = Scratch::new("checkout-paths");
        let (_, krate) = checkout(&scratch);
        let climb = krate.join("../elsewhere");
        let trailing = format!("{}/", krate.display());
        for path in [
            Path::new("packages/hyprnux-settings"),
            Path::new(""),
            climb.as_path(),
            Path::new(&trailing),
        ] {
            assert_eq!(
                reason(owned_checkout(path, effective_uid())),
                (CheckoutLevel::Crate, CheckoutReason::NotNormalized),
                "{}",
                path.display()
            );
        }
    }

    /// `/` as the crate folder (root-owned, `0755`) passes its own level
    /// but has no `packages/` above it.
    #[test]
    fn a_path_too_short_for_a_checkout_is_refused() {
        assert_eq!(
            reason(owned_checkout(Path::new("/"), 0)),
            (CheckoutLevel::Packages, CheckoutReason::Missing)
        );
    }

    #[test]
    fn a_checkout_refusal_names_its_folder_level_and_reason() {
        let refused = CheckoutUntrusted {
            level: CheckoutLevel::Packages,
            path: PathBuf::from("/src/packages"),
            reason: CheckoutReason::Untrusted(Untrusted::Writable),
        };
        assert_eq!(
            refused.to_string(),
            "/src/packages (the packages folder) is writable by its group or by others"
        );
    }
}
