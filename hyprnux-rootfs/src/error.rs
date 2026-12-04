//! The error every primitive returns.

use std::fmt;

/// Why a primitive stopped: a line for stderr (never a secret). A helper
/// turns it into its own failure with its "anything else" exit code (1),
/// or another code where it says so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    /// What happened, for stderr.
    pub msg: String,
}

impl Error {
    /// A failure.
    pub fn new(msg: impl Into<String>) -> Self {
        Error { msg: msg.into() }
    }

    /// A system call that failed while doing `what`.
    pub fn io(what: impl fmt::Display, errno: rustix::io::Errno) -> Self {
        Error::new(format!("{what}: {errno}"))
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.msg)
    }
}

/// The result of every primitive.
pub type R<T> = Result<T, Error>;
