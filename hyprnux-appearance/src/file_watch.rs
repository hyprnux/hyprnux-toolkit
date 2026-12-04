//! One inotify instance following a set of files whose folders may not
//! exist yet. Each file's watch sits on the deepest folder that does exist
//! and moves down as the missing folders appear; it never creates any.
//! Only the file's own name (or the next folder toward it) counts, never
//! an open or a read, and there is no timer: a reader blocks on the
//! descriptor ([`TargetsWatch`] is [`AsFd`]) and calls
//! [`TargetsWatch::drain`] when it is readable, or calls
//! [`TargetsWatch::wait`], which does both.
//!
//! Reading a watched file must never wake the watch: a reload re-reads
//! every file, and an open counted as a change looped forever.
//!
//! A followed folder ([`TargetsWatch::with_folders`]) is the same, one
//! level down: once it exists its watch sits on the folder itself, and a
//! change of any entry in it counts (not of its subfolders' entries: a
//! caller walking a tree lists each folder).
//!
//! A watched folder's parent is watched too, for that folder's own entry
//! only: a folder removed while a process still holds it (a shell sitting
//! in it, a file open in it) reports its `IN_DELETE_SELF` only once that
//! process lets go, but its parent reports the removal at once, and so a
//! folder made again under the same name is followed straight away. A
//! parent that moves (the folder moving with it) is caught the same way.
//! A parent that can't be watched leaves only the folder's own events.
//! The cost is deliberate: an entry made, removed or renamed in the parent
//! (an atomic save straight into `~/.config`) wakes the reader once, and
//! the name filter drops it with no reload.
//!
//! A file whose folder can't be watched (no permission, the user's inotify
//! watch limit) is logged once and tried again at every drain; the other
//! files stay watched.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};
use std::path::PathBuf;
use std::time::Duration;

use inotify::{EventMask, Inotify, WatchDescriptor, WatchMask};

/// How long a burst of changes may go quiet before it counts as over: a
/// save that touches several files reloads once. Only waited after a
/// change, never on an interval.
pub const COALESCE: Duration = Duration::from_millis(40);

/// The most quiet-gap waits one burst can chain, so a file rewritten
/// without pause still reloads about once a second.
const MAX_BURST_ROUNDS: usize = 25;

/// What counts on a watched folder: content or presence changes, never
/// `IN_OPEN`, `IN_ACCESS` or `IN_CLOSE_NOWRITE`, plus the folder itself
/// going away.
const WATCH_MASK: WatchMask = WatchMask::CLOSE_WRITE
    .union(WatchMask::MOVED_TO)
    .union(WatchMask::MOVED_FROM)
    .union(WatchMask::CREATE)
    .union(WatchMask::DELETE)
    .union(WatchMask::DELETE_SELF)
    .union(WatchMask::MOVE_SELF);

/// What counts on a watched folder's parent: an entry made, removed or
/// renamed (the folder replaced or gone), never a write in place (most of
/// what happens in `~`), plus the parent itself going away. Added with
/// `IN_MASK_ADD`, so a parent that is another file's folder keeps
/// [`WATCH_MASK`].
const PARENT_MASK: WatchMask = WatchMask::MOVED_TO
    .union(WatchMask::MOVED_FROM)
    .union(WatchMask::CREATE)
    .union(WatchMask::DELETE)
    .union(WatchMask::DELETE_SELF)
    .union(WatchMask::MOVE_SELF);

const CHANGES: EventMask = EventMask::CLOSE_WRITE
    .union(EventMask::MOVED_TO)
    .union(EventMask::MOVED_FROM)
    .union(EventMask::CREATE)
    .union(EventMask::DELETE);

const WATCH_GONE: EventMask = EventMask::DELETE_SELF
    .union(EventMask::MOVE_SELF)
    .union(EventMask::IGNORED);

/// One followed file or folder: the folder its watch sits on, and that
/// watch.
struct Target {
    path: PathBuf,
    /// A followed folder: watched itself once it exists, every entry of it
    /// counting.
    folder: bool,
    watched: PathBuf,
    wd: Option<WatchDescriptor>,
    /// The watch on `watched`'s parent (none for `/`, or when the parent
    /// can't be watched), reporting `watched` removed or replaced.
    parent_wd: Option<WatchDescriptor>,
    /// The parent watch was tried for the current `watched`.
    parent_armed: bool,
    /// Its last watch failed (no permission, the user's watch limit):
    /// tried again at every drain, logged once.
    failing: bool,
}

