//! Test helpers, behind the `test-support` feature: a crate turns it on in
//! its dev-dependencies only, never in a build that ships. [`ScratchDir`]
//! is every test's own folder; the rest is writes for tests that watch
//! files with inotify ([`crate::file_watch`] or their own).
//!
//! A file's `IN_CLOSE_WRITE` comes when its last open reference closes,
//! and a child process another test thread spawns meanwhile holds one
//! until it execs. Written with plain `std::fs::write`, a watch test could
//! get the event late: after renaming the file into a watched folder (one
//! more wake, under the new name), or after asserting nothing more wakes.
//! [`write_closed`] returns only once the event is queued.
//!
//! [`wait_readable`] is the one wait such a test needs: on an inotify
//! descriptor, until an event is queued, bounded only so a test that
//! never gets it fails instead of hanging.

use std::os::fd::{AsFd, BorrowedFd};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use inotify::{EventMask, Inotify, WatchMask};

use crate::file_watch::poll_readable;

/// The one lock this crate's tests hold while they set an environment
/// variable or read a path built from one. The environment belongs to the
/// whole process, and `cargo test` runs tests on threads side by side: one
/// test's `XDG_CONFIG_HOME` would otherwise show up in another's paths.
/// Poison-tolerant, so a test that panicked holding it never blocks the
/// rest.
#[cfg(test)]
pub(crate) fn env_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// How long a write may take to close before the test fails.
const CLOSE_DEADLINE: Duration = Duration::from_secs(60);

