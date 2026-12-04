//! The descriptor primitives every operation is built from: the checked
//! walk from `/`, the directory rules, the one rename, new files, small
//! reads.

use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

use hyprnux_policy::{owned_and_not_writable, GROUP_WRITE, OTHER_WRITE};
use rustix::fs::{AtFlags, Gid, Mode, OFlags, RenameFlags};
use rustix::io::Errno;

use crate::error::{Error, R};
use crate::host::{Host, Meta};

/// Every directory is opened this way: readable (for `getdents`), never
/// through a link, never anything but a directory.
pub const DIR_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

/// Every file read: never through a link, never blocking on a FIFO.
const READ_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK)
    .union(OFlags::NOCTTY)
    .union(OFlags::CLOEXEC);

/// Every file a helper creates: a new name only (`O_EXCL`), never through
/// a link.
const CREATE_FLAGS: OFlags = OFlags::WRONLY
    .union(OFlags::CREATE)
    .union(OFlags::EXCL)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

/// The sticky bit.
const STICKY: u32 = 0o1000;

/// What a directory must be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// hyprnux-policy's rule: root's, no group or other write bit (`/`,
    /// `/etc`, `/var`, `/var/lib`, `/home`, `/var/lib/hyprnux`,
    /// `/etc/pacman.d`, the repositories' folder…).
    Trusted,
    /// Root's, nobody else writes: no other write bit, and a group write
    /// bit only for root's own group (AccountsService's folders are 0775
    /// root:root).
    RootDir,
    /// A sticky folder (`/var/tmp`, `/tmp`, `/dev/shm`, the mail spool):
    /// root's, and sticky whenever its group or others may write.
    Sticky,
    /// A root-only container: hyprnux-policy's rule and mode exactly 0700.
    Container,
}

/// A directory open by descriptor, with what its `fstat` said.
pub struct Opened {
    /// The descriptor (`O_RDONLY|O_DIRECTORY|O_NOFOLLOW`).
    pub fd: OwnedFd,
    /// Its `fstat`, through [`Host::meta`].
    pub meta: Meta,
}

impl Opened {
    /// The descriptor, borrowed.
    pub fn fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
}

/// A name for messages (never trusted, never parsed back).
pub fn show(name: &CStr) -> String {
    String::from_utf8_lossy(name.to_bytes())
        .escape_debug()
        .to_string()
}

/// Whether `meta` is a directory that passes `rule`; the reason otherwise.
pub fn check_dir(host: &impl Host, meta: &Meta, rule: Rule) -> Result<(), String> {
    if !meta.is_dir() {
        return Err("not a directory".into());
    }
    match rule {
        Rule::Trusted => {
            owned_and_not_writable(meta.ownership(), host.root_uid()).map_err(|e| e.to_string())
        }
        Rule::RootDir => {
            if meta.uid != host.root_uid() {
                return Err("not owned by root".into());
            }
            if meta.mode & OTHER_WRITE != 0 {
                return Err("writable by others".into());
            }
            if meta.mode & GROUP_WRITE != 0 && meta.gid != host.root_gid() {
                return Err("writable by a group other than root's".into());
            }
            Ok(())
        }
        Rule::Sticky => {
            if meta.uid != host.root_uid() {
                return Err("not owned by root".into());
            }
            if meta.mode & (GROUP_WRITE | OTHER_WRITE) != 0 && meta.mode & STICKY == 0 {
                return Err("writable by others and not sticky".into());
            }
            Ok(())
        }
        Rule::Container => {
            owned_and_not_writable(meta.ownership(), host.root_uid()).map_err(|e| e.to_string())?;
            if meta.perm() != 0o700 {
                return Err(format!("mode {:o}, not 0700", meta.perm()));
            }
            Ok(())
        }
    }
}

