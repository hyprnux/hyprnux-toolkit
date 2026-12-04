//! `rootfs`: the file primitives hyprnux-settings' root helpers
//! (`helpers/accounts-files`, `helpers/repos-files`) share.
//!
//! Every file is reached by descriptor: every directory is opened
//! `O_NOFOLLOW|O_DIRECTORY` from `/` down and checked with `fstat` against
//! a [`Rule`] (one copy of each trust rule: [`Rule::Trusted`] is
//! hyprnux-policy's `owned_and_not_writable`), every new file is
//! `O_CREAT|O_EXCL|O_NOFOLLOW`, every read `O_NOFOLLOW|O_NONBLOCK`, and the
//! one rename is `renameat2(RENAME_NOREPLACE)`. The library never starts a
//! process and never reads the environment.
//!
//! Who root is and where `/` is come from the helper, through [`Host`]: a
//! helper's own context implements it with uid and gid 0 and `/` in a
//! normal build, and with its test stand-ins only under its own
//! `cfg(test)`. This library has no test seam of its own outside its own
//! tests, so no release binary gets one from it.
//!
//! A failure is an [`Error`] (a line for stderr); each helper turns it
//! into its own failure with its "anything else" exit code (1).

mod error;
mod fsx;
mod host;

#[cfg(test)]
mod tests;

pub use error::{Error, R};
pub use fsx::{
    check_dir, copy_file, create_new, cstring, fill_new, fstat, list, open_dir_at, open_path,
    open_regular, open_root, random_hex, read_file, rename_noreplace, show, stat_at, unlink_file,
    write_new, write_own, Opened, Rule, DIR_FLAGS,
};
pub use host::{Host, Meta};
