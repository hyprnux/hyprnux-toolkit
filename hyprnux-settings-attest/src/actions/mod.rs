//! The pure model of a declared action: what Settings,
//! the root helper `run-action` and the signing service's worker all agree
//! on, with no I/O, so one vector table checks all three.
//!
//! - [`decl`]: the typed model of an action and its executors, every
//!   object closed;
//! - [`inputs`]: the typed inputs, bound and checked, on the vector table
//!   `tests/vectors/actions/inputs.json`;
//! - [`pattern`]: the `text` input's `pattern` subset;
//! - [`argv`]: the root helper's command line, written by the
//!   app and parsed by the helper with the same grammar;
//! - [`root_rules`]: what may run as root, checked by the app,
//!   by `--check-manifests`, by the helper before anything is accepted and
//!   again before a run.

pub mod argv;
pub mod decl;
pub mod inputs;
pub mod pattern;
pub mod root_rules;

/// The interpreters a declared script or an external provider may run
/// under: a closed list of absolute paths.
pub const INTERPRETERS: &[&str] = &["/usr/bin/sh", "/usr/bin/bash", "/usr/bin/python3"];

/// `name` as one of [`INTERPRETERS`]' own strings, if it is one.
pub fn interpreter(name: &str) -> Option<&'static str> {
    INTERPRETERS.iter().copied().find(|known| *known == name)
}

/// The first bytes of an ELF program: what a script with no interpreter
/// must start with.
pub const ELF_MAGIC: &[u8; 4] = b"\x7fELF";

/// The largest script or companion file the root helper checks and runs
/// (the size cap of a program file): 64 MiB.
pub const MAX_CHECKED_FILE: u64 = crate::page::PROGRAM_CAP;

/// The longest `timeout` a `program` or a `script` may declare, in seconds.
pub const MAX_TIMEOUT: u64 = 600;

/// The seconds a script may run when it declares no `timeout`.
pub const DEFAULT_TIMEOUT: u64 = 30;

/// The longest inline script: 16 KiB.
pub const MAX_INLINE: usize = 16 << 10;
