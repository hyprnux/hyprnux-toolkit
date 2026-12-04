//! The one atomic file write every Hyprnux writer of a user file shares
//! (`appearance.json`, Settings' files): readers never see a half-written
//! file, a private file stays private, and a symlinked file (dotfiles)
//! stays a symlink.
//!
//! For the user's own files only: it follows symlinks, so a root or
//! `pkexec` write must never go through it.

#[cfg(unix)]
use std::fs;
use std::io;
#[cfg(unix)]
use std::io::Write;
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;
#[cfg(unix)]
use std::sync::atomic::{AtomicU64, Ordering};

/// Distinguishes the temp files of concurrent writes from one process.
#[cfg(unix)]
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Writes `content` to a temp file next to `path`'s final target (through
/// any symlinks), flushes it, renames it over the target, then flushes the
/// folder. The target keeps its permissions; its folder is created if it
/// doesn't exist yet. On any failure the temp file is removed and `path` is
/// left as it was.
#[cfg(unix)]
pub fn write_atomic(path: &Path, content: &[u8]) -> io::Result<()> {
    let target = follow_symlinks(path);
    let dir = match target.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.to_path_buf(),
        _ => PathBuf::from("."),
    };
    fs::create_dir_all(&dir)?;
    let name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());

    let existing = fs::metadata(&target).ok().map(|m| m.permissions());
    let (temp_path, mut file) = create_temp(&dir, &name, existing.as_ref())?;

    let written = (|| {
        file.write_all(content)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp_path, &target)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&temp_path);
        return written;
    }
    // Makes the rename itself durable; a failure here leaves a complete
    // file either way, so it isn't reported.
    if let Ok(dir) = fs::File::open(&dir) {
        let _ = dir.sync_all();
    }
    Ok(())
}

/// Where there is no unix file mode and no link to keep, the write is refused outright, before any call to the file
/// system: no folder is made, no temp file, no rename, and the error names no path. This crate's files are read-only
/// there (the program built from it only reads its embedded defaults).
#[cfg(not(unix))]
pub fn write_atomic(_path: &Path, _content: &[u8]) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "writing the appearance files is not supported on this system",
    ))
}

