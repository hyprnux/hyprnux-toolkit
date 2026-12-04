//! The status line the root helper `run-action` prints: the one line
//! on its standard output that says what happened, in a closed vocabulary.
//! The helper formats it, the app and the QA stand-in
//! parse it, and one vector table (`tests/vectors/actions/status.psv`)
//! checks all three.
//!
//! ```text
//! run-action/1 done <n>          n = 0..=125: the action's own exit code
//! run-action/1 timeout
//! run-action/1 after <i> <n>     the action succeeded, then after[i] (a
//!                                systemd unit) failed with n: 124 when
//!                                it was killed at its deadline, 128 when
//!                                a signal ended it
//! run-action/1 refused <reason>  nothing ran
//! run-action/1 failed <reason>   it ran (or tried to) and failed
//! ```
//!
//! The exit code of the helper is the action's own code after `done`, else
//! 1; it never exits 126 or 127, which belong to `pkexec`.

use std::fmt;

/// The first word of every status line: the protocol and its version.
pub const PREFIX: &str = "run-action/1";

/// The largest exit code of an action (`done <n>`): 126 and above belong to
/// `pkexec` and to the shell.
pub const MAX_DONE: u8 = 125;

/// The largest `after` index a line can carry (an action has few).
pub const MAX_AFTER_INDEX: usize = 64;

/// `after <i> 124`: the step was killed at its deadline (`timeout(1)`'s
/// code). Never a bare `timeout`: the action itself already ran.
pub const AFTER_TIMEOUT: u8 = 124;

/// `after <i> 128`: a signal ended the step.
pub const AFTER_SIGNAL: u8 = 128;

macro_rules! words {
    ($(#[$doc:meta])* $name:ident { $($(#[$vdoc:meta])* $variant:ident => $word:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name {
            $($(#[$vdoc])* $variant),+
        }

        impl $name {
            /// Every word, in the order of the standard's table.
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            /// The word the line carries.
            pub fn word(self) -> &'static str {
                match self {
                    $($name::$variant => $word),+
                }
            }

            /// The value a word names.
            pub fn from_word(word: &str) -> Option<Self> {
                match word {
                    $($word => Some($name::$variant),)+
                    _ => None,
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.word())
            }
        }
    };
}

words!(
    /// Why the helper refused before running anything. A closed list: the
    /// app maps each word to its own message.
    Refusal {
        /// The command line is not the helper's grammar.
        Argv => "argv",
        /// `argv[0]` or `/proc/self/exe` is not the installed path.
        Exe => "exe",
        /// The helper does not run as root.
        Uid => "uid",
        /// A descriptor it was handed stays open across `exec`.
        Fds => "fds",
        /// The resource limits could not be fixed.
        Limits => "limits",
        /// A signal is ignored or blocked.
        Signals => "signals",
        /// No page of that app and id in a root location.
        PageMissing => "page-missing",
        /// Two pages of one tier answer to that app and id.
        Duplicate => "duplicate",
        /// A file could not be read the checked way.
        Unreadable => "unreadable",
        /// `argv1` does not say what the page's outcome is.
        Outcome => "outcome",
        /// `<digest16>` is not the digest of what would run.
        Digest => "digest",
        /// The action is not a root action the page declares.
        Action => "action",
        /// An input value does not bind to the declared type.
        Input => "input",
        /// The standard input is malformed, too big or too slow.
        Stdin => "stdin",
        /// An older version than one already seen.
        Replay => "replay",
        /// The page is revoked and no pin records that reason.
        Revoked => "revoked",
        /// A reserved app id.
        Reserved => "reserved",
        /// Another change holds the trust lock.
        Busy => "busy",
        /// `settings-trust.json` is invalid or unknown.
        TrustFile => "trust-file",
        /// The serials store is invalid or could not be written.
        State => "state",
        /// A kind of action a later Settings runs as root.
        Later => "later",
        /// An interpreter outside the closed list.
        Interpreter => "interpreter",
        /// A script that is not what its declaration says.
        Script => "script",
        /// A companion that does not match its digest.
        Companion => "companion",
        /// A copy's folder is taken by the other kind of page.
        Collision => "collision",
    }
);

/// Why a run failed after it started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Failure {
    /// The program could not be started.
    Spawn,
    /// A read or a write the helper needed failed.
    Io,
    /// The child died of a signal.
    ChildSignal,
    /// The child exited with a code in `126..=255`, which `done` cannot
    /// carry.
    Child(u8),
}

