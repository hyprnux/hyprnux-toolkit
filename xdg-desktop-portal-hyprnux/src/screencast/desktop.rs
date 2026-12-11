//! The readable name and icon of an app, from its desktop file, for the
//! control interface to show next to an app id. Read only, bounded, and only
//! for an app id that is a plain desktop file id.
//!
//! Which folders are read depends on whose id it is. The one desktop file
//! that belongs to an installed Flatpak app is the one its installation
//! exports; a file of the same name in a folder an app may write to (the
//! user's `applications` folder, with the right permission) would put
//! another name and icon on the card. So an id that is an installed Flatpak
//! app is read from the exports of the installations that hold it and from
//! nowhere else. Any other id is read from the system folders first and the
//! user's own folder last, so a file dropped there never hides a system one.

use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use crate::decision::is_trusted_app_id;
use crate::wire::clean_text;

/// Biggest desktop file read; a bigger one is ignored.
const MAX_DESKTOP_FILE: u64 = 64 * 1024;
const MAX_NAME: usize = 128;
const MAX_ICON: usize = 256;
/// The system-wide Flatpak installation (the user's one is
/// `$XDG_DATA_HOME/flatpak`).
const SYSTEM_FLATPAK: &str = "/var/lib/flatpak";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub icon: String,
}

/// One Flatpak installation: the folder with a folder per installed app, and
/// the folder its desktop files are exported to.
#[derive(Clone, Debug)]
struct Installation {
    apps: PathBuf,
    exports: PathBuf,
}

impl Installation {
    fn at(root: &Path) -> Self {
        Self {
            apps: root.join("app"),
            exports: root.join("exports/share/applications"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Lookup {
    /// `applications` in each `$XDG_DATA_DIRS` folder, in order.
    system: Vec<PathBuf>,
    /// `$XDG_DATA_HOME/applications`, read after the system ones.
    user: Option<PathBuf>,
    installations: Vec<Installation>,
}

impl Lookup {
    pub fn from_env() -> Self {
        let home = hyprnux_appearance::xdg::data_home();
        let mut installations = vec![Installation::at(Path::new(SYSTEM_FLATPAK))];
        if let Some(home) = &home {
            installations.push(Installation::at(&home.join("flatpak")));
        }
        Self {
            system: hyprnux_appearance::xdg::data_dirs()
                .into_iter()
                .map(|dir| dir.join("applications"))
                .collect(),
            user: home.map(|home| home.join("applications")),
            installations,
        }
    }

    /// Only these folders, in this order, and no Flatpak installation.
    #[cfg(test)]
    pub fn with_dirs(dirs: Vec<PathBuf>) -> Self {
        Self {
            system: dirs,
            user: None,
            installations: Vec::new(),
        }
    }

    /// The layout of [`Lookup::from_env`] over the folders given: the system
    /// folders, the user's folder, the roots of the Flatpak installations.
    #[cfg(test)]
    pub fn with_layout(
        system: Vec<PathBuf>,
        user: Option<PathBuf>,
        flatpak_roots: &[PathBuf],
    ) -> Self {
        Self {
            system,
            user,
            installations: flatpak_roots
                .iter()
                .map(|root| Installation::at(root.as_path()))
                .collect(),
        }
    }

    /// The entry of `<app_id>.desktop`, `None` when there is none or the id
    /// is not a plain one.
    pub fn find(&self, app_id: &str) -> Option<Entry> {
        if !is_trusted_app_id(app_id) {
            return None;
        }
        let file = format!("{app_id}.desktop");
        let holders: Vec<&Installation> = self
            .installations
            .iter()
            .filter(|installation| installation.apps.join(app_id).is_dir())
            .collect();
        if !holders.is_empty() {
            return holders
                .iter()
                .find_map(|installation| read_entry(&installation.exports.join(&file)));
        }
        self.system
            .iter()
            .chain(self.user.iter())
            .find_map(|dir| read_entry(&dir.join(&file)))
    }
}

/// The entry of one desktop file: a regular file only (a named pipe put in
/// the folder never blocks the reader), at most [`MAX_DESKTOP_FILE`] bytes
/// read. `None` when it is missing, unreadable or has no name.
fn read_entry(path: &Path) -> Option<Entry> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_DESKTOP_FILE).read_to_end(&mut bytes).ok()?;
    parse(&String::from_utf8_lossy(&bytes))
}

/// The `Name` and `Icon` of the `[Desktop Entry]` group. `None` without a
/// name. The plain key only: no translation is looked up.
pub fn parse(text: &str) -> Option<Entry> {
    let mut in_entry = false;
    let mut name = None;
    let mut icon = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
        } else if in_entry {
            if let Some(value) = line.strip_prefix("Name=") {
                name.get_or_insert_with(|| clean_text(value, MAX_NAME));
            } else if let Some(value) = line.strip_prefix("Icon=") {
                icon = clean_text(value, MAX_ICON);
            }
        }
    }
    name.filter(|n| !n.is_empty())
        .map(|name| Entry { name, icon })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyprnux_appearance::testing::ScratchDir;
    use std::fs;

    #[test]
    fn name_and_icon_come_from_the_desktop_entry_group_only() {
        let text = "[Desktop Entry]\nName=Recorder\nName[fr]=Enregistreur\n\
                    Icon=org.example.Recorder\n\n[Desktop Action x]\nName=Other\nIcon=other\n";
        assert_eq!(
            parse(text),
            Some(Entry {
                name: "Recorder".to_string(),
                icon: "org.example.Recorder".to_string()
            })
        );
    }

