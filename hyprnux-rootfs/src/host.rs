//! Who root is and where `/` is, as the helper's context says, and what an
//! `fstat` says about a file.

use std::os::fd::BorrowedFd;
use std::path::Path;

use hyprnux_policy::Ownership;
use rustix::fs::{FileType, Gid, Stat, Uid};

/// Who root is and where `/` is: the helper's context. In a normal build
/// root is uid and gid 0 and the walk starts at `/`; a helper's test
/// constructor (under its own `cfg(test)` only) stands its fixture folder
/// and the test's uid and gid in for them.
pub trait Host {
    /// The directory every walk starts from: `/`.
    fn root(&self) -> &Path;

    /// The uid every trusted directory, container and root file must have:
    /// 0.
    fn root_uid(&self) -> u32;

    /// The group that may also write a [`crate::Rule::RootDir`] folder
    /// (AccountsService's are 0775 root:root): 0.
    fn root_gid(&self) -> u32;

    /// What `st` says. A helper's tests override it to stand other owners
    /// or devices in; outside them it is [`Meta::from_stat`].
    fn meta(&self, st: &Stat) -> Meta {
        Meta::from_stat(st)
    }

    /// `fchown(fd, uid, gid)` (`None`: unchanged). A helper's tests
    /// override it to stand other owners in; outside them it is the
    /// system call.
    fn fchown(
        &self,
        fd: BorrowedFd<'_>,
        uid: Option<u32>,
        gid: Option<u32>,
    ) -> rustix::io::Result<()> {
        rustix::fs::fchown(fd, uid.map(Uid::from_raw), gid.map(Gid::from_raw))
    }
}

/// What an `fstat`/`statat` says about a file, through the helper's
/// [`Host::meta`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Meta {
    /// `st_dev`.
    pub dev: u64,
    /// `st_ino`.
    pub ino: u64,
    /// `st_uid`.
    pub uid: u32,
    /// `st_gid`.
    pub gid: u32,
    /// `st_mode` (type and permission bits).
    pub mode: u32,
    /// `st_blocks` (512-byte units).
    pub blocks: u64,
}

impl Meta {
    /// What `st` says, as the kernel said it.
    #[allow(clippy::unnecessary_cast)]
    pub fn from_stat(st: &Stat) -> Self {
        Meta {
            dev: st.st_dev as u64,
            ino: st.st_ino as u64,
            uid: st.st_uid,
            gid: st.st_gid,
            mode: st.st_mode as u32,
            blocks: st.st_blocks.max(0) as u64,
        }
    }

    /// The file type.
    pub fn file_type(&self) -> FileType {
        FileType::from_raw_mode(self.mode)
    }

    /// A directory (never a link to one).
    pub fn is_dir(&self) -> bool {
        self.file_type() == FileType::Directory
    }

    /// A regular file (never a link to one).
    pub fn is_file(&self) -> bool {
        self.file_type() == FileType::RegularFile
    }

    /// The permission bits, setuid/setgid/sticky included.
    pub fn perm(&self) -> u32 {
        self.mode & 0o7777
    }

    /// The same file: device and inode.
    pub fn same(&self, other: &Meta) -> bool {
        self.dev == other.dev && self.ino == other.ino
    }

    /// What hyprnux-policy's rule judges.
    pub fn ownership(&self) -> Ownership {
        Ownership {
            uid: self.uid,
            mode: self.mode,
        }
    }
}
