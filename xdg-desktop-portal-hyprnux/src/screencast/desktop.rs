//! The readable name and icon of an app, from its desktop file, for the
//! control interface to show next to an app id. Read only, bounded, and only
//! for an app id that is a plain desktop file id.

use std::fs::File;
use std::io::Read;
use std::path::PathBuf;

use crate::decision::is_trusted_app_id;
use crate::wire::clean_text;

/// Biggest desktop file read; a bigger one is ignored.
const MAX_DESKTOP_FILE: u64 = 64 * 1024;
const MAX_NAME: usize = 128;
const MAX_ICON: usize = 256;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub icon: String,
}

#[derive(Clone, Debug)]
pub struct Lookup {
    dirs: Vec<PathBuf>,
}

impl Lookup {
    /// `$XDG_DATA_HOME/applications`, then each `$XDG_DATA_DIRS` one.
    pub fn from_env() -> Self {
        let mut dirs = Vec::new();
        if let Some(home) = hyprnux_appearance::xdg::data_home() {
            dirs.push(home.join("applications"));
        }
        dirs.extend(
            hyprnux_appearance::xdg::data_dirs()
                .into_iter()
                .map(|dir| dir.join("applications")),
        );
        Self { dirs }
    }

    #[cfg(test)]
    pub fn with_dirs(dirs: Vec<PathBuf>) -> Self {
        Self { dirs }
    }

    /// The entry of `<app_id>.desktop`, `None` when there is none or the id
    /// is not a plain one.
    pub fn find(&self, app_id: &str) -> Option<Entry> {
        if !is_trusted_app_id(app_id) {
            return None;
        }
        let file = format!("{app_id}.desktop");
        self.dirs.iter().find_map(|dir| {
            let mut text = String::new();
            let mut bytes = Vec::new();
            File::open(dir.join(&file))
                .ok()?
                .take(MAX_DESKTOP_FILE)
                .read_to_end(&mut bytes)
                .ok()?;
            text.push_str(&String::from_utf8_lossy(&bytes));
            parse(&text)
        })
    }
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
}
