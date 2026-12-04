//! The shared XDG rule: `hyprnux-settings` and the store resolve their
//! base directories (`$XDG_CONFIG_HOME`, `$XDG_STATE_HOME`,
//! `$XDG_DATA_HOME`, `$XDG_CACHE_HOME`) and lists (`$XDG_DATA_DIRS`,
//! `$XDG_CONFIG_DIRS`) through it, so their files and this crate's can't
//! land in different folders. Resolved per the XDG Base Directory spec: a
//! value that is unset, empty or relative is ignored and the default
//! applies. [`base_dir`] and [`dir_list`] are the two pure rules.

#[cfg(unix)]
use std::ffi::CStr;
use std::ffi::OsStr;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// `XDG_CONFIG_HOME`.
pub const CONFIG_HOME_ENV: &str = "XDG_CONFIG_HOME";
/// `XDG_STATE_HOME`.
pub const STATE_HOME_ENV: &str = "XDG_STATE_HOME";
/// `XDG_DATA_HOME`.
pub const DATA_HOME_ENV: &str = "XDG_DATA_HOME";
/// `XDG_CACHE_HOME`.
pub const CACHE_HOME_ENV: &str = "XDG_CACHE_HOME";
/// `XDG_DATA_DIRS`.
pub const DATA_DIRS_ENV: &str = "XDG_DATA_DIRS";
/// `XDG_CONFIG_DIRS`.
pub const CONFIG_DIRS_ENV: &str = "XDG_CONFIG_DIRS";

/// What `$XDG_CONFIG_HOME` defaults to under the home folder.
pub const CONFIG_HOME_SUFFIX: &str = ".config";
/// What `$XDG_STATE_HOME` defaults to under the home folder.
pub const STATE_HOME_SUFFIX: &str = ".local/state";
/// What `$XDG_DATA_HOME` defaults to under the home folder.
pub const DATA_HOME_SUFFIX: &str = ".local/share";
/// What `$XDG_CACHE_HOME` defaults to under the home folder.
pub const CACHE_HOME_SUFFIX: &str = ".cache";
/// What `$XDG_DATA_DIRS` defaults to (the spec's), `:`-separated.
pub const DEFAULT_DATA_DIRS: &str = "/usr/local/share:/usr/share";
/// What `$XDG_CONFIG_DIRS` defaults to (the spec's), `:`-separated.
pub const DEFAULT_CONFIG_DIRS: &str = "/etc/xdg";

/// The XDG base-directory rule: a value counts only when it is set,
/// non-empty and absolute (an empty path is never absolute).
pub fn usable(value: Option<&Path>) -> Option<&Path> {
    value.filter(|path| is_usable(path))
}

/// [`usable`]'s rule for one path: it counts only when absolute (an empty
/// path never is). The one place this crate tests it.
pub fn is_usable(path: &Path) -> bool {
    path.is_absolute()
}

/// The base directory for `value` (the variable as written) and `home`:
/// `value` when it is absolute (an empty path never is), else
/// `home/home_suffix` when `home` is absolute, else `None`.
pub fn base_dir(value: Option<&Path>, home: Option<&Path>, home_suffix: &str) -> Option<PathBuf> {
    usable(value)
        .map(Path::to_path_buf)
        .or_else(|| usable(home).map(|home| home.join(home_suffix)))
}

/// The home folder: `$HOME` when it is absolute, else the passwd entry's
/// (like `dirs::home_dir`, which also skips an empty `$HOME`, but a
/// relative one is skipped too). `None` when neither is known.
#[cfg(unix)]
pub fn home_dir() -> Option<PathBuf> {
    #[cfg(test)]
    if NO_HOME.get() {
        return None;
    }
    pick_home(std::env::var_os("HOME").map(PathBuf::from), passwd_home)
}

/// No home folder is known where there is no XDG: nothing of the system is read, no variable, no passwd entry.
#[cfg(not(unix))]
pub fn home_dir() -> Option<PathBuf> {
    None
}

/// [`home_dir`]'s rule, with the passwd lookup injected.
#[cfg(unix)]
fn pick_home(env: Option<PathBuf>, passwd: impl FnOnce() -> Option<PathBuf>) -> Option<PathBuf> {
    env.filter(|home| is_usable(home))
        .or_else(|| passwd().filter(|home| is_usable(home)))
}

/// This process's `$XDG_CONFIG_HOME` ([`base_dir`] over the environment).
pub fn config_home() -> Option<PathBuf> {
    from_env(CONFIG_HOME_ENV, CONFIG_HOME_SUFFIX)
}

/// This process's `$XDG_STATE_HOME` ([`base_dir`] over the environment).
pub fn state_home() -> Option<PathBuf> {
    from_env(STATE_HOME_ENV, STATE_HOME_SUFFIX)
}