/// Writes `bytes` to `path` and returns only once the kernel has queued
/// that write's `IN_CLOSE_WRITE` on `path`'s folder: no close event of this
/// write can come later. A bounded wait on the event itself, never a
/// sleep. Panics when the write fails or never closes.
pub fn write_closed(path: &Path, bytes: impl AsRef<[u8]>) {
    let folder = path.parent().expect("a file in a folder");
    let name = path.file_name().expect("a file name");
    let mut inotify = Inotify::init().expect("an inotify instance");
    inotify
        .watches()
        .add(folder, WatchMask::CLOSE_WRITE)
        .expect("the folder can be watched");
    std::fs::write(path, bytes).expect("the file is written");
    let deadline = Instant::now() + CLOSE_DEADLINE;
    let mut buffer = [0u8; 4096];
    loop {
        match inotify.read_events(&mut buffer) {
            Ok(mut events) => {
                if events.any(|event| {
                    event.mask.contains(EventMask::CLOSE_WRITE) && event.name == Some(name)
                }) {
                    return;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(error) => panic!("reading the close event: {error}"),
        }
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "{} never closed", path.display());
        wait_readable(inotify.as_fd(), left);
    }
}

/// Blocks until `fd` (an inotify instance, or anything `poll(2)` takes) is
/// readable or `left` has passed, whichever comes first; `true` when it is
/// readable. A test checks what is queued either way: the bound is only
/// there to fail it, never a wait for something to settle.
pub fn wait_readable(fd: BorrowedFd<'_>, left: Duration) -> bool {
    poll_readable(fd, Some(left)).expect("the descriptor can be polled")
}

/// An atomic save: `bytes` to `.<name>.tmp` next to `path` with
/// [`write_closed`], then renamed onto `path`. The rename is the save's one
/// event under `path`'s name.
pub fn write_atomically(path: &Path, bytes: impl AsRef<[u8]>) {
    let name = path.file_name().expect("a file name").to_string_lossy();
    let tmp = path.with_file_name(format!(".{name}.tmp"));
    write_closed(&tmp, bytes);
    std::fs::rename(&tmp, path).expect("the save is renamed onto the file");
}
/// A fresh, empty folder for one test, removed with everything in it when
/// dropped. Never the system temp folder, and never a path of the
/// checkout's own tooling: under `$XDG_RUNTIME_DIR/hyprnux-tests` (the
/// user's own folder, and short wherever the checkout sits, so a socket in
/// it fits `sun_path`), else under `target/test-scratch` of the crate the
/// test runs in (its sources' own `target/`, even with `CARGO_TARGET_DIR`
/// elsewhere; git ignores it), else, where neither can be written (a
/// package's `check()` on a read-only tree), under the system's
/// temporary folder. The base is read once per process, at the
/// first [`ScratchDir::new`], so a test that later changes
/// `XDG_RUNTIME_DIR` can't move it. That shared base goes too once the
/// last folder in it does.
///
/// A test may leave a folder inside read-only (`0o555`) or closed
/// (`0o000`): its entries can't be unlinked, or listed, as they are. The
/// drop first gives the owner back read, write and search on every folder
/// in the tree, then removes it. It never follows a symbolic link, so a
/// link to a folder outside is removed as a link and its target keeps its
/// mode, and it changes nothing that isn't a folder inside the scratch
/// folder itself.
#[derive(Debug)]
pub struct ScratchDir {
    path: PathBuf,
    /// Whether dropping also removes the base once it's empty: only the
    /// shared default one, never a caller's ([`Self::under`]).
    tidy_base: bool,
}

impl ScratchDir {
    /// A new folder named after `label`, unique to this process and call.
    pub fn new(label: &str) -> Self {
        static BASE: OnceLock<PathBuf> = OnceLock::new();
        Self::make(BASE.get_or_init(scratch_base), label, true)
    }

    /// [`Self::new`] under `base` instead (created if missing, and kept).
    pub fn under(base: &Path, label: &str) -> Self {
        Self::make(base, label, false)
    }

    fn make(base: &Path, label: &str, tidy_base: bool) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = base.join(format!(
            "{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&path);
        // Another test's drop can remove the shared base between its
        // creation and this folder's: made again once.
        if let Err(error) = std::fs::create_dir_all(&path) {
            assert_eq!(error.kind(), std::io::ErrorKind::NotFound, "{error}");
            std::fs::create_dir_all(&path).expect("the scratch folder is created");
        }
        Self { path, tidy_base }
    }

    /// The folder: absolute.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        open_up(&self.path);
        let _ = std::fs::remove_dir_all(&self.path);
        if self.tidy_base {
            // Fails while another test still has a folder there.
            if let Some(base) = self.path.parent() {
                let _ = std::fs::remove_dir(base);
            }
        }
    }
}

/// Gives the owner read, write and search on `root` and on every folder
/// inside it, so `remove_dir_all` can list and unlink what a test left
/// read-only or closed. A folder's own mode is changed before its entries
/// are listed (a closed one can't be listed otherwise), and only ever
/// widened: the owner's three bits are added to what it has. Nothing but a
/// folder is touched: a symbolic link is neither followed nor changed (its
/// target stays as it is, inside or outside `root`), and a folder on
/// another file system, a mount point, is left alone like everything below
/// it. A walk with a list of folders still to open, never a recursion.
/// Best effort: an error just leaves that folder as it was, and the
/// removal that follows reports nothing either.
fn open_up(root: &Path) {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let Ok(top) = std::fs::symlink_metadata(root) else {
        return;
    };
    let device = top.dev();
    let mut pending = vec![root.to_path_buf()];
    while let Some(folder) = pending.pop() {
        // Read again here, not taken from the parent's listing: what is
        // opened up is what is a folder now. `symlink_metadata` is the
        // folder's own, never a link's target.
        let Ok(meta) = std::fs::symlink_metadata(&folder) else {
            continue;
        };
        if !meta.is_dir() || meta.dev() != device {
            continue;
        }
        let mode = meta.permissions().mode() & 0o7777;
        if mode & 0o700 != 0o700 {
            let _ =
                std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode | 0o700));
        }
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        // Stops at the first entry that can't be read; `file_type` is the
        // entry's own, a link is never a folder here.
        for entry in entries.map_while(Result::ok) {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                pending.push(entry.path());
            }
        }
    }
}

/// Where [`ScratchDir::new`] makes its folders, read once — see
/// [`ScratchDir`].
fn scratch_base() -> PathBuf {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute() && dir.is_dir())
        .map(|runtime| runtime.join("hyprnux-tests"));
    // Cargo runs a test in its crate's own folder.
    let local = std::env::current_dir()
        .expect("the test's folder")
        .join("target/test-scratch");
    let temp = std::env::temp_dir().join("hyprnux-tests");
    runtime
        .into_iter()
        .chain([local])
        .find(|base| writable(base))
        .unwrap_or(temp)
}