/// Creates the temp file for [`write_atomic`], never through a path that
/// already exists (`create_new`, so a planted symlink is stepped over), and
/// returns it empty with its final permissions already set, so content is
/// never written into a file wider than its target: an existing target's
/// mode is applied before any byte is written, the file being born `0600`
/// meanwhile; a new target has no mode to protect and gets the usual
/// `0666 & !umask`.
#[cfg(unix)]
fn create_temp(
    dir: &Path,
    name: &str,
    existing: Option<&fs::Permissions>,
) -> io::Result<(PathBuf, fs::File)> {
    use std::os::unix::fs::OpenOptionsExt;

    let birth_mode = if existing.is_some() { 0o600 } else { 0o666 };
    loop {
        let candidate = dir.join(format!(
            ".{name}.{}.{}.tmp",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(birth_mode)
            .open(&candidate)
        {
            Ok(file) => {
                if let Some(permissions) = existing {
                    if let Err(error) = file.set_permissions(permissions.clone()) {
                        drop(file);
                        let _ = fs::remove_file(&candidate);
                        return Err(error);
                    }
                }
                return Ok((candidate, file));
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
}

/// The file `path` finally points to, through any chain of symlinks (even
/// a dangling one): a rename over the link itself would replace it with a
/// plain file and cut it off from its dotfiles repository.
#[cfg(unix)]
fn follow_symlinks(path: &Path) -> PathBuf {
    let mut current = path.to_path_buf();
    // A symlink loop gives up where it is, like the kernel's own limit.
    for _ in 0..40 {
        match fs::read_link(&current) {
            Ok(target) if target.is_absolute() => current = target,
            Ok(target) => {
                current = current
                    .parent()
                    .map(|dir| dir.join(&target))
                    .unwrap_or(target)
            }
            Err(_) => break,
        }
    }
    current
}

#[cfg(all(test, not(unix)))]
mod refused_tests {
    use super::*;

    /// A write is refused with an error that names no path, and nothing is made: the folder it would have been
    /// written in is not there afterwards.
    #[test]
    fn a_write_is_refused_before_any_call_to_the_file_system() {
        let path = Path::new("hyprnux-appearance-refused-write/appearance.json");
        let error = write_atomic(path, b"{}").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Unsupported);
        assert!(!error
            .to_string()
            .contains("hyprnux-appearance-refused-write"));
        assert!(!Path::new("hyprnux-appearance-refused-write").exists());
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::ScratchDir;
    use std::os::unix::fs::{symlink, PermissionsExt};

    fn names_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn an_atomic_write_leaves_only_the_file() {
        let dir = ScratchDir::new("fs-atomic");
        let path = dir.path().join("sub").join("config.json");
        write_atomic(&path, b"{\"a\": 1}").unwrap();
        write_atomic(&path, b"{\"a\": 2}").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "{\"a\": 2}");
        assert_eq!(names_in(&dir.path().join("sub")), ["config.json"]);
    }

    #[test]
    fn a_failed_atomic_write_removes_its_temp_file() {
        let dir = ScratchDir::new("fs-atomic-fail");
        // The rename can't replace a folder.
        let path = dir.path().join("config.json");
        fs::create_dir(&path).unwrap();
        assert!(write_atomic(&path, b"{}").is_err());
        assert_eq!(names_in(dir.path()), ["config.json"]);
        assert!(path.is_dir());
    }

    #[test]
    fn an_atomic_write_keeps_the_permissions_and_the_symlink() {
        let dir = ScratchDir::new("fs-atomic-link");
        let real = dir.path().join("dotfiles").join("config.json");
        fs::create_dir_all(real.parent().unwrap()).unwrap();
        fs::write(&real, "{}").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
        let link = dir.path().join("config.json");
        symlink(&real, &link).unwrap();

        write_atomic(&link, b"{\"a\": 1}").unwrap();

        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read_to_string(&real).unwrap(), "{\"a\": 1}");
        let mode = fs::metadata(&real).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(names_in(real.parent().unwrap()), ["config.json"]);
    }

    #[test]
    fn a_relative_symlink_is_followed_from_its_own_folder() {
        let dir = ScratchDir::new("fs-atomic-relative");
        fs::create_dir(dir.path().join("dotfiles")).unwrap();
        symlink("dotfiles/config.json", dir.path().join("config.json")).unwrap();
        write_atomic(&dir.path().join("config.json"), b"{}").unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("dotfiles/config.json")).unwrap(),
            "{}"
        );
    }

    #[test]
    fn the_temp_file_has_the_targets_mode_before_any_byte_is_written() {
        let dir = ScratchDir::new("fs-atomic-temp-mode");
        for mode in [0o600, 0o640, 0o644] {
            let permissions = fs::Permissions::from_mode(mode);
            let (temp, file) = create_temp(dir.path(), "config.json", Some(&permissions)).unwrap();
            assert_eq!(file.metadata().unwrap().len(), 0);
            assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, mode);
            drop(file);
            fs::remove_file(temp).unwrap();
        }
        // A target that doesn't exist yet keeps the default for new files.
        let (temp, file) = create_temp(dir.path(), "new.json", None).unwrap();
        assert_eq!(file.metadata().unwrap().len(), 0);
        let mode = file.metadata().unwrap().permissions().mode() & 0o777;
        assert_eq!(mode & 0o600, 0o600);
        drop(file);
        fs::remove_file(temp).unwrap();
        assert!(names_in(dir.path()).is_empty());
    }

    #[test]
    fn a_private_file_stays_private_after_an_atomic_write() {
        let dir = ScratchDir::new("fs-atomic-private");
        let path = dir.path().join("secret.json");
        fs::write(&path, "{}").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();

        write_atomic(&path, b"{\"a\": 1}").unwrap();
        write_atomic(&path, b"{\"a\": 2}").unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "{\"a\": 2}");
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(names_in(dir.path()), ["secret.json"]);
    }

    #[test]
    fn a_temp_file_is_never_created_through_a_planted_symlink() {
        let dir = ScratchDir::new("fs-atomic-planted");
        let victim = dir.path().join("victim");
        fs::write(&victim, "keep").unwrap();
        // The next temp name is predictable (pid + counter): plant links on
        // a range of them; create_new must step over each, not follow it.
        let next = TEMP_COUNTER.load(Ordering::Relaxed);
        for n in next..next + 4 {
            let _ = symlink(
                &victim,
                dir.path()
                    .join(format!(".config.json.{}.{n}.tmp", std::process::id())),
            );
        }
        let (temp, file) = create_temp(dir.path(), "config.json", None).unwrap();
        drop(file);
        assert_eq!(fs::read_to_string(&victim).unwrap(), "keep");
        assert!(!fs::symlink_metadata(&temp)
            .unwrap()
            .file_type()
            .is_symlink());
        fs::remove_file(temp).unwrap();
    }
}