/// This process's `$XDG_DATA_HOME` ([`base_dir`] over the environment).
pub fn data_home() -> Option<PathBuf> {
    from_env(DATA_HOME_ENV, DATA_HOME_SUFFIX)
}

/// This process's `$XDG_CACHE_HOME` ([`base_dir`] over the environment).
pub fn cache_home() -> Option<PathBuf> {
    from_env(CACHE_HOME_ENV, CACHE_HOME_SUFFIX)
}

/// This process's `$XDG_DATA_DIRS`, in order ([`dir_list`] over the
/// environment, defaulting to [`DEFAULT_DATA_DIRS`]).
#[cfg(unix)]
pub fn data_dirs() -> Vec<PathBuf> {
    dir_list(
        std::env::var_os(DATA_DIRS_ENV).as_deref(),
        DEFAULT_DATA_DIRS,
    )
}

/// No data folder is known where there is no XDG: the variable is not read.
#[cfg(not(unix))]
pub fn data_dirs() -> Vec<PathBuf> {
    Vec::new()
}

/// The XDG base-directory list rule: `value` (the variable as written)
/// split on `:`, empty and relative entries dropped ([`is_usable`]), in
/// order. `default` (also `:`-separated) applies when `value` is unset or
/// yields no usable entry.
pub fn dir_list(value: Option<&OsStr>, default: &str) -> Vec<PathBuf> {
    let split = |value: &OsStr| -> Vec<PathBuf> {
        std::env::split_paths(value)
            .filter(|path| is_usable(path))
            .collect()
    };
    Some(split(value.unwrap_or_default()))
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| split(OsStr::new(default)))
}

#[cfg(unix)]
fn from_env(var: &str, home_suffix: &str) -> Option<PathBuf> {
    #[cfg(test)]
    if NO_HOME.get() {
        return None;
    }
    let value = std::env::var_os(var).map(PathBuf::from);
    base_dir(value.as_deref(), home_dir().as_deref(), home_suffix)
}

/// No base folder is known where there is no XDG: the variables are not read.
#[cfg(not(unix))]
fn from_env(_var: &str, _home_suffix: &str) -> Option<PathBuf> {
    None
}