impl Failure {
    /// The word the line carries (`spawn`, `io`, `child-signal`,
    /// `child-130`).
    pub fn word(self) -> String {
        match self {
            Failure::Spawn => "spawn".to_string(),
            Failure::Io => "io".to_string(),
            Failure::ChildSignal => "child-signal".to_string(),
            Failure::Child(code) => format!("child-{code}"),
        }
    }

    /// The failure a word names.
    pub fn from_word(word: &str) -> Option<Self> {
        match word {
            "spawn" => Some(Failure::Spawn),
            "io" => Some(Failure::Io),
            "child-signal" => Some(Failure::ChildSignal),
            _ => {
                let digits = word.strip_prefix("child-")?;
                let canonical =
                    !digits.starts_with('0') && digits.bytes().all(|b| b.is_ascii_digit());
                let code: u8 = digits.parse().ok().filter(|_| canonical)?;
                (code > MAX_DONE).then_some(Failure::Child(code))
            }
        }
    }
}

/// What a run of the helper came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Status {
    /// The action ran; the code is its own, at most [`MAX_DONE`]. For a
    /// verb, `Done(0)`.
    Done(u8),
    /// Killed at its `timeout`.
    Timeout,
    /// `after[index]` (a systemd unit) failed with `code`.
    After {
        /// Which entry of `after`.
        index: usize,
        /// Its exit code.
        code: u8,
    },
    /// Nothing ran.
    Refused(Refusal),
    /// It ran, or tried to, and failed.
    Failed(Failure),
}

/// A line that is not a status line of this protocol.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("not a run-action status line")]
pub struct NotStatus;

impl Status {
    /// The exit code of the helper for this status: the action's own code
    /// after `done`, else 1 (never 126 or 127).
    pub fn exit_code(&self) -> u8 {
        match self {
            Status::Done(code) => *code,
            _ => 1,
        }
    }

    /// The line, without its end of line.
    pub fn line(&self) -> String {
        match self {
            Status::Done(code) => format!("{PREFIX} done {code}"),
            Status::Timeout => format!("{PREFIX} timeout"),
            Status::After { index, code } => format!("{PREFIX} after {index} {code}"),
            Status::Refused(reason) => format!("{PREFIX} refused {reason}"),
            Status::Failed(reason) => format!("{PREFIX} failed {}", reason.word()),
        }
    }

    /// Reads one line (an end of line is tolerated, nothing else): exactly
    /// the shapes [`Status::line`] writes, numbers in canonical decimal.
    pub fn parse(line: &str) -> Result<Self, NotStatus> {
        let line = line.strip_suffix('\n').unwrap_or(line);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let rest = line
            .strip_prefix(PREFIX)
            .and_then(|rest| rest.strip_prefix(' '))
            .ok_or(NotStatus)?;
        let words: Vec<&str> = rest.split(' ').collect();
        let number = |text: &str, max: usize| -> Result<usize, NotStatus> {
            let canonical = !text.is_empty()
                && text.bytes().all(|b| b.is_ascii_digit())
                && (text == "0" || !text.starts_with('0'));
            text.parse::<usize>()
                .ok()
                .filter(|value| canonical && *value <= max)
                .ok_or(NotStatus)
        };
        Ok(match words.as_slice() {
            ["done", code] => Status::Done(number(code, usize::from(MAX_DONE))? as u8),
            ["timeout"] => Status::Timeout,
            ["after", index, code] => Status::After {
                index: number(index, MAX_AFTER_INDEX)?,
                code: number(code, 255)? as u8,
            },
            ["refused", reason] => Status::Refused(Refusal::from_word(reason).ok_or(NotStatus)?),
            ["failed", reason] => Status::Failed(Failure::from_word(reason).ok_or(NotStatus)?),
            _ => return Err(NotStatus),
        })
    }

