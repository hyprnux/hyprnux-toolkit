//! The shell's socket, and who is on the other end of it.
//!
//! The shell listens on `$XDG_RUNTIME_DIR/hyprnux-share-picker.sock` (a
//! `SocketServer` of its own). Before the launcher sends it a word, it asks the
//! kernel who made that listener (`SO_PEERCRED`: user id and process id) and
//! accepts it only when the user id is its own AND the program that process
//! runs (`/proc/<pid>/exe`, once the one " (deleted)" suffix of an updated
//! program is taken off, see `exe_path.rs`) is `/usr/bin/quickshell`: the same
//! rule, and the same weight, as the relay's check of who calls it (see
//! `screencast/caller.rs`). A reduction of surface, not a boundary: another
//! process of the user can run `quickshell` with a configuration of its own,
//! and one that holds the socket would learn what the person is about to
//! share and could answer for them. What it keeps out is the ordinary case, a
//! stray program that only found the socket's name.
//!
//! The words are lines: [`Shell::next_line`] reads them with a deadline.

use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use crate::exe_path::running_path;

/// The shell's socket, in the runtime folder.
pub const SOCKET_NAME: &str = "hyprnux-share-picker.sock";
/// The only program that may hold it.
pub const SHELL_EXE: &str = "/usr/bin/quickshell";
/// A line longer than this is not the shell's: it ends the conversation.
const MAX_LINE: usize = 64 * 1024;

/// Debug builds only, for the tests: the path of one more program that may
/// hold the socket (the fake shell of the tests is the test program itself).
/// Release builds do not read it, so the rule above is the whole rule there.
#[cfg(debug_assertions)]
pub const TEST_SHELL_EXE_ENV: &str = "HYPRNUX_SCREENCAST_TEST_SHELL_EXE";

#[cfg(debug_assertions)]
fn extra_exe() -> Option<PathBuf> {
    std::env::var_os(TEST_SHELL_EXE_ENV)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

#[cfg(not(debug_assertions))]
fn extra_exe() -> Option<PathBuf> {
    None
}

/// The socket in the runtime folder `dir`, when it is a usable one (set, not
/// empty, absolute).
fn socket_in(dir: Option<std::ffi::OsString>) -> Option<PathBuf> {
    let dir = PathBuf::from(dir.filter(|d| !d.is_empty())?);
    dir.is_absolute().then(|| dir.join(SOCKET_NAME))
}

/// Where the shell's socket is, or `None` without a runtime folder.
pub fn socket_path() -> Option<PathBuf> {
    socket_in(std::env::var_os("XDG_RUNTIME_DIR"))
}

fn own_uid() -> u32 {
    // SAFETY: geteuid has no preconditions and cannot fail.
    unsafe { libc::geteuid() }
}

/// Whether a socket made by a process of this user id running this program is
/// the shell's. `extra` is the debug-build test program, `None` in a release
/// build.
pub fn is_shell(peer_uid: u32, own_uid: u32, exe: &Path, extra: Option<&Path>) -> bool {
    let exe = running_path(exe);
    peer_uid == own_uid && (exe == Path::new(SHELL_EXE) || extra == Some(exe))
}

/// The user and process ids of whoever made the listener `stream` is
/// connected to.
fn peer_credentials(stream: &UnixStream) -> io::Result<(u32, i32)> {
    let mut credentials = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut length = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: the descriptor is open for as long as `stream` lives, and
    // `credentials` and `length` are valid for the writes the kernel makes,
    // `length` holding the size of the buffer it is given.
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut credentials as *mut libc::ucred).cast::<libc::c_void>(),
            &mut length,
        )
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    if length as usize != std::mem::size_of::<libc::ucred>() || credentials.pid <= 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the kernel did not say who is there",
        ));
    }
    Ok((credentials.uid, credentials.pid))
}

/// A connection to the shell that has been checked, and what is left of its
/// last read.
pub struct Shell {
    stream: UnixStream,
    buffer: Vec<u8>,
}

/// What a read of the shell's words gave.
#[derive(Debug, PartialEq, Eq)]
pub enum Line {
    /// One line, without its newline.
    Text(String),
    /// The shell closed the socket (or sent what no shell would).
    Closed,
    /// Nothing complete came before the deadline.
    TimedOut,
}