    #[test]
    fn no_name_means_no_entry_and_text_is_cleaned() {
        assert_eq!(parse("[Desktop Entry]\nIcon=x\n"), None);
        assert_eq!(parse("Name=Outside\n"), None);
        assert_eq!(parse("[Desktop Entry]\nName=\n"), None);
        let entry = parse("[Desktop Entry]\nName=A\u{1b}[31mB\nIcon=\u{7}i\n").unwrap();
        assert_eq!(entry.name, "A[31mB");
        assert_eq!(entry.icon, "i");
        let long = format!("[Desktop Entry]\nName={}\n", "n".repeat(1000));
        assert_eq!(parse(&long).unwrap().name.len(), MAX_NAME);
    }

    #[test]
    fn lookup_reads_the_first_dir_that_has_the_file_and_refuses_odd_ids() {
        let scratch = ScratchDir::new("desktop-lookup");
        let first = scratch.path().join("first");
        let second = scratch.path().join("second");
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        fs::write(second.join("a.b.desktop"), "[Desktop Entry]\nName=Second\n").unwrap();
        fs::write(first.join("c.d.desktop"), "[Desktop Entry]\nName=First\n").unwrap();
        fs::write(second.join("c.d.desktop"), "[Desktop Entry]\nName=Hidden\n").unwrap();
        fs::write(
            scratch.path().join("secret.desktop"),
            "[Desktop Entry]\nName=Escaped\n",
        )
        .unwrap();
        let lookup = Lookup::with_dirs(vec![first, second]);
        assert_eq!(lookup.find("a.b").unwrap().name, "Second");
        assert_eq!(lookup.find("c.d").unwrap().name, "First");
        assert_eq!(lookup.find("missing"), None);
        assert_eq!(lookup.find(""), None);
        assert_eq!(lookup.find("../secret"), None);
    }

    #[test]
    fn a_huge_desktop_file_is_cut_not_trusted() {
        let scratch = ScratchDir::new("desktop-huge");
        let dir = scratch.path().to_path_buf();
        let mut text = String::from("[Desktop Entry]\n");
        text.push_str(&"#".repeat(MAX_DESKTOP_FILE as usize));
        text.push_str("\nName=Too late\n");
        fs::write(dir.join("big.app.desktop"), text).unwrap();
        assert_eq!(Lookup::with_dirs(vec![dir]).find("big.app"), None);
    }

    /// A desktop file named `name` at `dir/<file>`, the folder made.
    fn put(dir: &Path, file: &str, name: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(file), format!("[Desktop Entry]\nName={name}\n")).unwrap();
    }

    #[test]
    fn the_users_folder_is_read_after_the_system_ones() {
        let scratch = ScratchDir::new("desktop-user-last");
        let system = scratch.path().join("system");
        let user = scratch.path().join("user");
        put(&user, "a.b.desktop", "Planted");
        put(&system, "a.b.desktop", "System");
        put(&user, "own.app.desktop", "Own");
        let lookup = Lookup::with_layout(vec![system], Some(user), &[]);
        assert_eq!(lookup.find("a.b").unwrap().name, "System");
        assert_eq!(lookup.find("own.app").unwrap().name, "Own");
        assert_eq!(lookup.find("nowhere.app"), None);
    }

    #[test]
    fn an_installed_flatpak_app_is_read_from_the_exports_only() {
        let scratch = ScratchDir::new("desktop-flatpak");
        let root = scratch.path().join("flatpak");
        let system = scratch.path().join("system");
        let user = scratch.path().join("user");
        let exports = root.join("exports/share/applications");
        fs::create_dir_all(root.join("app/org.real.App")).unwrap();
        fs::create_dir_all(root.join("app/org.cli.Tool")).unwrap();
        put(&exports, "org.real.App.desktop", "Real");
        for dir in [&system, &user] {
            put(dir, "org.real.App.desktop", "Planted");
            put(dir, "org.cli.Tool.desktop", "Planted");
        }
        put(&user, "org.host.App.desktop", "Host");
        let lookup = Lookup::with_layout(vec![system], Some(user), &[root]);
        assert_eq!(lookup.find("org.real.App").unwrap().name, "Real");
        // Installed but exporting no desktop file: no name, never another
        // folder's file of that name.
        assert_eq!(lookup.find("org.cli.Tool"), None);
        // Not an installed Flatpak app: the usual folders.
        assert_eq!(lookup.find("org.host.App").unwrap().name, "Host");
    }

    #[test]
    fn a_flatpak_app_is_read_from_the_installation_that_holds_it() {
        let scratch = ScratchDir::new("desktop-two-installations");
        let first = scratch.path().join("first");
        let second = scratch.path().join("second");
        fs::create_dir_all(second.join("app/org.real.App")).unwrap();
        put(&first.join("exports/share/applications"), "org.real.App.desktop", "Not here");
        put(&second.join("exports/share/applications"), "org.real.App.desktop", "Here");
        let lookup = Lookup::with_layout(vec![], None, &[first, second]);
        assert_eq!(lookup.find("org.real.App").unwrap().name, "Here");
    }

    #[test]
    fn a_named_pipe_in_place_of_a_desktop_file_is_skipped_without_blocking() {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        let scratch = ScratchDir::new("desktop-pipe");
        let first = scratch.path().join("first");
        let second = scratch.path().join("second");
        fs::create_dir_all(&first).unwrap();
        put(&second, "p.app.desktop", "Second");
        let pipe = CString::new(first.join("p.app.desktop").as_os_str().as_bytes()).unwrap();
        // SAFETY: `pipe` is a valid NUL-terminated path for the whole call.
        assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
        let lookup = Lookup::with_dirs(vec![first, second]);
        assert_eq!(lookup.find("p.app").unwrap().name, "Second");
    }
}