/// `fstat` on `fd`, through [`Host::meta`].
pub fn fstat(host: &impl Host, fd: BorrowedFd<'_>, what: &str) -> R<Meta> {
    rustix::fs::fstat(fd)
        .map(|st| host.meta(&st))
        .map_err(|e| Error::io(format!("fstat {what}"), e))
}

/// `statat(dir, name, AT_SYMLINK_NOFOLLOW)`; `None` when it doesn't exist.
pub fn stat_at(host: &impl Host, dir: BorrowedFd<'_>, name: &CStr) -> R<Option<Meta>> {
    match rustix::fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(st) => Ok(Some(host.meta(&st))),
        Err(Errno::NOENT) => Ok(None),
        Err(e) => Err(Error::io(format!("statat {}", show(name)), e)),
    }
}

/// Opens the walk's start (`/`) and checks it with hyprnux-policy's rule.
pub fn open_root(host: &impl Host) -> R<Opened> {
    let fd = rustix::fs::open(host.root(), DIR_FLAGS, Mode::empty())
        .map_err(|e| Error::io(format!("opening {}", host.root().display()), e))?;
    let meta = fstat(host, fd.as_fd(), "/")?;
    check_dir(host, &meta, Rule::Trusted).map_err(|why| Error::new(format!("/: {why}")))?;
    Ok(Opened { fd, meta })
}

/// Opens the directory `name` in `parent` and checks it against `rule`;
/// `None` when it doesn't exist.
pub fn open_dir_at(
    host: &impl Host,
    parent: BorrowedFd<'_>,
    name: &CStr,
    rule: Rule,
) -> R<Option<Opened>> {
    let fd = match rustix::fs::openat(parent, name, DIR_FLAGS, Mode::empty()) {
        Ok(fd) => fd,
        Err(Errno::NOENT) => return Ok(None),
        Err(e) => return Err(Error::io(format!("opening {}", show(name)), e)),
    };
    let meta = fstat(host, fd.as_fd(), &show(name))?;
    check_dir(host, &meta, rule).map_err(|why| Error::new(format!("{}: {why}", show(name))))?;
    Ok(Some(Opened { fd, meta }))
}

/// Walks from `/` through `path`: every component but the last checked
/// against `mid`, the last against `last`. `None` when a component doesn't
/// exist.
pub fn open_path(host: &impl Host, path: &[&CStr], mid: Rule, last: Rule) -> R<Option<Opened>> {
    let mut here = open_root(host)?;
    for (i, name) in path.iter().enumerate() {
        let rule = if i + 1 == path.len() { last } else { mid };
        match open_dir_at(host, here.fd(), name, rule)? {
            Some(next) => here = next,
            None => return Ok(None),
        }
    }
    Ok(Some(here))
}

/// 32 lowercase hex characters from `getrandom`.
pub fn random_hex() -> R<String> {
    let mut buf = [0u8; 16];
    let mut filled = 0;
    while filled < buf.len() {
        match rustix::rand::getrandom(&mut buf[filled..], rustix::rand::GetRandomFlags::empty()) {
            Ok(n) => filled += n,
            Err(Errno::INTR) => {}
            Err(e) => return Err(Error::io("getrandom", e)),
        }
    }
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}

/// A text without NUL as a C string.
pub fn cstring(text: &str) -> CString {
    // Every caller passes a validated name or a fixed one: no NUL.
    CString::new(text).unwrap_or_default()
}

/// The one rename: `renameat2(…, RENAME_NOREPLACE)`, never over anything.
pub fn rename_noreplace(
    from_dir: BorrowedFd<'_>,
    from: &CStr,
    to_dir: BorrowedFd<'_>,
    to: &CStr,
) -> rustix::io::Result<()> {
    rustix::fs::renameat_with(from_dir, from, to_dir, to, RenameFlags::NOREPLACE)
}

