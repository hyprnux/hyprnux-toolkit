//! Event-driven change detection: the shared inotify watch on every input
//! file ([`TargetsWatch`]), a wall-clock timerfd for the day/night switch,
//! one blocking `poll()` on both. The daemon sleeps in the kernel until one
//! of them fires; it never wakes on an interval.

use std::io;
use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};
use std::path::PathBuf;

use hyprnux_appearance::file_watch::{TargetsWatch, COALESCE};

pub struct Watcher {
    files: TargetsWatch,
    timer: OwnedFd,
}

impl Watcher {
    pub fn new(targets: Vec<PathBuf>) -> io::Result<Self> {
        let files = TargetsWatch::new(targets)?;
        // Safety: plain syscall; the returned fd is checked and owned below.
        let raw = unsafe {
            libc::timerfd_create(libc::CLOCK_REALTIME, libc::TFD_CLOEXEC | libc::TFD_NONBLOCK)
        };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        // Safety: `raw` is a fresh, valid fd nobody else owns.
        let timer = unsafe { OwnedFd::from_raw_fd(raw) };
        Ok(Self { files, timer })
    }

    /// Arm the wall-clock timer for an absolute Unix instant, or disarm it
    /// with `None`. `TFD_TIMER_CANCEL_ON_SET` makes a wall-clock jump wake
    /// [`Watcher::wait`], so the schedule is re-evaluated against the new
    /// time.
    pub fn arm(&self, next_unix: Option<i64>) {
        let value = libc::timespec {
            tv_sec: next_unix.unwrap_or(0) as libc::time_t,
            tv_nsec: 0,
        };
        let spec = libc::itimerspec {
            it_interval: libc::timespec {
                tv_sec: 0,
                tv_nsec: 0,
            },
            it_value: value,
        };
        let flags = if next_unix.is_some() {
            libc::TFD_TIMER_ABSTIME | libc::TFD_TIMER_CANCEL_ON_SET
        } else {
            0
        };
        // Safety: valid fd and pointer to a live itimerspec; the old-value
        // pointer is allowed to be null.
        let rc = unsafe {
            libc::timerfd_settime(self.timer.as_raw_fd(), flags, &spec, std::ptr::null_mut())
        };
        if rc < 0 {
            eprintln!(
                "xdg-desktop-portal-hyprnux: cannot arm the day/night timer: {}",
                io::Error::last_os_error()
            );
        }
    }

    /// Block until something relevant happened: a watched file changed
    /// (after a burst settles), or the timer fired or was cancelled by a
    /// clock jump. The caller re-resolves either way.
    pub fn wait(&mut self) -> io::Result<()> {
        loop {
            let mut fds = [
                libc::pollfd {
                    fd: self.files.as_fd().as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: self.timer.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                },
            ];
            // Safety: `fds` is a valid array of `fds.len()` pollfds.
            let rc = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, -1) };
            if rc < 0 {
                let err = io::Error::last_os_error();
                if err.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(err);
            }
            if fds[1].revents != 0 {
                self.drain_timer();
                return Ok(());
            }
            // A wake for another file of a watched folder changes nothing:
            // back to sleep.
            if fds[0].revents != 0 && self.files.drain()? {
                self.files.settle(COALESCE)?;
                return Ok(());
            }
        }
    }

    /// Consume the timer's expiration count or its ECANCELED; both just
    /// mean "re-evaluate".
    fn drain_timer(&self) {
        let mut count = 0u64;
        // Safety: reads 8 bytes into a valid u64 from a valid fd; the result
        // (a count, EAGAIN or ECANCELED) is deliberately not needed.
        unsafe {
            libc::read(
                self.timer.as_raw_fd(),
                (&mut count as *mut u64).cast(),
                std::mem::size_of::<u64>(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyprnux_appearance::testing::ScratchDir;
    use std::path::Path;
    use std::sync::mpsc;
    use std::time::Duration;

    fn real_now() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64
    }

    /// Test-only: is the timer readable within `timeout_ms`?
    fn timer_readable(watcher: &Watcher, timeout_ms: libc::c_int) -> bool {
        let mut fd = libc::pollfd {
            fd: watcher.timer.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // Safety: one valid pollfd.
        unsafe { libc::poll(&mut fd, 1, timeout_ms) > 0 }
    }

    /// Runs `wait` in a loop on its own thread; each wake is one message.
    fn wakes(mut watcher: Watcher) -> mpsc::Receiver<()> {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(
            move || {
                while watcher.wait().is_ok() && tx.send(()).is_ok() {}
            },
        );
        rx
    }

    fn write_atomically(path: &Path, text: &str) {
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, text).unwrap();
        std::fs::rename(&tmp, path).unwrap();
    }

    #[test]
    fn armed_timer_wakes_wait_without_a_file_event() {
        let scratch = ScratchDir::new("watch-arm");
        let watcher = Watcher::new(vec![scratch.path().join("f.json")]).unwrap();
        watcher.arm(Some(real_now() + 1));
        let woke = wakes(watcher).recv_timeout(Duration::from_secs(4));
        assert_eq!(woke, Ok(()));
    }

    #[test]
    fn disarmed_timer_never_fires() {
        let scratch = ScratchDir::new("watch-disarm");
        let watcher = Watcher::new(vec![scratch.path().join("f.json")]).unwrap();
        watcher.arm(Some(real_now() + 1));
        watcher.arm(None);
        let fired = timer_readable(&watcher, 1600);
        assert!(!fired);
    }

    /// A file under folders that don't exist yet: its folders appearing
    /// and its first write each wake `wait`.
    #[test]
    fn a_file_under_missing_folders_wakes_wait_once_written() {
        let scratch = ScratchDir::new("watch-missing");
        let file = scratch.path().join("a").join("b").join("f.json");
        let rx = wakes(Watcher::new(vec![file.clone()]).unwrap());
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let folders = rx.recv_timeout(Duration::from_secs(2));
        // `a` and `b` may settle apart: let every folder wake pass, so the
        // next one can only be the write.
        while rx.recv_timeout(Duration::from_millis(200)).is_ok() {}
        write_atomically(&file, "{}");
        let written = rx.recv_timeout(Duration::from_secs(2));
        assert_eq!(folders, Ok(()), "the folders appearing");
        assert_eq!(written, Ok(()), "the file itself");
    }

    /// Another file of a watched folder never wakes `wait`; the input does.
    #[test]
    fn a_neighbour_file_does_not_wake_wait() {
        let scratch = ScratchDir::new("watch-neighbour");
        let file = scratch.path().join("appearance.json");
        let rx = wakes(Watcher::new(vec![file.clone()]).unwrap());
        write_atomically(&scratch.path().join("appearance-state.json"), "{}");
        let neighbour = rx.recv_timeout(Duration::from_millis(300));
        write_atomically(&file, "{}");
        let input = rx.recv_timeout(Duration::from_secs(2));
        assert!(neighbour.is_err(), "a neighbour woke the portal");
        assert_eq!(input, Ok(()));
    }
}
