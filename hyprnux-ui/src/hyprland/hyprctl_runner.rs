//! The one bounded way Hyprnux programs run `hyprctl`: the absolute
//! [`HYPRCTL`] (never whatever `PATH` finds first), with checked
//! arguments, killed once its deadline has passed, its output capped at
//! [`MAX_OUTPUT`] bytes a stream, and a typed [`Error`] for each way it
//! can fail. A frozen or vanished Hyprland must not freeze the program
//! asking it something, and a runaway one must not fill its memory.
//!
//! This module never decides whether a program may reach Hyprland at all:
//! the caller checks that first (in [`super::hyprctl`], `allow_compositor()` and
//! the session's request socket).
//! [`session_dir_from`] is the path rule it builds that check on.
//!
//! The arguments go through argv, never a shell, but Hyprland still parses
//! them: a string from an untrusted source never goes into `dispatch exec`
//! or any argument Hyprland interprets. [`check_arguments`] only refuses
//! what can't be an argument at all.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Where Hyprland installs `hyprctl`.
pub const HYPRCTL: &str = "/usr/bin/hyprctl";

/// How long one `hyprctl` call may take before it is killed, by default.
pub const TIMEOUT: Duration = Duration::from_secs(3);

/// The most bytes [`run`] keeps from each of `hyprctl`'s stdout and
/// stderr. `clients -j` with a hundred windows is well under a megabyte.
pub const MAX_OUTPUT: usize = 8 * 1024 * 1024;

/// The longest one argument [`check_arguments`] lets through, in bytes.
pub const MAX_ARGUMENT: usize = 64 * 1024;

/// Why a `hyprctl` call gave no output.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// No argument at all: `hyprctl` would only print its usage.
    NoArguments,
    /// Argument `index` (from 0) can't be passed: `reason` says why.
    InvalidArgument { index: usize, reason: &'static str },
    /// `timeout` from now can't be represented: nothing was started.
    TimeoutTooLong { program: String, timeout: Duration },
    /// The program could not be started.
    Spawn { program: String, source: io::Error },
    /// Waiting for the program's exit failed.
    Wait { program: String, source: io::Error },
    /// The program was still running at its deadline, and was killed.
    TimedOut { program: String, timeout: Duration },
    /// The program wrote more than `limit` bytes to stdout or stderr, and
    /// was killed.
    OutputTooLarge { program: String, limit: usize },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NoArguments => write!(f, "hyprctl: no arguments"),
            Error::InvalidArgument { index, reason } => {
                write!(f, "hyprctl: argument {index} {reason}")
            }
            Error::TimeoutTooLong { program, timeout } => {
                write!(f, "{program}: timeout {timeout:?} is too long")
            }
            Error::Spawn { program, source } => write!(f, "{program} spawn failed: {source}"),
            Error::Wait { program, source } => write!(f, "{program} wait failed: {source}"),
            Error::TimedOut { program, timeout } => {
                write!(f, "{program} timed out after {timeout:?}")
            }
            Error::OutputTooLarge { program, limit } => {
                write!(f, "{program} wrote more than {limit} bytes to one stream")
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Spawn { source, .. } | Error::Wait { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// `args` as `hyprctl` will get them: at least one, none holding a NUL
/// byte (argv can't carry one) or longer than [`MAX_ARGUMENT`].
pub fn check_arguments<I, S>(args: I) -> Result<Vec<OsString>, Error>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let args: Vec<OsString> = args.into_iter().map(|a| a.as_ref().to_owned()).collect();
    if args.is_empty() {
        return Err(Error::NoArguments);
    }
    for (index, arg) in args.iter().enumerate() {
        let bytes = arg.as_bytes();
        if bytes.contains(&0) {
            return Err(Error::InvalidArgument {
                index,
                reason: "holds a NUL byte",
            });
        }
        if bytes.len() > MAX_ARGUMENT {
            return Err(Error::InvalidArgument {
                index,
                reason: "is longer than MAX_ARGUMENT",
            });
        }
    }
    Ok(args)
}

/// Runs `HYPRCTL <args>` and returns its output, whatever its exit code:
/// [`run_bounded`] with [`MAX_OUTPUT`], once [`check_arguments`] passed.
/// The caller has checked that this program may reach Hyprland.
pub fn run<I, S>(args: I, timeout: Duration) -> Result<Output, Error>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut command = Command::new(HYPRCTL);
    command.args(check_arguments(args)?);
    run_bounded(command, timeout, MAX_OUTPUT)
}

/// A Hyprland session's runtime directory,
/// `<runtime_dir>/hypr/<signature>`, holding its request
/// (`.socket.sock`) and event (`.socket2.sock`) sockets. `/run/user/<uid>`
/// stands for an unset `XDG_RUNTIME_DIR` (`runtime_dir`), as `hyprctl`
/// itself does. `None` without a signature, and for a signature that isn't
/// one plain path component: an absolute one would replace the whole path,
/// a `..` climb out of `hypr`.
pub fn session_dir_from(
    runtime_dir: Option<OsString>,
    signature: Option<OsString>,
    uid: u32,
) -> Option<PathBuf> {
    let signature = PathBuf::from(signature?);
    let mut components = signature.components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(_)), None) => {}
        _ => return None,
    }
    let runtime_dir =
        runtime_dir.map_or_else(|| PathBuf::from(format!("/run/user/{uid}")), PathBuf::from);
    Some(runtime_dir.join("hypr").join(signature))
}

