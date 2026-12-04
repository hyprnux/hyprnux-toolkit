//! The crate's only file reads: the two `locale.conf` files of the
//! next-login baseline, at the paths the app gives. Everything else in
//! the crate works on text and values handed in.

use std::fs::{File, OpenOptions};
use std::io::Read;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use crate::baseline::Baseline;

/// The most a `locale.conf` may hold: a real one is a few lines, so a
/// larger file is not one and reads as absent.
const MAX_CONF_BYTES: u64 = 64 * 1024;

/// `O_NONBLOCK` (unix only, as the open's flags are), `0o4000` on the Linux
/// architectures below (the std has no name for it and the crate takes no
/// `libc`); 0, no flag, anywhere else, where the file's type is still checked
/// before the open.
#[cfg(unix)]
const O_NONBLOCK: i32 = if cfg!(all(
    target_os = "linux",
    any(
        target_arch = "x86",
        target_arch = "x86_64",
        target_arch = "arm",
        target_arch = "aarch64",
        target_arch = "riscv64"
    )
)) {
    0o4000
} else {
    0
};

/// Opens `path` for reading without ever waiting: on a FIFO a plain open
/// blocks until a writer shows up.
fn open_for_reading(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    options.custom_flags(O_NONBLOCK);
    options.open(path)
}