/// `UnixStream::connect` that gives up after `within`. A connect to a socket
/// whose queue of waiting connections is full waits for room in it, so with a
/// shell that is frozen the plain call never returns, and xdph waits for the
/// launcher. The call runs on a thread of its own and is dropped when the
/// time is up (the launcher then runs the original picker, which replaces
/// the process and with it the thread).
fn connect_within(path: &Path, within: Duration) -> io::Result<UnixStream> {
    let (sender, receiver) = mpsc::channel();
    let path = path.to_path_buf();
    thread::Builder::new().spawn(move || {
        let _ = sender.send(UnixStream::connect(path));
    })?;
    match receiver.recv_timeout(within) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            Err(io::Error::new(io::ErrorKind::TimedOut, "no answer in time"))
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(io::Error::other(
            "the connecting thread ended without a result",
        )),
    }
}

/// Connects to the shell's socket at `path`, waiting `within` at most, and
/// checks who made it. The error says why the shell is not to be used (it
/// names no app and no window).
pub fn connect(path: &Path, within: Duration) -> Result<Shell, String> {
    let stream = connect_within(path, within).map_err(|e| {
        format!(
            "cannot connect to the shell's socket {}: {e}",
            path.display()
        )
    })?;
    let (uid, pid) = peer_credentials(&stream)
        .map_err(|e| format!("cannot tell who made the shell's socket: {e}"))?;
    let exe = std::fs::read_link(format!("/proc/{pid}/exe"))
        .map_err(|e| format!("cannot tell what program made the shell's socket: {e}"))?;
    if !is_shell(uid, own_uid(), &exe, extra_exe().as_deref()) {
        return Err(format!(
            "the shell's socket was made by {} (user {uid}), which is not the shell",
            exe.display()
        ));
    }
    Ok(Shell::new(stream))
}

impl Shell {
    /// A shell on an open connection that has been checked already.
    pub fn new(stream: UnixStream) -> Self {
        Self {
            stream,
            buffer: Vec::new(),
        }
    }

    /// Writes `line` (which carries its own newline), waiting `within` at
    /// most for the shell to take it.
    pub fn send(&mut self, line: &str, within: Duration) -> io::Result<()> {
        self.stream
            .set_write_timeout(Some(within.max(Duration::from_millis(1))))?;
        self.stream.write_all(line.as_bytes())?;
        self.stream.flush()
    }