#[cfg(all(test, unix))]
thread_local! {
    /// [`without_home`]'s flag, for the calling test thread only.
    static NO_HOME: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f` as a session with no home folder and no XDG base variable
/// would (no `$HOME`, no passwd home, nothing in `$XDG_*_HOME`): every
/// base directory here is `None`, on this test thread only, without
/// touching the environment other tests share.
#[cfg(all(test, unix))]
pub(crate) fn without_home<T>(f: impl FnOnce() -> T) -> T {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            NO_HOME.set(false);
        }
    }
    NO_HOME.set(true);
    let _reset = Reset;
    f()
}

/// The current user's home folder from the passwd database.
#[cfg(unix)]
fn passwd_home() -> Option<PathBuf> {
    let mut buffer = vec![0u8; 4096];
    loop {
        // SAFETY: `passwd` is plain data getpwuid_r fills in; every pointer
        // it sets points into `buffer`, which outlives their use below.
        let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
        let mut result: *mut libc::passwd = std::ptr::null_mut();
        let status = unsafe {
            libc::getpwuid_r(
                libc::getuid(),
                &mut entry,
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                &mut result,
            )
        };
        if status == libc::ERANGE && buffer.len() < 1 << 20 {
            buffer.resize(buffer.len() * 2, 0);
            continue;
        }
        if status != 0 || result.is_null() || entry.pw_dir.is_null() {
            return None;
        }
        // SAFETY: a non-null `pw_dir` is a NUL-terminated string in `buffer`.
        let dir = unsafe { CStr::from_ptr(entry.pw_dir) };
        return Some(PathBuf::from(OsStr::from_bytes(dir.to_bytes())));
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    const HOME: &str = "/home/someone";

    fn config(value: Option<&str>) -> Option<PathBuf> {
        base_dir(
            value.map(Path::new),
            Some(Path::new(HOME)),
            CONFIG_HOME_SUFFIX,
        )
    }

    #[test]
    fn usable_filters_the_value_as_written() {
        assert_eq!(usable(None), None);
        assert_eq!(usable(Some(Path::new(""))), None);
        assert_eq!(usable(Some(Path::new("rel/dir"))), None);
        assert_eq!(usable(Some(Path::new("./config"))), None);
        assert_eq!(
            usable(Some(Path::new("/srv/cfg"))),
            Some(Path::new("/srv/cfg"))
        );
        assert!(!is_usable(Path::new("")));
        assert!(!is_usable(Path::new("rel/dir")));
        assert!(!is_usable(Path::new("./config")));
        assert!(is_usable(Path::new("/srv/cfg")));
    }

    #[test]
    fn only_an_absolute_value_counts() {
        let default = Some(PathBuf::from("/home/someone/.config"));
        assert_eq!(config(None), default);
        assert_eq!(config(Some("")), default);
        assert_eq!(config(Some("rel/dir")), default);
        assert_eq!(config(Some("/srv/cfg")), Some(PathBuf::from("/srv/cfg")));
        assert_eq!(config(Some("/srv/cfg/")), Some(PathBuf::from("/srv/cfg")));
        assert_eq!(
            base_dir(
                Some(Path::new("")),
                Some(Path::new(HOME)),
                STATE_HOME_SUFFIX
            ),
            Some(PathBuf::from("/home/someone/.local/state"))
        );
    }

    #[test]
    fn a_relative_or_unknown_home_gives_no_default() {
        for home in [None, Some(Path::new("")), Some(Path::new("rel/home"))] {
            assert_eq!(base_dir(None, home, CONFIG_HOME_SUFFIX), None);
            assert_eq!(
                base_dir(Some(Path::new("")), home, CONFIG_HOME_SUFFIX),
                None
            );
            assert_eq!(
                base_dir(Some(Path::new("/srv/cfg")), home, CONFIG_HOME_SUFFIX),
                Some(PathBuf::from("/srv/cfg"))
            );
        }
    }

    #[test]
    fn an_empty_or_relative_home_falls_back_to_passwd() {
        let passwd = || Some(PathBuf::from("/home/pw"));
        assert_eq!(
            pick_home(Some(HOME.into()), passwd),
            Some(PathBuf::from(HOME))
        );
        for env in [None, Some(PathBuf::new()), Some(PathBuf::from("rel/home"))] {
            assert_eq!(pick_home(env, passwd), Some(PathBuf::from("/home/pw")));
        }
        assert_eq!(pick_home(Some("rel".into()), || Some("rel".into())), None);
        assert_eq!(pick_home(None, || None), None);
    }

    fn list(value: Option<&str>) -> Vec<PathBuf> {
        dir_list(value.map(OsStr::new), DEFAULT_DATA_DIRS)
    }

    fn paths(values: &[&str]) -> Vec<PathBuf> {
        values.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn a_dir_list_keeps_its_absolute_entries_in_order() {
        assert_eq!(list(Some("/a:/b/c:/d")), paths(&["/a", "/b/c", "/d"]));
        assert_eq!(list(Some("/a:/a")), paths(&["/a", "/a"]));
        assert_eq!(list(Some("/solo")), paths(&["/solo"]));
    }

    #[test]
    fn a_dir_list_drops_empty_and_relative_entries() {
        assert_eq!(list(Some("/a::rel/dir:./x:/b:")), paths(&["/a", "/b"]));
        assert_eq!(list(Some(":/a")), paths(&["/a"]));
    }

    #[test]
    fn a_dir_list_with_nothing_usable_takes_the_default() {
        let default = paths(&["/usr/local/share", "/usr/share"]);
        for value in [None, Some(""), Some(":"), Some("rel"), Some("rel:./x:")] {
            assert_eq!(list(value), default, "{value:?}");
        }
        assert_eq!(
            dir_list(Some(OsStr::new("rel")), DEFAULT_CONFIG_DIRS),
            paths(&[DEFAULT_CONFIG_DIRS])
        );
    }

    #[test]
    fn a_dir_list_keeps_a_non_utf8_absolute_entry() {
        let raw = OsStr::from_bytes(b"/a\xff:/b");
        assert_eq!(
            dir_list(Some(raw), DEFAULT_DATA_DIRS),
            vec![PathBuf::from(OsStr::from_bytes(b"/a\xff")), "/b".into()]
        );
    }

    #[test]
    fn the_data_home_is_the_base_dir_rule_under_local_share() {
        let data = |value: Option<&str>| {
            base_dir(
                value.map(Path::new),
                Some(Path::new(HOME)),
                DATA_HOME_SUFFIX,
            )
        };
        let default = Some(PathBuf::from("/home/someone/.local/share"));
        assert_eq!(data(None), default);
        assert_eq!(data(Some("")), default);
        assert_eq!(data(Some("rel/dir")), default);
        assert_eq!(data(Some("/srv/data")), Some(PathBuf::from("/srv/data")));
        assert_eq!(DATA_HOME_ENV, "XDG_DATA_HOME");
        assert_eq!(DATA_DIRS_ENV, "XDG_DATA_DIRS");
    }

    /// [`without_home`]: every base directory is unknown on this thread,
    /// and known again after.
    #[test]
    fn without_home_no_base_directory_is_known() {
        without_home(|| {
            assert_eq!(home_dir(), None);
            assert_eq!(config_home(), None);
            assert_eq!(state_home(), None);
            assert_eq!(data_home(), None);
            assert_eq!(cache_home(), None);
        });
        assert!(!NO_HOME.get());
    }
}
