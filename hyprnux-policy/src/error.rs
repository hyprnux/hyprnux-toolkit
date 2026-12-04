//! Why a locks file, or a candidate path, was refused.

use std::fmt;
use std::path::PathBuf;

use crate::schema::LeafType;
use crate::MAX_DEPTH;

/// Why reading the locks failed. Every variant carries `path`, the candidate
/// file the verdict is about; the filesystem variants also carry `at`, the
/// path component that failed (the file itself or one of its directories).
///
/// Any of these means "refuse": the caller never falls back to another
/// candidate, nor to "no locks".
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The candidate path is not absolute.
    PathNotAbsolute {
        /// The candidate path.
        path: PathBuf,
    },
    /// The candidate path holds an empty, `.` or `..` component, a trailing
    /// slash or a NUL byte.
    PathNotNormalized {
        /// The candidate path.
        path: PathBuf,
    },
    /// The candidate path is not a file below one of the trusted prefixes
    /// of the [`Trust`](crate::Trust) it was checked with (`/etc/` and
    /// `/usr/lib/` for a locks file, `/usr/share/hyprnux/settings.d/` for a
    /// Settings page).
    PathOutsidePrefixes {
        /// The candidate path.
        path: PathBuf,
        /// The prefixes that trust accepts, as built (no trailing slash).
        prefixes: Vec<PathBuf>,
    },
    /// A component of the path is a symbolic link.
    Symlink {
        /// The candidate path.
        path: PathBuf,
        /// The component that is a link.
        at: PathBuf,
    },
    /// A directory component of the path is not a directory.
    NotADirectory {
        /// The candidate path.
        path: PathBuf,
        /// The component that is not a directory.
        at: PathBuf,
    },
    /// The file is not a regular file (a directory, FIFO, socket or device).
    NotARegularFile {
        /// The candidate path.
        path: PathBuf,
    },
    /// A component cannot be read or searched by everyone: the system
    /// refused access, or its mode lacks the bit every reader needs (`o+x`
    /// on a directory, `o+r` on the file), so that root and an ordinary
    /// user reach the same verdict.
    PermissionDenied {
        /// The candidate path.
        path: PathBuf,
        /// The component that cannot be read or searched.
        at: PathBuf,
    },
    /// A component is not owned by the trusted owner (root).
    WrongOwner {
        /// The candidate path.
        path: PathBuf,
        /// The component with the wrong owner.
        at: PathBuf,
        /// Its owner.
        uid: u32,
        /// The owner required.
        expected: u32,
    },
    /// A component is writable by its group or by others.
    Writable {
        /// The candidate path.
        path: PathBuf,
        /// The writable component.
        at: PathBuf,
        /// Its permission bits.
        mode: u32,
    },
    /// Opening or reading a component failed for another reason.
    Io {
        /// The candidate path.
        path: PathBuf,
        /// The component that failed.
        at: PathBuf,
        /// The system error number.
        errno: i32,
    },
    /// The file is larger than its trust accepts ([`crate::MAX_FILE_SIZE`]
    /// for a locks file, [`crate::MAX_MANIFEST_SIZE`] for a Settings page).
    TooLarge {
        /// The candidate path.
        path: PathBuf,
        /// Its size, or the bytes read when it grew while being read.
        size: u64,
        /// The largest size accepted.
        limit: u64,
    },
    /// The file is not valid UTF-8 JSON (syntax, encoding or trailing data).
    InvalidJson {
        /// The candidate path.
        path: PathBuf,
        /// The parser's message.
        message: String,
        /// Line of the error, 1-based (0 when unknown).
        line: usize,
        /// Column of the error, 1-based (0 when unknown).
        column: usize,
    },
    /// Objects and arrays nest deeper than [`MAX_DEPTH`].
    TooDeep {
        /// The candidate path.
        path: PathBuf,
        /// Line of the container that goes too deep.
        line: usize,
        /// Column of the container that goes too deep.
        column: usize,
    },
    /// An object holds the same key twice.
    DuplicateKey {
        /// The candidate path.
        path: PathBuf,
        /// The repeated key, dotted from the root.
        key: String,
        /// Line of the second occurrence.
        line: usize,
        /// Column of the second occurrence.
        column: usize,
    },
    /// The top level, or a value where a branch of the schema is expected,
    /// is not an object.
    NotAnObject {
        /// The candidate path.
        path: PathBuf,
        /// The dotted key of the value (empty for the top level).
        key: String,
    },
    /// A key is not in the schema, as a leaf or as a branch.
    UnknownKey {
        /// The candidate path.
        path: PathBuf,
        /// The dotted key.
        key: String,
    },
    /// A locked value does not have the type the schema gives its key.
    WrongType {
        /// The candidate path.
        path: PathBuf,
        /// The dotted key.
        key: String,
        /// The type the schema requires.
        expected: LeafType,
    },
}