    /// The status a helper's standard output ends with: its last
    /// non-empty line, when that is a status line. Anything the child
    /// wrote before it is not trusted, so only the last line counts; the
    /// helper never forwards a child's output, so it is also the only one.
    pub fn from_output(stdout: &[u8]) -> Option<Self> {
        let text = std::str::from_utf8(stdout).ok()?;
        let last = text.lines().rev().find(|line| !line.is_empty())?;
        Self::parse(last).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of `status.psv`: `id|line|parsed|exit`.
    struct Row {
        id: String,
        line: String,
        parsed: String,
        exit: String,
    }

    fn rows() -> Vec<Row> {
        let table = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/vectors/actions/status.psv"
        ));
        table
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(|line| {
                let cells: Vec<&str> = line.split('|').collect();
                assert_eq!(cells.len(), 4, "{line}");
                Row {
                    id: cells[0].to_string(),
                    line: cells[1].to_string(),
                    parsed: cells[2].to_string(),
                    exit: cells[3].to_string(),
                }
            })
            .collect()
    }

    fn describe(status: &Status) -> String {
        match status {
            Status::Done(code) => format!("done {code}"),
            Status::Timeout => "timeout".into(),
            Status::After { index, code } => format!("after {index} {code}"),
            Status::Refused(reason) => format!("refused {reason}"),
            Status::Failed(reason) => format!("failed {}", reason.word()),
        }
    }

    #[test]
    fn the_status_vectors_hold() {
        let rows = rows();
        assert!(rows.len() >= 40, "{}", rows.len());
        for row in rows {
            let parsed = Status::parse(&row.line);
            if row.parsed == "invalid" {
                assert_eq!(parsed, Err(NotStatus), "{}: {:?}", row.id, row.line);
                assert_eq!(row.exit, "-", "{}", row.id);
                continue;
            }
            let status = parsed.unwrap_or_else(|_| panic!("{}: {:?}", row.id, row.line));
            assert_eq!(describe(&status), row.parsed, "{}", row.id);
            assert_eq!(status.exit_code().to_string(), row.exit, "{}", row.id);
            assert_eq!(status.line(), row.line, "{}: round trip", row.id);
        }
    }

    #[test]
    fn every_refusal_and_failure_word_round_trips() {
        for reason in Refusal::ALL {
            assert_eq!(Refusal::from_word(reason.word()), Some(*reason));
            let status = Status::Refused(*reason);
            assert_eq!(Status::parse(&status.line()), Ok(status));
            assert_eq!(status.exit_code(), 1);
        }
        for reason in [
            Failure::Spawn,
            Failure::Io,
            Failure::ChildSignal,
            Failure::Child(126),
            Failure::Child(255),
        ] {
            assert_eq!(Failure::from_word(&reason.word()), Some(reason));
        }
        for bad in [
            "child-125",
            "child-0",
            "child-256",
            "child-0126",
            "child-",
            "child--1",
            "Spawn",
        ] {
            assert_eq!(Failure::from_word(bad), None, "{bad}");
        }
        assert_eq!(Refusal::ALL.len(), 25);
    }

    #[test]
    fn the_helper_never_exits_126_or_127() {
        for code in 0..=MAX_DONE {
            assert_eq!(Status::Done(code).exit_code(), code);
        }
        assert!(Status::parse("run-action/1 done 126").is_err());
        assert!(Status::parse("run-action/1 done 127").is_err());
    }

    #[test]
    fn only_the_last_line_of_the_output_counts() {
        assert_eq!(
            Status::from_output(b"run-action/1 done 0\nrun-action/1 refused argv\n"),
            Some(Status::Refused(Refusal::Argv))
        );
        assert_eq!(
            Status::from_output(b"run-action/1 done 3\n"),
            Some(Status::Done(3))
        );
        assert_eq!(Status::from_output(b"run-action/1 done 0\nnoise\n"), None);
        assert_eq!(Status::from_output(b""), None);
        assert_eq!(Status::from_output(&[0xff, 0xfe]), None);
        assert_eq!(
            Status::from_output(b"run-action/1 timeout\n\n"),
            Some(Status::Timeout)
        );
    }
}