/// Whether a folder can be made in `base` (made too, if missing): present
/// is not enough on a read-only tree.
fn writable(base: &Path) -> bool {
    let probe = base.join(format!(".probe-{}", std::process::id()));
    let made = std::fs::create_dir_all(&probe).is_ok();
    let _ = std::fs::remove_dir(&probe);
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two folders of the same label never collide, each exists empty,
    /// and dropping one removes it with its contents.
    #[test]
    fn scratch_dirs_are_fresh_and_go_away_when_dropped() {
        let (a, b) = (ScratchDir::new("scratch"), ScratchDir::new("scratch"));
        assert_ne!(a.path(), b.path());
        assert!(a.path().is_absolute());
        assert_eq!(std::fs::read_dir(a.path()).unwrap().count(), 0);
        std::fs::write(a.path().join("file"), "x").unwrap();
        let gone = a.path().to_path_buf();
        drop(a);
        assert!(!gone.exists());
        assert!(b.path().is_dir());
    }

    /// `under` puts the folder in the given base, made if missing.
    #[test]
    fn a_scratch_dir_under_a_base_is_made_there() {
        let base = ScratchDir::new("base");
        let inner = ScratchDir::under(&base.path().join("nested"), "inner");
        assert!(inner.path().starts_with(base.path().join("nested")));
        assert!(inner.path().is_dir());
    }

    /// Sets `path`'s permission bits.
    fn set_mode(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    /// `path`'s own permission bits, a link's not its target's.
    fn mode_of(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::symlink_metadata(path)
            .unwrap()
            .permissions()
            .mode()
            & 0o7777
    }

    /// A scratch folder with a file at every level of three nested folders,
    /// each folder (the scratch folder itself too) set to `mode`, deepest
    /// first: a closed folder can't be entered to change what is in it.
    /// Dropped, it leaves nothing behind.
    fn drop_a_tree_locked_at(mode: u32) {
        let scratch = ScratchDir::new("locked");
        let gone = scratch.path().to_path_buf();
        let folders = [
            gone.join("top"),
            gone.join("top/inner"),
            gone.join("top/inner/deeper"),
        ];
        for folder in &folders {
            std::fs::create_dir(folder).unwrap();
            std::fs::write(folder.join("file"), "x").unwrap();
        }
        for folder in folders.iter().rev() {
            set_mode(folder, mode);
        }
        set_mode(&gone, mode);
        // Only the scratch folder can still be looked at from outside.
        assert_eq!(mode_of(&gone), mode);
        drop(scratch);
        assert!(!gone.exists(), "{} was left behind", gone.display());
    }

    /// Folders a test made read-only: their files can't be unlinked as
    /// they are, yet the drop removes the whole tree.
    #[test]
    fn a_tree_with_read_only_folders_is_removed_when_dropped() {
        drop_a_tree_locked_at(0o555);
    }

    /// Folders a test closed altogether: they can't even be listed as
    /// they are, yet the drop removes the whole tree.
    #[test]
    fn a_tree_with_closed_folders_is_removed_when_dropped() {
        drop_a_tree_locked_at(0o000);
    }

    /// A link inside the scratch folder to a folder outside it: removed as
    /// a link, and the folder it points at keeps its mode and its files
    /// (the drop never follows it, never changes it).
    #[test]
    fn a_link_to_a_folder_outside_is_removed_without_touching_its_target() {
        use std::os::unix::fs::symlink;

        let outside = ScratchDir::new("outside");
        let read_only = outside.path().join("read-only");
        let closed = outside.path().join("closed");
        for folder in [&read_only, &closed] {
            std::fs::create_dir(folder).unwrap();
            std::fs::write(folder.join("file"), "x").unwrap();
        }
        set_mode(&read_only, 0o555);
        set_mode(&closed, 0o000);
        set_mode(outside.path(), 0o555);

        let scratch = ScratchDir::new("linked");
        let gone = scratch.path().to_path_buf();
        symlink(&read_only, gone.join("to-read-only")).unwrap();
        symlink(&closed, gone.join("to-closed")).unwrap();
        // A link in a folder of its own, under a read-only one: the same.
        std::fs::create_dir(gone.join("nested")).unwrap();
        symlink(outside.path(), gone.join("nested/to-outside")).unwrap();
        set_mode(&gone.join("nested"), 0o555);
        drop(scratch);

        assert!(!gone.exists(), "{} was left behind", gone.display());
        assert_eq!(mode_of(&read_only), 0o555);
        assert_eq!(mode_of(&closed), 0o000);
        assert_eq!(mode_of(outside.path()), 0o555);
        // Opened again by hand, so the files can be checked and the
        // outside folder's own drop is a plain removal.
        set_mode(&closed, 0o700);
        set_mode(&read_only, 0o755);
        set_mode(outside.path(), 0o755);
        assert!(read_only.join("file").is_file());
        assert!(closed.join("file").is_file());
    }
}