impl Target {
    /// The deepest existing folder above the file (for a followed
    /// folder, the folder itself once it exists).
    fn deepest_folder(&self) -> PathBuf {
        let mut folder = if self.folder {
            Some(self.path.as_path())
        } else {
            self.path.parent()
        };
        while let Some(candidate) = folder {
            if candidate.is_dir() {
                return candidate.to_path_buf();
            }
            folder = candidate.parent();
        }
        PathBuf::from("/")
    }

    /// A followed folder watched itself: every entry of it counts. Said
    /// outright, never read off [`next_name`](Self::next_name) being
    /// `None`, which a path that doesn't sit under its watched folder
    /// gives too.
    fn counts_every_entry(&self) -> bool {
        self.folder && self.watched == self.path
    }

    /// The name, under the watched folder, of the entry that leads to the
    /// file (the file itself, or the next folder down).
    fn next_name(&self) -> Option<OsString> {
        self.path
            .strip_prefix(&self.watched)
            .ok()?
            .components()
            .next()
            .map(|part| part.as_os_str().to_owned())
    }
}

/// Follows every file (and folder) of a set with one inotify instance.
/// Files in the same folder share that folder's watch.
pub struct TargetsWatch {
    inotify: Inotify,
    buffer: Vec<u8>,
    targets: Vec<Target>,
}

impl TargetsWatch {
    pub fn new(targets: Vec<PathBuf>) -> io::Result<Self> {
        Self::with_folders(targets, Vec::new())
    }

    /// Follows `files` like [`new`](Self::new), and the content of each of
    /// `folders`: a change of any entry directly in it (a file written,
    /// added, removed or renamed in or out, a subfolder made or removed),
    /// or of the folder itself (it appears, goes or is replaced).
    pub fn with_folders(files: Vec<PathBuf>, folders: Vec<PathBuf>) -> io::Result<Self> {
        let target = |path, folder| Target {
            path,
            folder,
            watched: PathBuf::new(),
            wd: None,
            parent_wd: None,
            parent_armed: false,
            failing: false,
        };
        let mut watch = Self {
            inotify: Inotify::init()?,
            buffer: vec![0; 4096],
            targets: files
                .into_iter()
                .map(|path| target(path, false))
                .chain(folders.into_iter().map(|path| target(path, true)))
                .collect(),
        };
        for index in 0..watch.targets.len() {
            watch.rearm(index);
        }
        Ok(watch)
    }

    /// [`arm`](Self::arm), keeping a failure to this one file: the others
    /// stay watched, and this one is tried again at the next drain.
    fn rearm(&mut self, index: usize) {
        let result = self.arm(index);
        let target = &mut self.targets[index];
        match result {
            Ok(()) => target.failing = false,
            Err(error) => {
                if !target.failing {
                    eprintln!(
                        "hyprnux-appearance: can't watch {} yet: {error}",
                        target.path.display()
                    );
                }
                target.failing = true;
            }
        }
    }