/// Which of the child's pipes a reader drained.
#[derive(Clone, Copy)]
enum Stream {
    Out,
    Err,
}

/// Runs `command` to completion, or kills it once `timeout` has passed or
/// once it has written more than `max_output` bytes to stdout or stderr.
/// Each pipe is drained on a thread of its own, so a chatty child never
/// blocks on a full pipe. A child that closes its pipes but keeps running
/// gets the rest of the same deadline to exit ([`exits_within`]), then is
/// killed too.
pub fn run_bounded(
    mut command: Command,
    timeout: Duration,
    max_output: usize,
) -> Result<Output, Error> {
    let program = command.get_program().to_string_lossy().into_owned();
    // Before the spawn: a timeout too long to add up must not leave a
    // child behind.
    let Some(deadline) = Instant::now().checked_add(timeout) else {
        return Err(Error::TimeoutTooLong { program, timeout });
    };
    let mut child = match command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(source) => return Err(Error::Spawn { program, source }),
    };
    let (sender, receiver) = mpsc::channel();
    let stdout = child.stdout.take().expect("stdout is piped");
    let stderr = child.stderr.take().expect("stderr is piped");
    drain(Stream::Out, stdout, max_output, sender.clone());
    drain(Stream::Err, stderr, max_output, sender);

    let (mut out, mut err) = (None, None);
    let failure = loop {
        if out.is_some() && err.is_some() {
            break None;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        match receiver.recv_timeout(left) {
            Ok((stream, Some(bytes))) => match stream {
                Stream::Out => out = Some(bytes),
                Stream::Err => err = Some(bytes),
            },
            Ok((_, None)) => {
                break Some(Error::OutputTooLarge {
                    program: program.clone(),
                    limit: max_output,
                })
            }
            Err(_) => break Some(timed_out(&program, timeout)),
        }
    };
    match (failure, out, err) {
        (None, Some(stdout), Some(stderr)) if exits_within(&child, deadline) => {
            match child.wait() {
                Ok(status) => Ok(Output {
                    status,
                    stdout,
                    stderr,
                }),
                Err(source) => Err(Error::Wait { program, source }),
            }
        }
        (failure, ..) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(failure.unwrap_or_else(|| timed_out(&program, timeout)))
        }
    }
}

fn timed_out(program: &str, timeout: Duration) -> Error {
    Error::TimedOut {
        program: program.to_owned(),
        timeout,
    }
}

/// Reads `pipe` to its end on a new thread and sends what it read, or
/// `None` as soon as it holds more than `max_output` bytes (the pipe is
/// then closed: a child still writing gets `EPIPE`). A read error ends the
/// stream like its end does.
fn drain(
    stream: Stream,
    pipe: impl Read + Send + 'static,
    max_output: usize,
    sender: mpsc::Sender<(Stream, Option<Vec<u8>>)>,
) {
    std::thread::spawn(move || {
        let limit = u64::try_from(max_output)
            .unwrap_or(u64::MAX)
            .saturating_add(1);
        let mut bytes = Vec::new();
        let mut pipe = pipe.take(limit);
        let _ = pipe.read_to_end(&mut bytes);
        drop(pipe);
        let kept = (bytes.len() <= max_output).then_some(bytes);
        let _ = sender.send((stream, kept));
    });
}