/// Creates the new file `name` in `dir` (`O_CREAT|O_EXCL|O_NOFOLLOW`,
/// made 0600), gives it `group` when set, sets exactly `perm`, writes
/// `bytes` and syncs it. An existing name, link included, is refused. A
/// failure after the create leaves the file (see [`write_own`]).
pub fn write_new(
    dir: BorrowedFd<'_>,
    name: &CStr,
    perm: u32,
    group: Option<u32>,
    bytes: &[u8],
) -> R<()> {
    let fd = create_new(dir, name)?;
    fill_new(fd, name, perm, group, bytes)
}

/// [`write_new`], removing the file again when filling it fails after
/// this call created it. When the create step itself fails (the name is
/// taken: `O_EXCL`), nothing was made and the name is never removed: a
/// file someone else put there stays as it is.
pub fn write_own(
    dir: BorrowedFd<'_>,
    name: &CStr,
    perm: u32,
    group: Option<u32>,
    bytes: &[u8],
) -> R<()> {
    let fd = create_new(dir, name)?;
    fill_new(fd, name, perm, group, bytes).inspect_err(|_| {
        let _ = unlink_file(dir, name);
    })
}

/// [`write_new`]'s first step: creates the new file `name` in `dir`
/// (`O_CREAT|O_EXCL|O_NOFOLLOW`, made 0600). An existing name, link
/// included, is refused, so a failure here never made a file.
///
/// `write_new` is split in two so a caller knows, by which step failed,
/// whether the name is its own to remove ([`write_own`]).
pub fn create_new(dir: BorrowedFd<'_>, name: &CStr) -> R<OwnedFd> {
    rustix::fs::openat(dir, name, CREATE_FLAGS, Mode::from_raw_mode(0o600))
        .map_err(|e| Error::io(format!("creating {}", show(name)), e))
}

/// [`write_new`]'s second step, on the file `fd` [`create_new`] made as
/// `name`: gives it `group` when set, sets exactly `perm`, writes `bytes`
/// and syncs it.
pub fn fill_new(fd: OwnedFd, name: &CStr, perm: u32, group: Option<u32>, bytes: &[u8]) -> R<()> {
    let what = show(name);
    if let Some(gid) = group {
        rustix::fs::fchown(&fd, None, Some(Gid::from_raw(gid)))
            .map_err(|e| Error::io(format!("chown {what}"), e))?;
    }
    rustix::fs::fchmod(&fd, Mode::from_raw_mode(perm))
        .map_err(|e| Error::io(format!("chmod {what}"), e))?;
    let mut file = File::from(fd);
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|e| Error::new(format!("writing {what}: {e}")))
}

/// Reads the regular file `name` in `dir`: never through a link, owned by
/// root, mode exactly `perm` when given (else hyprnux-policy's rule), at
/// most `max` bytes. `None` when it doesn't exist.
pub fn read_file(
    host: &impl Host,
    dir: BorrowedFd<'_>,
    name: &CStr,
    perm: Option<u32>,
    max: u64,
) -> R<Option<Vec<u8>>> {
    let what = show(name);
    let fd = match rustix::fs::openat(dir, name, READ_FLAGS, Mode::empty()) {
        Ok(fd) => fd,
        Err(Errno::NOENT) => return Ok(None),
        Err(e) => return Err(Error::io(format!("opening {what}"), e)),
    };
    let meta = fstat(host, fd.as_fd(), &what)?;
    if !meta.is_file() {
        return Err(Error::new(format!("{what}: not a regular file")));
    }
    match perm {
        Some(perm) if meta.uid != host.root_uid() || meta.perm() != perm => {
            return Err(Error::new(format!("{what}: not root's with mode {perm:o}")));
        }
        Some(_) => {}
        None => owned_and_not_writable(meta.ownership(), host.root_uid())
            .map_err(|e| Error::new(format!("{what}: {e}")))?,
    }
    let mut buf = Vec::new();
    File::from(fd)
        .take(max + 1)
        .read_to_end(&mut buf)
        .map_err(|e| Error::new(format!("reading {what}: {e}")))?;
    if buf.len() as u64 > max {
        return Err(Error::new(format!("{what}: over {max} bytes")));
    }
    Ok(Some(buf))
}