    /// Puts target `index`'s watch on the deepest existing folder above it,
    /// and its parent watch above that.
    fn arm(&mut self, index: usize) -> io::Result<()> {
        loop {
            let folder = self.targets[index].deepest_folder();
            let target = &self.targets[index];
            if target.wd.is_some() && folder == target.watched {
                if target.parent_armed {
                    return Ok(());
                }
                // Then look once more: a folder removed before its parent
                // was watched raised no event there.
                self.arm_parent(index);
                continue;
            }
            match self.inotify.watches().add(&folder, WATCH_MASK) {
                Ok(wd) => {
                    let target = &mut self.targets[index];
                    target.watched = folder;
                    target.parent_armed = false;
                    let old = target.wd.replace(wd);
                    let old_parent = target.parent_wd.take();
                    for old in [old, old_parent].into_iter().flatten() {
                        self.release(old);
                    }
                }
                // Gone between the check and the watch: look again.
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            // Loop once more: a folder created between the lookup and the
            // watch raised no event, so the deepest one is checked again.
        }
    }

    /// Puts target `index`'s parent watch on its watched folder's parent.
    /// A parent that can't be watched leaves none: the folder's own events
    /// still come, only later when it is removed while held.
    fn arm_parent(&mut self, index: usize) {
        let wd = self.targets[index].watched.parent().and_then(|parent| {
            self.inotify
                .watches()
                .add(parent, PARENT_MASK | WatchMask::MASK_ADD)
                .ok()
        });
        let target = &mut self.targets[index];
        target.parent_armed = true;
        if let Some(old) = std::mem::replace(&mut target.parent_wd, wd) {
            self.release(old);
        }
    }

    /// Removes `wd` unless a file still sits on it (as its folder or that
    /// folder's parent). A watch the kernel already dropped fails to go,
    /// harmlessly.
    fn release(&mut self, wd: WatchDescriptor) {
        let held = self
            .targets
            .iter()
            .any(|t| t.wd.as_ref() == Some(&wd) || t.parent_wd.as_ref() == Some(&wd));
        if !held {
            let _ = self.inotify.watches().remove(wd);
        }
    }

    /// Reads what is queued, without waiting. `true` when a file may have
    /// changed (it, a folder above it, or its watch).
    pub fn drain(&mut self) -> io::Result<bool> {
        let next: Vec<Option<OsString>> = self.targets.iter().map(Target::next_name).collect();
        let folder_names: Vec<Option<OsString>> = self
            .targets
            .iter()
            .map(|t| t.watched.file_name().map(OsStr::to_owned))
            .collect();
        let mut changed = vec![false; self.targets.len()];
        // Targets whose watched folder (or its parent) went or was
        // replaced: both their watches are put again from scratch.
        let mut stale = vec![false; self.targets.len()];
        let mut gone: Vec<WatchDescriptor> = Vec::new();
        let mut overflow = false;
        loop {
            let events = match self.inotify.read_events(&mut self.buffer) {
                Ok(events) => events,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            let mut any = false;
            for event in events {
                any = true;
                // Dropped events: anything may have changed.
                if event.mask.contains(EventMask::Q_OVERFLOW) {
                    overflow = true;
                    continue;
                }
                let lost = event.mask.intersects(WATCH_GONE);
                if lost && !gone.contains(&event.wd) {
                    gone.push(event.wd.clone());
                }
                // The tail of a watch no file holds any more (its removal
                // reports `IGNORED`) matches nothing here.
                for (index, target) in self.targets.iter().enumerate() {
                    if target.wd.as_ref() == Some(&event.wd) {
                        changed[index] |= lost
                            || (target.counts_every_entry()
                                && is_entry_change(event.mask, event.name))
                            || is_relevant(event.mask, event.name, next[index].as_deref());
                    }
                    if target.parent_wd.as_ref() == Some(&event.wd) {
                        stale[index] |=
                            is_relevant(event.mask, event.name, folder_names[index].as_deref());
                    }
                }
            }
            if !any {
                break;
            }
        }
        // A watch gone (a folder or a parent moved or deleted) leaves every
        // target on it stale; after dropped events, anything may be.
        for (index, target) in self.targets.iter().enumerate() {
            stale[index] |= overflow
                || gone.iter().any(|wd| {
                    target.wd.as_ref() == Some(wd) || target.parent_wd.as_ref() == Some(wd)
                });
        }
        let mut released = Vec::new();
        for (index, target) in self.targets.iter_mut().enumerate() {
            if stale[index] {
                changed[index] = true;
                target.parent_armed = false;
                released.extend(target.wd.take());
                released.extend(target.parent_wd.take());
            }
        }
        // A moved folder keeps its watch, and one removed while held keeps
        // it until let go: drop them.
        for wd in released {
            self.release(wd);
        }
        for (index, flag) in changed.iter().enumerate() {
            if *flag || self.targets[index].failing {
                self.rearm(index);
            }
        }
        Ok(changed.contains(&true))
    }

    /// Waits until a file may have changed, then for the burst to settle
    /// (see [`settle`](Self::settle)). Blocks the calling thread.
    pub fn wait(&mut self, gap: Duration) -> io::Result<()> {
        while !self.drain()? {
            poll_readable(self.as_fd(), None)?;
        }
        self.settle(gap)
    }

    /// After a change: keeps reading while more changes follow within
    /// `gap` of each other, so a burst ends in one reload. Returns at the
    /// first quiet gap (or a wake that changed nothing, or after about a
    /// second of uninterrupted changes). Blocks the calling thread.
    pub fn settle(&mut self, gap: Duration) -> io::Result<()> {
        for _ in 0..MAX_BURST_ROUNDS {
            if !poll_readable(self.as_fd(), Some(gap))? || !self.drain()? {
                break;
            }
        }
        Ok(())
    }
}

impl AsFd for TargetsWatch {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.inotify.as_fd()
    }
}

/// Whether an event on the watched folder concerns the file behind `next`.
fn is_relevant(mask: EventMask, name: Option<&OsStr>, next: Option<&OsStr>) -> bool {
    is_entry_change(mask, name) && name == next
}

/// Whether an event is a change of some named entry of the watched folder.
fn is_entry_change(mask: EventMask, name: Option<&OsStr>) -> bool {
    mask.intersects(CHANGES) && name.is_some()
}

/// Blocks until `fd` is readable (`true`) or `timeout` passes (`false`);
/// `None` waits for as long as it takes.
pub(crate) fn poll_readable(fd: BorrowedFd<'_>, timeout: Option<Duration>) -> io::Result<bool> {
    let millis = timeout.map_or(-1, |t| {
        libc::c_int::try_from(t.as_millis()).unwrap_or(libc::c_int::MAX)
    });
    loop {
        let mut pollfd = libc::pollfd {
            fd: fd.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // Safety: one live, initialized `pollfd` for the duration of the
        // call, on a descriptor borrowed for at least as long.
        let ready = unsafe { libc::poll(&mut pollfd, 1, millis) };
        if ready >= 0 {
            return Ok(ready > 0);
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{write_atomically, write_closed, ScratchDir};

    /// A test's own folder, one level inside a scratch folder of its own:
    /// the parent the watch also follows is this test's alone, never where
    /// the other tests make theirs.
    struct TestDir(ScratchDir);

    impl TestDir {
        fn new(label: &str) -> Self {
            let scratch = ScratchDir::new(&format!("file-watch-{label}"));
            std::fs::create_dir(scratch.path().join("test")).unwrap();
            Self(scratch)
        }

        fn path(&self) -> PathBuf {
            self.0.path().join("test")
        }
    }

    fn readable_now(watch: &TargetsWatch) -> bool {
        poll_readable(watch.as_fd(), Some(Duration::ZERO)).unwrap()
    }

    /// The watch follows a file from a missing folder to a rewritten file.
    /// inotify queues an event as the filesystem call returns, so each
    /// step is checked right after it, with no waiting.
    #[test]
    fn the_watch_follows_the_file_down_from_a_missing_folder() {
        let dir = TestDir::new("follow");
        let root = dir.path().join("run");
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("hyprnux-login/status.json");
        let mut watch = TargetsWatch::new(vec![path.clone()]).unwrap();
        assert_eq!(
            watch.targets[0].watched, root,
            "the nearest folder that exists"
        );
        assert!(!watch.drain().unwrap());

        // Something else happening in the same folder is not for us.
        write_closed(&root.join("other"), "x");
        assert!(!watch.drain().unwrap());

        // The service's folder appears: the watch moves down to it.
        std::fs::create_dir(root.join("hyprnux-login")).unwrap();
        assert!(watch.drain().unwrap());
        assert_eq!(watch.targets[0].watched, root.join("hyprnux-login"));

        // Its temp file is not the target; the rename onto it is.
        write_closed(&root.join("hyprnux-login/.tmp"), "{}");
        assert!(!watch.drain().unwrap());
        std::fs::rename(root.join("hyprnux-login/.tmp"), &path).unwrap();
        assert!(watch.drain().unwrap());

        // Each atomic rewrite reports again; a delete does too.
        write_atomically(&path, "{}");
        assert!(watch.drain().unwrap());
        std::fs::remove_file(&path).unwrap();
        assert!(watch.drain().unwrap());

        // The folder is removed, then comes back: still followed.
        std::fs::remove_dir(root.join("hyprnux-login")).unwrap();
        assert!(watch.drain().unwrap());
        assert_eq!(watch.targets[0].watched, root);
        std::fs::create_dir(root.join("hyprnux-login")).unwrap();
        assert!(watch.drain().unwrap());
        assert_eq!(watch.targets[0].watched, root.join("hyprnux-login"));
        write_closed(&path, "{}");
        assert!(watch.drain().unwrap());
    }

    #[test]
    fn the_watch_jumps_to_the_deepest_folder_that_appears() {
        let dir = TestDir::new("deep");
        let path = dir.path().join("a/b/c/status.json");
        let mut watch = TargetsWatch::new(vec![path.clone()]).unwrap();
        assert_eq!(watch.targets[0].watched, dir.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        assert!(watch.drain().unwrap());
        assert_eq!(
            watch.targets[0].watched,
            dir.path().join("a/b/c"),
            "straight down"
        );
        write_closed(&path, "{}");
        assert!(watch.drain().unwrap());
    }

    /// A moved-away folder is let go and the watch climbs back up; the
    /// folder that replaces it is followed.
    #[test]
    fn a_folder_moved_away_is_replaced_by_its_parent() {
        let dir = TestDir::new("moved");
        let path = dir.path().join("conf/appearance.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut watch = TargetsWatch::new(vec![path.clone()]).unwrap();
        std::fs::rename(dir.path().join("conf"), dir.path().join("conf.old")).unwrap();
        assert!(watch.drain().unwrap());
        assert_eq!(watch.targets[0].watched, dir.path());
        // The old folder's watch is gone: writing there wakes nothing.
        write_closed(&dir.path().join("conf.old/appearance.json"), "{}");
        assert!(!watch.drain().unwrap());
        std::fs::create_dir(dir.path().join("conf")).unwrap();
        assert!(watch.drain().unwrap());
        write_atomically(&path, "{}");
        assert!(watch.drain().unwrap());
    }

    /// Several files: each is followed on its own; files of one folder
    /// share its watch, and one moving down keeps the other's.
    #[test]
    fn several_files_are_each_followed() {
        let dir = TestDir::new("several");
        let config = dir.path().join("config/hyprnux/appearance.json");
        let legacy = dir.path().join("config/appearance.json");
        let palette = dir.path().join("state/hyprnux/palette.json");
        std::fs::create_dir_all(dir.path().join("config")).unwrap();
        let mut watch =
            TargetsWatch::new(vec![config.clone(), legacy.clone(), palette.clone()]).unwrap();
        assert_eq!(
            watch.targets[0].wd, watch.targets[1].wd,
            "one folder, one watch"
        );

        // The new tier's folder appears: it moves down, the legacy tier
        // keeps the shared watch.
        std::fs::create_dir(config.parent().unwrap()).unwrap();
        assert!(watch.drain().unwrap());
        assert_eq!(watch.targets[0].watched, config.parent().unwrap());
        assert_eq!(watch.targets[1].watched, dir.path().join("config"));
        write_atomically(&legacy, "{}");
        assert!(watch.drain().unwrap());
        write_atomically(&config, "{}");
        assert!(watch.drain().unwrap());

        // The state folders appear two at once.
        std::fs::create_dir_all(palette.parent().unwrap()).unwrap();
        assert!(watch.drain().unwrap());
        assert_eq!(watch.targets[2].watched, palette.parent().unwrap());
        // A sibling of the palette (the published contrast score) is not
        // an input; the palette is.
        write_closed(&palette.with_file_name("appearance-state.json"), "{}");
        assert!(!watch.drain().unwrap());
        write_atomically(&palette, "{}");
        assert!(watch.drain().unwrap());
    }

    /// A folder that can't be watched (no permission here, the user's
    /// watch limit in real life) leaves the other files watched, and is
    /// watched once it can be.
    #[test]
    fn a_file_that_cant_be_watched_leaves_the_others_watched() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TestDir::new("refused");
        let locked = dir.path().join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        let refused = locked.join("appearance.json");
        let open = dir.path().join("palette.json");
        let mut watch = TargetsWatch::new(vec![refused.clone(), open.clone()]).unwrap();
        assert!(watch.targets[0].failing, "no permission to watch it");
        write_atomically(&open, "{}");
        assert!(watch.drain().unwrap(), "the other file is still watched");

        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        write_atomically(&open, "{}");
        assert!(watch.drain().unwrap());
        assert!(!watch.targets[0].failing, "watched again at the next drain");
        assert_eq!(watch.targets[0].watched, locked);
        write_atomically(&refused, "{}");
        assert!(watch.drain().unwrap());
    }

    /// The reload loop: every wake re-reads all the files, and a read must
    /// not count as a change, or the watch would wake itself forever. Here
    /// a reload after a change leaves nothing queued: the next wake can only
    /// come from a real write.
    #[test]
    fn a_reload_that_reads_every_file_wakes_nothing() {
        let dir = TestDir::new("reload-loop");
        let files: Vec<PathBuf> = ["appearance.json", "palette.json"]
            .iter()
            .map(|name| dir.path().join(name))
            .collect();
        for file in &files {
            write_closed(file, "{}");
        }
        let mut watch = TargetsWatch::new(files.clone()).unwrap();
        let reload = |files: &[PathBuf]| {
            for file in files {
                let _ = std::fs::metadata(file).unwrap();
                let _ = std::fs::read_to_string(file).unwrap();
            }
        };

        reload(&files);
        assert!(!readable_now(&watch), "a read queues no event at all");

        write_atomically(&files[0], "{\"theme\":\"dark\"}");
        watch.wait(Duration::ZERO).unwrap();
        for _ in 0..3 {
            reload(&files);
            assert!(
                !readable_now(&watch),
                "a reload must not wake the watch again"
            );
            assert!(!watch.drain().unwrap());
        }
    }

    /// A followed folder: followed down while missing, then any entry of
    /// it counts (added, rewritten, renamed in, removed, a subfolder made),
    /// never an open or a read, and not what happens inside a subfolder.
    #[test]
    fn a_followed_folder_wakes_on_any_entry_of_it() {
        let dir = TestDir::new("folder");
        let apps = dir.path().join("share/applications");
        let config = dir.path().join("share/config.json");
        std::fs::create_dir_all(dir.path().join("share")).unwrap();
        let mut watch =
            TargetsWatch::with_folders(vec![config.clone()], vec![apps.clone()]).unwrap();
        assert_eq!(watch.targets[1].watched, dir.path().join("share"));
        write_closed(&dir.path().join("share/other"), "x");
        assert!(!watch.drain().unwrap(), "a sibling is not the folder");

        std::fs::create_dir(&apps).unwrap();
        assert!(watch.drain().unwrap());
        assert_eq!(watch.targets[1].watched, apps, "the folder itself");
        assert_eq!(
            watch.targets[0].watched,
            dir.path().join("share"),
            "the file keeps its own"
        );

        write_closed(&apps.join("a.desktop"), "x");
        assert!(watch.drain().unwrap());
        write_closed(&dir.path().join("share/.tmp"), "x");
        assert!(!watch.drain().unwrap(), "outside the folder");
        std::fs::rename(dir.path().join("share/.tmp"), apps.join("b.desktop")).unwrap();
        assert!(watch.drain().unwrap(), "renamed in");
        let _ = std::fs::read_to_string(apps.join("a.desktop")).unwrap();
        let _ = std::fs::read_dir(&apps).unwrap().count();
        assert!(!readable_now(&watch), "an open or a read queues nothing");
        std::fs::remove_file(apps.join("a.desktop")).unwrap();
        assert!(watch.drain().unwrap());
        std::fs::create_dir(apps.join("kde")).unwrap();
        assert!(watch.drain().unwrap(), "a subfolder made");
        write_closed(&apps.join("kde/c.desktop"), "x");
        assert!(!watch.drain().unwrap(), "inside a subfolder: not followed");
        write_atomically(&config, "{}");
        assert!(watch.drain().unwrap(), "the file next to it still is");

        // The folder goes: its watch climbs back up, and follows it again.
        std::fs::remove_dir_all(&apps).unwrap();
        assert!(watch.drain().unwrap());
        assert_eq!(watch.targets[1].watched, dir.path().join("share"));
        std::fs::create_dir(&apps).unwrap();
        assert!(watch.drain().unwrap());
        write_closed(&apps.join("d.desktop"), "x");
        assert!(watch.drain().unwrap());
    }

    /// A file whose path doesn't sit under its watched folder (a relative
    /// path's watch falls back to `/`) has no next name: an entry there
    /// that isn't it wakes nothing.
    #[test]
    fn a_file_outside_its_watched_folder_is_not_woken_by_any_entry() {
        let dir = TestDir::new("outside");
        let mut watch = TargetsWatch::new(vec![dir.path().join("status.json")]).unwrap();
        assert_eq!(watch.targets[0].watched, dir.path());
        watch.targets[0].path = PathBuf::from("relative/status.json");
        assert_eq!(watch.targets[0].next_name(), None);
        write_closed(&dir.path().join("unrelated"), "x");
        assert!(!watch.drain().unwrap());
    }

    /// `wait` returns once for a burst: two files saved together.
    #[test]
    fn a_burst_settles_into_one_wake() {
        let dir = TestDir::new("burst");
        let files: Vec<PathBuf> = ["a.json", "b.json"]
            .iter()
            .map(|name| dir.path().join(name))
            .collect();
        let mut watch = TargetsWatch::new(files.clone()).unwrap();
        write_atomically(&files[0], "{}");
        write_atomically(&files[1], "{}");
        watch.wait(COALESCE).unwrap();
        assert!(!readable_now(&watch), "the whole burst was read");
    }

    /// A folder removed while a process still holds it (here an open
    /// handle, a shell sitting in it in real life) reports its own removal
    /// only once let go; its parent reports it at once, and the folder made
    /// again under the same name is followed straight away.
    #[test]
    fn a_folder_removed_while_held_is_let_go_at_once() {
        let dir = TestDir::new("held");
        let conf = dir.path().join("conf");
        let path = conf.join("appearance.json");
        std::fs::create_dir(&conf).unwrap();
        let mut watch = TargetsWatch::new(vec![path.clone()]).unwrap();
        let holder = std::fs::File::open(&conf).unwrap();

        // In the parent, only the folder's own entry counts, and a write
        // in place there is not even queued.
        write_closed(&dir.path().join("other"), "x");
        assert!(!watch.drain().unwrap(), "a sibling is not the folder");
        write_closed(&dir.path().join("other"), "y");
        assert!(!readable_now(&watch), "a write in place in the parent");

        std::fs::remove_dir(&conf).unwrap();
        assert!(watch.drain().unwrap(), "the parent reports the folder gone");
        assert_eq!(watch.targets[0].watched, dir.path());
        std::fs::create_dir(&conf).unwrap();
        assert!(watch.drain().unwrap());
        assert_eq!(watch.targets[0].watched, conf);
        write_atomically(&path, "{}");
        assert!(watch.drain().unwrap(), "the new folder is followed");

        // The old folder's late removal belongs to a watch already let go.
        drop(holder);
        assert!(!watch.drain().unwrap());
        write_atomically(&path, "{}");
        assert!(watch.drain().unwrap());
    }

    /// The folder removed and made again before the watch reads anything,
    /// the old one still held: the watch moves to the new one, though its
    /// path is the same.
    #[test]
    fn a_folder_replaced_while_held_is_followed() {
        let dir = TestDir::new("replaced");
        let conf = dir.path().join("conf");
        let path = conf.join("appearance.json");
        std::fs::create_dir(&conf).unwrap();
        let mut watch = TargetsWatch::new(vec![path.clone()]).unwrap();
        let holder = std::fs::File::open(&conf).unwrap();
        std::fs::remove_dir(&conf).unwrap();
        std::fs::create_dir(&conf).unwrap();
        assert!(watch.drain().unwrap());
        assert_eq!(watch.targets[0].watched, conf);
        write_atomically(&path, "{}");
        assert!(watch.drain().unwrap(), "the new folder, not the held one");
        drop(holder);
    }

    /// A watched folder's parent moved away takes the folder along: the
    /// watch lets it go, climbs back to what is still there and follows
    /// the path down again.
    #[test]
    fn a_parent_moved_away_takes_the_watch_back_up() {
        let dir = TestDir::new("parent-moved");
        let path = dir.path().join("config/hyprnux/appearance.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut watch = TargetsWatch::new(vec![path.clone()]).unwrap();
        std::fs::rename(dir.path().join("config"), dir.path().join("config.old")).unwrap();
        assert!(watch.drain().unwrap(), "the parent reports its move");
        assert_eq!(watch.targets[0].watched, dir.path());
        write_closed(&dir.path().join("config.old/hyprnux/appearance.json"), "{}");
        assert!(!watch.drain().unwrap(), "the moved folder is let go");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        assert!(watch.drain().unwrap());
        assert_eq!(watch.targets[0].watched, path.parent().unwrap());
        write_atomically(&path, "{}");
        assert!(watch.drain().unwrap());
    }
}