/// The text of a `locale.conf`, or `None` when `path` (links followed) is
/// not a regular file, holds more than [`MAX_CONF_BYTES`], is not UTF-8 or
/// cannot be read. The type is checked before the open (a FIFO would block
/// it; a device such as `/dev/zero` never ends) and again on the opened
/// file, in case the path changed in between; the read itself stops one
/// byte past the bound.
fn read_conf(path: &Path) -> Option<String> {
    if !std::fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let file = open_for_reading(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_CONF_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_CONF_BYTES {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// Reads the baseline: the account's `locale.conf` when it sets at least
/// one variable, else the system's; missing/unreadable both means an empty
/// baseline, and so does anything that is not a regular file of at most
/// 64 KiB (a FIFO, a directory, a device, a huge file). This is the
/// next-login environment, the one "auto" follows (never the process
/// environment). `account` is `None` when the app knows no account file to
/// read.
pub fn read_baseline(account: Option<&Path>, system: &Path) -> Baseline {
    let account = account
        .and_then(read_conf)
        .map(|text| Baseline::parse(&text))
        .unwrap_or_default();
    if !account.is_empty() {
        return account;
    }
    read_conf(system)
        .map(|text| Baseline::parse(&text))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Account conf present / empty / absent / not given.
    #[test]
    fn the_baseline_is_the_account_conf_when_it_sets_a_variable() {
        let dir = tempfile::tempdir().unwrap();
        let system = dir.path().join("system.conf");
        std::fs::write(&system, "LANG=fr_FR.UTF-8\nLC_MESSAGES=en_US.UTF-8\n").unwrap();
        let account = dir.path().join("account.conf");
        let messages = || {
            read_baseline(Some(&account), &system)
                .message_locale()
                .map(str::to_string)
        };
        // Absent: the system file.
        assert_eq!(messages().as_deref(), Some("en_US.UTF-8"));
        // Empty / comments only: still the system file.
        std::fs::write(&account, "# nothing\n").unwrap();
        assert_eq!(messages().as_deref(), Some("en_US.UTF-8"));
        // Present: replaces the system file entirely.
        std::fs::write(&account, "LANG=de_DE.UTF-8\n").unwrap();
        assert_eq!(messages().as_deref(), Some("de_DE.UTF-8"));
        // No account file to read: the system file.
        assert_eq!(
            read_baseline(None, &system).message_locale(),
            Some("en_US.UTF-8")
        );
    }

    #[test]
    fn missing_files_read_as_an_empty_baseline() {
        let dir = tempfile::tempdir().unwrap();
        let none = dir.path().join("none.conf");
        assert!(read_baseline(Some(&none), &none).is_empty());
        assert!(read_baseline(None, &none).is_empty());
    }

    /// `LANG=de_DE.UTF-8` then comment padding, `len` bytes in all.
    fn conf_of_len(len: usize) -> String {
        let head = "LANG=de_DE.UTF-8\n";
        format!("{head}{}", "#".repeat(len - head.len()))
    }

    fn lang(baseline: &Baseline) -> Option<String> {
        baseline.message_locale().map(str::to_string)
    }

    /// Runs `read_baseline(Some(path), path)` on a thread, and fails
    /// (after unblocking the thread through `unblock`) when it has not
    /// answered within the limit: a read that waits on a FIFO must fail
    /// the test, not hang the suite.
    fn read_within_limit(path: &Path, unblock: impl FnOnce()) -> Baseline {
        let (tx, rx) = std::sync::mpsc::channel();
        let owned = path.to_path_buf();
        std::thread::spawn(move || {
            let _ = tx.send(read_baseline(Some(&owned), &owned));
        });
        match rx.recv_timeout(std::time::Duration::from_secs(10)) {
            Ok(baseline) => baseline,
            Err(_) => {
                unblock();
                panic!("read_baseline waits on {}", path.display());
            }
        }
    }

    fn mkfifo(path: &Path) {
        let status = std::process::Command::new("mkfifo")
            .arg(path)
            .status()
            .expect("mkfifo runs");
        assert!(status.success());
    }

    /// A FIFO opened read-write never blocks: it stands for a writer.
    fn fifo_end(path: &Path) -> File {
        OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .unwrap()
    }

    #[test]
    fn a_symlink_to_a_regular_file_reads_as_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real.conf");
        std::fs::write(&real, "LANG=de_DE.UTF-8\n").unwrap();
        let link = dir.path().join("link.conf");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert_eq!(
            lang(&read_baseline(Some(&link), &dir.path().join("none"))).as_deref(),
            Some("de_DE.UTF-8")
        );
    }

    #[test]
    fn a_directory_or_a_link_to_one_reads_as_an_empty_baseline() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("sub");
        std::fs::create_dir(&sub).unwrap();
        let link = dir.path().join("link.conf");
        std::os::unix::fs::symlink(&sub, &link).unwrap();
        assert!(read_baseline(Some(&link), &sub).is_empty());
    }

    /// A broken account file does not hide the system one.
    #[test]
    fn an_account_conf_that_is_not_a_regular_file_falls_back_to_the_system_one() {
        let dir = tempfile::tempdir().unwrap();
        let system = dir.path().join("system.conf");
        std::fs::write(&system, "LANG=fr_FR.UTF-8\n").unwrap();
        let account = dir.path().join("account.conf");
        std::fs::create_dir(&account).unwrap();
        assert_eq!(
            lang(&read_baseline(Some(&account), &system)).as_deref(),
            Some("fr_FR.UTF-8")
        );
    }

    #[test]
    fn a_device_reads_as_an_empty_baseline() {
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join("zero.conf");
        std::os::unix::fs::symlink("/dev/zero", &link).unwrap();
        assert!(read_within_limit(&link, || {}).is_empty());
    }

    /// A FIFO nobody writes to: a plain open would wait for a writer.
    #[test]
    fn a_fifo_without_a_writer_reads_as_an_empty_baseline_without_waiting() {
        let dir = tempfile::tempdir().unwrap();
        let fifo = dir.path().join("fifo.conf");
        mkfifo(&fifo);
        let baseline = read_within_limit(&fifo, || {
            let _ = fifo_end(&fifo);
        });
        assert!(baseline.is_empty());
    }

    /// A FIFO that holds a valid `locale.conf` and has no writer left, so
    /// that a read of it would end at once with the text: it is still not
    /// read, directly or through a link. (While a writer is open, a
    /// non-blocking read fails instead of ending.)
    #[test]
    fn a_fifo_holding_a_conf_reads_as_an_empty_baseline() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let fifo = dir.path().join("fifo.conf");
        mkfifo(&fifo);
        let link = dir.path().join("link.conf");
        std::os::unix::fs::symlink(&fifo, &link).unwrap();
        // The keeper is a writer, so the plain open for reading and the
        // one for writing return at once; once it is gone no writer is left.
        let keeper = fifo_end(&fifo);
        let _reader = File::open(&fifo).unwrap();
        let mut writer = OpenOptions::new().write(true).open(&fifo).unwrap();
        writer.write_all(b"LANG=de_DE.UTF-8\n").unwrap();
        drop(writer);
        drop(keeper);
        let unblock = || {
            let _ = fifo_end(&fifo);
        };
        assert!(read_within_limit(&fifo, unblock).is_empty());
        assert!(read_within_limit(&link, unblock).is_empty());
    }

    #[test]
    fn a_conf_of_exactly_64_kib_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.conf");
        std::fs::write(&path, conf_of_len(64 * 1024)).unwrap();
        assert_eq!(
            lang(&read_baseline(Some(&path), &dir.path().join("none"))).as_deref(),
            Some("de_DE.UTF-8")
        );
    }

    #[test]
    fn a_conf_over_64_kib_reads_as_an_empty_baseline() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("huge.conf");
        std::fs::write(&path, conf_of_len(64 * 1024 + 1)).unwrap();
        assert!(read_baseline(Some(&path), &path).is_empty());
    }
}