    /// The next line the shell sends, waiting until `deadline` for it.
    pub fn next_line(&mut self, deadline: Instant) -> Line {
        loop {
            if let Some(end) = self.buffer.iter().position(|b| *b == b'\n') {
                let rest = self.buffer.split_off(end + 1);
                let mut line = std::mem::replace(&mut self.buffer, rest);
                line.pop();
                // Not text: not an answer either, and the caller ignores it.
                return Line::Text(String::from_utf8(line).unwrap_or_default());
            }
            if self.buffer.len() > MAX_LINE {
                return Line::Closed;
            }
            let now = Instant::now();
            if now >= deadline {
                return Line::TimedOut;
            }
            if self.stream.set_read_timeout(Some(deadline - now)).is_err() {
                return Line::Closed;
            }
            let mut chunk = [0u8; 4096];
            match self.stream.read(&mut chunk) {
                Ok(0) => return Line::Closed,
                Ok(n) => self.buffer.extend_from_slice(&chunk[..n]),
                // The deadline check above says whether time is up.
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                    ) => {}
                Err(_) => return Line::Closed,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyprnux_appearance::testing::ScratchDir;
    use std::ffi::OsString;
    use std::os::unix::net::UnixListener;

    const ME: u32 = 1000;
    /// Long enough for a connect that works.
    const WITHIN: Duration = Duration::from_secs(5);

    #[test]
    fn only_the_shell_of_the_same_user_holds_the_socket() {
        let shell = Path::new(SHELL_EXE);
        assert!(is_shell(ME, ME, shell, None));
        // Another user, whatever the program.
        assert!(!is_shell(ME + 1, ME, shell, None));
        assert!(!is_shell(0, ME, shell, None));
        for exe in [
            "/usr/bin/python3",
            "/usr/bin/bash",
            "/usr/bin/quickshell-evil",
            "/usr/bin/quickshell ",
            "/tmp/quickshell",
            "/home/u/bin/quickshell",
            "/usr/bin/../bin/quickshell",
            "quickshell",
            "",
            // The relay's other callers are not the shell.
            "/usr/bin/hyprnux-settings",
            "/usr/lib/hyprnux/hyprnux-screencast-picker",
        ] {
            assert!(!is_shell(ME, ME, Path::new(exe), None), "{exe:?}");
        }
    }

    #[test]
    fn a_shell_updated_while_it_runs_is_still_the_shell_with_exactly_one_suffix() {
        assert!(is_shell(
            ME,
            ME,
            Path::new("/usr/bin/quickshell (deleted)"),
            None
        ));
        assert!(!is_shell(
            ME + 1,
            ME,
            Path::new("/usr/bin/quickshell (deleted)"),
            None
        ));
        for exe in [
            "/usr/bin/quickshell (deleted) (deleted)",
            "/usr/bin/quickshell(deleted)",
            "/usr/bin/quickshell  (deleted)",
            "/usr/bin/quickshell (DELETED)",
            "/usr/bin/quickshell (deleted) ",
            "/usr/bin/quickshell (deleted)/x",
            "/tmp/quickshell (deleted)",
            " (deleted)",
        ] {
            assert!(!is_shell(ME, ME, Path::new(exe), None), "{exe:?}");
        }
    }

    #[test]
    fn the_test_program_only_counts_when_given_and_for_the_same_user() {
        let test = Path::new("/target/debug/deps/test-1234");
        assert!(!is_shell(ME, ME, test, None));
        assert!(is_shell(ME, ME, test, Some(test)));
        assert!(is_shell(
            ME,
            ME,
            Path::new("/target/debug/deps/test-1234 (deleted)"),
            Some(test)
        ));
        assert!(!is_shell(ME + 1, ME, test, Some(test)));
        assert!(!is_shell(ME, ME, Path::new("/usr/bin/bash"), Some(test)));
    }

    #[test]
    fn the_socket_is_in_the_runtime_folder_when_there_is_one() {
        assert_eq!(
            socket_in(Some(OsString::from("/run/user/1000"))),
            Some(PathBuf::from("/run/user/1000/hyprnux-share-picker.sock"))
        );
        assert_eq!(socket_in(None), None);
        assert_eq!(socket_in(Some(OsString::new())), None);
        // A relative folder would be whatever the current folder is.
        assert_eq!(socket_in(Some(OsString::from("run/user"))), None);
    }

    #[test]
    fn the_kernel_says_who_made_a_socket() {
        let (a, _b) = UnixStream::pair().unwrap();
        let (uid, pid) = peer_credentials(&a).unwrap();
        assert_eq!(uid, own_uid());
        assert_eq!(pid, std::process::id() as i32);
        let exe = std::fs::read_link(format!("/proc/{pid}/exe")).unwrap();
        assert_eq!(exe, std::env::current_exe().unwrap());
    }

    #[test]
    fn a_socket_made_by_another_program_is_not_the_shell() {
        let scratch = ScratchDir::new("pk-shell");
        let path = scratch.path().join("s.sock");
        let listener = UnixListener::bind(&path).unwrap();
        // This test program made it, and it is not quickshell.
        let error = connect(&path, WITHIN).err().expect("refused");
        assert!(error.contains("not the shell"), "{error}");
        // No socket at all, and a socket nobody listens on.
        let missing = scratch.path().join("missing.sock");
        assert!(connect(&missing, WITHIN).is_err());
        drop(listener);
        assert!(connect(&path, WITHIN).is_err());
    }

    #[test]
    fn a_shell_whose_queue_is_full_is_given_up_on_in_time() {
        let scratch = ScratchDir::new("pk-shell-full");
        let path = scratch.path().join("s.sock");
        let listener = UnixListener::bind(&path).unwrap();
        // A queue that holds one waiting connection (the standard library
        // asks for a longer one), and a shell that never accepts: the first
        // connection fills it, the next one waits for room.
        // SAFETY: the descriptor is the listener's, open for the whole call.
        assert_eq!(unsafe { libc::listen(listener.as_raw_fd(), 0) }, 0);
        let _waiting = UnixStream::connect(&path).unwrap();
        let started = Instant::now();
        let error = connect(&path, Duration::from_millis(200))
            .err()
            .expect("given up on");
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(error.contains("no answer in time"), "{error}");
        drop(listener);
    }

    #[test]
    fn a_connection_that_is_quick_is_not_cut() {
        let scratch = ScratchDir::new("pk-shell-quick");
        let path = scratch.path().join("s.sock");
        let _listener = UnixListener::bind(&path).unwrap();
        // It is connected and then refused for who made it, not for time.
        let error = connect(&path, Duration::from_secs(5))
            .err()
            .expect("refused");
        assert!(error.contains("not the shell"), "{error}");
    }

    /// A pair of connected sockets: a shell on one end, as `Shell` reads the
    /// other.
    fn pair() -> (Shell, UnixStream) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        (Shell::new(ours), theirs)
    }

    fn soon() -> Instant {
        Instant::now() + Duration::from_millis(300)
    }

    #[test]
    fn lines_come_one_at_a_time_however_they_arrive() {
        let (mut shell, mut theirs) = pair();
        // Two lines in one write, and a third in pieces.
        theirs.write_all(b"one\ntwo\nthr").unwrap();
        assert_eq!(shell.next_line(soon()), Line::Text("one".to_string()));
        assert_eq!(shell.next_line(soon()), Line::Text("two".to_string()));
        let writer = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            theirs.write_all(b"ee\n").unwrap();
            theirs
        });
        assert_eq!(
            shell.next_line(Instant::now() + Duration::from_secs(5)),
            Line::Text("three".to_string())
        );
        let _theirs = writer.join().unwrap();
    }

    #[test]
    fn a_silent_shell_times_out_and_a_closed_one_is_closed() {
        let (mut shell, mut theirs) = pair();
        let started = Instant::now();
        assert_eq!(
            shell.next_line(started + Duration::from_millis(100)),
            Line::TimedOut
        );
        assert!(started.elapsed() < Duration::from_secs(5));
        // A deadline that has passed does not wait at all.
        assert_eq!(shell.next_line(Instant::now()), Line::TimedOut);
        // Half a line and then silence is still waiting.
        theirs.write_all(b"half").unwrap();
        assert_eq!(
            shell.next_line(Instant::now() + Duration::from_millis(100)),
            Line::TimedOut
        );
        // Closing with half a line left is a closed socket, not a line.
        drop(theirs);
        assert_eq!(shell.next_line(soon()), Line::Closed);
        assert_eq!(shell.next_line(soon()), Line::Closed);
    }

    #[test]
    fn a_line_that_goes_on_forever_is_not_the_shell() {
        let (mut shell, mut theirs) = pair();
        let writer = thread::spawn(move || {
            let chunk = vec![b'x'; 8192];
            // Past the bound, with no newline: the reader gives up, the
            // writer's next write fails once it has.
            for _ in 0..64 {
                if theirs.write_all(&chunk).is_err() {
                    break;
                }
            }
        });
        assert_eq!(
            shell.next_line(Instant::now() + Duration::from_secs(5)),
            Line::Closed
        );
        drop(shell);
        writer.join().unwrap();
    }

    #[test]
    fn a_line_that_is_not_text_is_empty_so_nothing_answers_to_it() {
        let (mut shell, mut theirs) = pair();
        theirs.write_all(b"\xff\xfe\nok\n").unwrap();
        assert_eq!(shell.next_line(soon()), Line::Text(String::new()));
        assert_eq!(shell.next_line(soon()), Line::Text("ok".to_string()));
    }

    #[test]
    fn what_is_sent_arrives_whole() {
        let (mut shell, mut theirs) = pair();
        shell.send("hello\n", Duration::from_secs(1)).unwrap();
        let mut got = [0u8; 6];
        theirs.read_exact(&mut got).unwrap();
        assert_eq!(&got, b"hello\n");
        // A shell that has gone: the write fails, it does not hang.
        drop(theirs);
        assert!(shell.send("late\n", Duration::from_secs(1)).is_err());
    }
}