impl Error {
    /// A stable snake_case name for the variant (`"unknown_key"`, …), used
    /// by the test vectors and handy for logs.
    pub fn code(&self) -> &'static str {
        match self {
            Error::PathNotAbsolute { .. } => "path_not_absolute",
            Error::PathNotNormalized { .. } => "path_not_normalized",
            Error::PathOutsidePrefixes { .. } => "path_outside_prefixes",
            Error::Symlink { .. } => "symlink",
            Error::NotADirectory { .. } => "not_a_directory",
            Error::NotARegularFile { .. } => "not_a_regular_file",
            Error::PermissionDenied { .. } => "permission_denied",
            Error::WrongOwner { .. } => "wrong_owner",
            Error::Writable { .. } => "writable",
            Error::Io { .. } => "io",
            Error::TooLarge { .. } => "too_large",
            Error::InvalidJson { .. } => "invalid_json",
            Error::TooDeep { .. } => "too_deep",
            Error::DuplicateKey { .. } => "duplicate_key",
            Error::NotAnObject { .. } => "not_an_object",
            Error::UnknownKey { .. } => "unknown_key",
            Error::WrongType { .. } => "wrong_type",
        }
    }

    /// The candidate file the error is about.
    pub fn path(&self) -> &std::path::Path {
        match self {
            Error::PathNotAbsolute { path }
            | Error::PathNotNormalized { path }
            | Error::PathOutsidePrefixes { path, .. }
            | Error::Symlink { path, .. }
            | Error::NotADirectory { path, .. }
            | Error::NotARegularFile { path }
            | Error::PermissionDenied { path, .. }
            | Error::WrongOwner { path, .. }
            | Error::Writable { path, .. }
            | Error::Io { path, .. }
            | Error::TooLarge { path, .. }
            | Error::InvalidJson { path, .. }
            | Error::TooDeep { path, .. }
            | Error::DuplicateKey { path, .. }
            | Error::NotAnObject { path, .. }
            | Error::UnknownKey { path, .. }
            | Error::WrongType { path, .. } => path,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let p = self.path().display();
        match self {
            Error::PathNotAbsolute { .. } => write!(f, "{p}: the path is not absolute"),
            Error::PathNotNormalized { .. } => write!(
                f,
                "{p}: the path has an empty, \".\" or \"..\" part, or ends with a slash"
            ),
            Error::PathOutsidePrefixes { prefixes, .. } => write!(
                f,
                "{p}: it must be a file below {}",
                prefix_list(prefixes)
            ),
            Error::Symlink { at, .. } => {
                write!(f, "{p}: {} is a symbolic link, which is not allowed", at.display())
            }
            Error::NotADirectory { at, .. } => write!(f, "{p}: {} is not a directory", at.display()),
            Error::NotARegularFile { .. } => write!(f, "{p}: not a regular file"),
            Error::PermissionDenied { at, .. } => write!(
                f,
                "{p}: {} cannot be read by everyone (a directory needs o+x, the file o+r)",
                at.display()
            ),
            Error::WrongOwner { at, uid, expected, .. } => write!(
                f,
                "{p}: {} is owned by uid {uid}, it must be owned by uid {expected}",
                at.display()
            ),
            Error::Writable { at, mode, .. } => write!(
                f,
                "{p}: {} is writable by its group or others (mode {:04o})",
                at.display(),
                mode & 0o7777
            ),
            Error::Io { at, errno, .. } => write!(
                f,
                "{p}: cannot open or read {}: {}",
                at.display(),
                std::io::Error::from_raw_os_error(*errno)
            ),
            Error::TooLarge { size, limit, .. } => {
                write!(f, "{p}: the file is {size} bytes, the limit is {limit}")
            }
            Error::InvalidJson { message, .. } => write!(f, "{p}: not valid JSON: {message}"),
            Error::TooDeep { line, column, .. } => write!(
                f,
                "{p}: objects and arrays nest deeper than {MAX_DEPTH} levels (line {line}, column {column})"
            ),
            Error::DuplicateKey { key, line, column, .. } => write!(
                f,
                "{p}: the key \"{key}\" appears twice (line {line}, column {column})"
            ),
            Error::NotAnObject { key, .. } if key.is_empty() => {
                write!(f, "{p}: the top level must be a JSON object")
            }
            Error::NotAnObject { key, .. } => {
                write!(f, "{p}: \"{key}\" holds settings, it must be an object")
            }
            Error::UnknownKey { key, .. } => write!(f, "{p}: \"{key}\" is not a setting that can be locked"),
            Error::WrongType { key, expected, .. } => write!(
                f,
                "{p}: \"{key}\" must be {}",
                expected.description()
            ),
        }
    }
}

/// The prefixes as a reader sees them: each with its closing slash, joined
/// with "or" (`/etc/ or /usr/lib/`).
fn prefix_list(prefixes: &[PathBuf]) -> String {
    let named: Vec<String> = prefixes
        .iter()
        .map(|prefix| {
            let shown = prefix.display().to_string();
            format!("{}/", shown.trim_end_matches('/'))
        })
        .collect();
    named.join(" or ")
}

impl std::error::Error for Error {}