/// Whether `child` has exited, or exits before `deadline`: one `poll(2)`
/// on its pidfd, which turns readable when the process ends. Without a
/// pidfd (a kernel older than 5.3) it is assumed to be exiting, as a
/// child that has closed its pipes nearly always is.
fn exits_within(child: &Child, deadline: Instant) -> bool {
    // SAFETY: pidfd_open takes a pid and flags and returns a new fd or -1.
    // `child` isn't reaped yet (only `run_bounded` waits on it), so its pid
    // can't have been reused. pidfd_open always sets O_CLOEXEC.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, child.id() as libc::pid_t, 0) };
    if fd < 0 {
        return true;
    }
    // SAFETY: `fd` was just returned by pidfd_open and nothing else owns it.
    let pidfd = unsafe { OwnedFd::from_raw_fd(fd as i32) };
    let mut pollfd = libc::pollfd {
        fd: pidfd.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let millis = left.as_millis().min(i32::MAX as u128) as i32;
        // SAFETY: one valid pollfd, owned for the duration of the call.
        match unsafe { libc::poll(&mut pollfd, 1, millis) } {
            -1 if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted => continue,
            ready => return ready > 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        command
    }

    #[test]
    fn a_command_that_hangs_is_killed_at_the_timeout() {
        let mut command = Command::new("sleep");
        command.arg("10");
        let started = Instant::now();
        let error = run_bounded(command, Duration::from_millis(100), MAX_OUTPUT).unwrap_err();
        assert!(matches!(error, Error::TimedOut { .. }), "{error}");
        assert!(error.to_string().contains("timed out"), "{error}");
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn a_quick_command_returns_its_output_and_status() {
        let command = sh("printf out; printf err >&2; exit 3");
        let output = run_bounded(command, TIMEOUT, MAX_OUTPUT).unwrap();
        assert_eq!(output.stdout, b"out");
        assert_eq!(output.stderr, b"err");
        assert_eq!(output.status.code(), Some(3));
    }

    #[test]
    fn a_command_that_closes_its_pipes_and_keeps_running_is_killed_too() {
        let command = sh("exec >&- 2>&-; sleep 10");
        let started = Instant::now();
        let error = run_bounded(command, Duration::from_millis(200), MAX_OUTPUT).unwrap_err();
        assert!(matches!(error, Error::TimedOut { .. }), "{error}");
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn output_up_to_the_limit_is_kept_whole() {
        let command = sh("head -c 1000 /dev/zero; head -c 1000 /dev/zero >&2");
        let output = run_bounded(command, TIMEOUT, 1000).unwrap();
        assert_eq!(output.stdout.len(), 1000);
        assert_eq!(output.stderr.len(), 1000);
    }

    #[test]
    fn output_over_the_limit_is_refused_on_either_stream() {
        for script in ["head -c 1001 /dev/zero", "head -c 1001 /dev/zero >&2"] {
            let error = run_bounded(sh(script), TIMEOUT, 1000).unwrap_err();
            assert!(
                matches!(error, Error::OutputTooLarge { limit: 1000, .. }),
                "{script}: {error}"
            );
        }
    }

    /// A child that never stops writing is killed as soon as it passes the
    /// limit, not at its deadline.
    #[test]
    fn endless_output_is_cut_before_the_deadline() {
        let started = Instant::now();
        let error =
            run_bounded(sh("trap '' PIPE; yes"), Duration::from_secs(10), 1000).unwrap_err();
        assert!(matches!(error, Error::OutputTooLarge { .. }), "{error}");
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn a_timeout_too_long_to_add_up_spawns_nothing() {
        let error = run_bounded(Command::new("true"), Duration::MAX, MAX_OUTPUT).unwrap_err();
        assert!(matches!(error, Error::TimeoutTooLong { .. }), "{error}");
        assert!(error.to_string().contains("too long"), "{error}");
    }

    #[test]
    fn a_program_that_cannot_start_says_so() {
        let command = Command::new("/nonexistent/hyprctl-runner-test");
        let error = run_bounded(command, TIMEOUT, MAX_OUTPUT).unwrap_err();
        assert!(matches!(error, Error::Spawn { .. }), "{error}");
        assert!(std::error::Error::source(&error).is_some());
    }

    #[test]
    fn arguments_are_checked_before_anything_runs() {
        assert!(matches!(
            check_arguments(Vec::<&str>::new()),
            Err(Error::NoArguments)
        ));
        assert!(matches!(
            check_arguments(["clients", "a\0b"]),
            Err(Error::InvalidArgument { index: 1, .. })
        ));
        let long = "x".repeat(MAX_ARGUMENT + 1);
        assert!(matches!(
            check_arguments([long.as_str()]),
            Err(Error::InvalidArgument { index: 0, .. })
        ));
        let edge = "x".repeat(MAX_ARGUMENT);
        assert_eq!(
            check_arguments(["clients", "-j", edge.as_str()])
                .unwrap()
                .len(),
            3
        );
        // A refused argument list never reaches `hyprctl`, present or not.
        assert!(matches!(
            run(["dispatch", "a\0b"], TIMEOUT),
            Err(Error::InvalidArgument { .. })
        ));
    }

    #[test]
    fn a_signature_must_be_one_plain_component() {
        let runtime = || Some("/run/user/1".into());
        for signature in ["/x", "../x", "a/b", "..", ""] {
            assert_eq!(
                session_dir_from(runtime(), Some(signature.into()), 1),
                None,
                "{signature}"
            );
        }
    }

    #[test]
    fn the_runtime_dir_falls_back_to_run_user_like_hyprctl() {
        assert_eq!(
            session_dir_from(Some("/run/user/7".into()), None, 1000),
            None
        );
        assert_eq!(
            session_dir_from(Some("/run/user/7".into()), Some("sig".into()), 1000),
            Some(PathBuf::from("/run/user/7/hypr/sig"))
        );
        assert_eq!(
            session_dir_from(None, Some("sig".into()), 1000),
            Some(PathBuf::from("/run/user/1000/hypr/sig"))
        );
    }
}