/// Opens a regular file to read it, for a copy: never through a link.
pub fn open_regular(host: &impl Host, dir: BorrowedFd<'_>, name: &CStr) -> R<(OwnedFd, Meta)> {
    let fd = rustix::fs::openat(dir, name, READ_FLAGS, Mode::empty())
        .map_err(|e| Error::io(format!("opening {}", show(name)), e))?;
    let meta = fstat(host, fd.as_fd(), &show(name))?;
    if !meta.is_file() {
        return Err(Error::new(format!("{}: not a regular file", show(name))));
    }
    Ok((fd, meta))
}

/// Copies the regular file `from` in `from_dir` (never through a link)
/// into the new file `to` in `to_dir` (`O_CREAT|O_EXCL|O_NOFOLLOW`, never
/// over anything), by descriptor: `owner` (uid, gid) through
/// [`Host::fchown`] when given, then exactly `perm` when given (else the
/// new file's 0600), then synced. Returns the source's and the copy's
/// [`Meta`]; the source stays where it is. A failure after the copy was
/// created removes it only if `to` still names that very file (device and
/// inode): whatever someone else put under that name stays.
pub fn copy_file(
    host: &impl Host,
    from_dir: BorrowedFd<'_>,
    from: &CStr,
    to_dir: BorrowedFd<'_>,
    to: &CStr,
    owner: Option<(u32, u32)>,
    perm: Option<u32>,
) -> R<(Meta, Meta)> {
    let (src, source) = open_regular(host, from_dir, from)?;
    let what = show(to);
    let mut out = File::from(create_new(to_dir, to)?);
    let result = (|| -> R<Meta> {
        std::io::copy(&mut File::from(src), &mut out)
            .map_err(|e| Error::new(format!("copying into {what}: {e}")))?;
        if let Some((uid, gid)) = owner {
            host.fchown(out.as_fd(), Some(uid), Some(gid))
                .map_err(|e| Error::io(format!("chown {what}"), e))?;
        }
        if let Some(perm) = perm {
            rustix::fs::fchmod(&out, Mode::from_raw_mode(perm))
                .map_err(|e| Error::io(format!("chmod {what}"), e))?;
        }
        out.sync_all()
            .map_err(|e| Error::new(format!("syncing {what}: {e}")))?;
        fstat(host, out.as_fd(), &what)
    })();
    if result.is_err() {
        if let (Ok(mine), Ok(Some(now))) =
            (fstat(host, out.as_fd(), &what), stat_at(host, to_dir, to))
        {
            if mine.same(&now) {
                let _ = unlink_file(to_dir, to);
            }
        }
    }
    result.map(|copy| (source, copy))
}

/// Removes the file `name` from `dir`; absent is fine.
pub fn unlink_file(dir: BorrowedFd<'_>, name: &CStr) -> R<()> {
    match rustix::fs::unlinkat(dir, name, AtFlags::empty()) {
        Ok(()) | Err(Errno::NOENT) => Ok(()),
        Err(e) => Err(Error::io(format!("removing {}", show(name)), e)),
    }
}

/// The names in the directory `dir` (`.` and `..` left out), at most
/// `max` (more is an error).
pub fn list(dir: BorrowedFd<'_>, max: usize) -> R<Vec<CString>> {
    let mut stream =
        rustix::fs::Dir::read_from(dir).map_err(|e| Error::io("reading a folder", e))?;
    let mut names = Vec::new();
    while let Some(entry) = stream.read() {
        let entry = entry.map_err(|e| Error::io("reading a folder", e))?;
        let name = entry.file_name();
        if name == c"." || name == c".." {
            continue;
        }
        if names.len() == max {
            return Err(Error::new(format!("over {max} entries")));
        }
        names.push(name.to_owned());
    }
    Ok(names)
}
