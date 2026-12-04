//! The system-tier write plan — for `hyprnux-settings`, whose
//! elevated `pkexec` writer applies [`SystemPlan`] to `/etc`. This crate
//! never touches these paths itself; see this crate's README.

use serde::Serialize;

use crate::ops::{Op, GTK3_SETTINGS_FILE, GTK4_SETTINGS_FILE};
use crate::render::{dconf_profile, render_dconf_keyfile, render_ini};

const PATH_GTK3_SETTINGS: &str = "/etc/gtk-3.0/settings.ini";
const PATH_GTK4_SETTINGS: &str = "/etc/gtk-4.0/settings.ini";
const PATH_DCONF_KEYFILE: &str = "/etc/dconf/db/local.d/50-hyprnux";
const PATH_DCONF_PROFILE: &str = "/etc/dconf/profile/user";

/// Every absolute path [`render_system`] can emit a [`SystemFile`] for, in
/// the exact order it can appear in [`SystemPlan::files`].
pub const SYSTEM_PATHS: &[&str] = &[
    PATH_GTK3_SETTINGS,
    PATH_GTK4_SETTINGS,
    PATH_DCONF_KEYFILE,
    PATH_DCONF_PROFILE,
];

/// How a [`SystemFile`] should be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WriteMode {
    /// Overwrite unconditionally.
    Replace,
    /// Write only if the path doesn't already exist — used for
    /// `/etc/dconf/profile/user`, which an admin may have already
    /// customized (see [`crate::render::dconf_profile_reads_local`]).
    CreateIfAbsent,
}

/// One file [`render_system`] wants written at the system tier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemFile {
    pub path: &'static str,
    pub content: String,
    pub mode: WriteMode,
}

/// [`render_system`]'s full output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemPlan {
    pub files: Vec<SystemFile>,
    /// Whether `dconf update` needs to run after applying `files` — true
    /// iff the dconf keyfile ([`PATH_DCONF_KEYFILE`]) is among them.
    pub dconf_update: bool,
}

/// Builds the system-tier write plan from `ops`: each of the four
/// [`SYSTEM_PATHS`] is included only if its rendered content is non-empty,
/// in [`SYSTEM_PATHS`]'s own order; the dconf profile only comes with the
/// dconf keyfile. `Op::File`/`Op::Line`/`Op::Hyprctl`/`Op::Signal`/`Op::JsonKey`/`Op::Xrdb` ops are ignored
/// entirely — they're per-user only (see [`crate::ops::Op::File`]'s doc).
/// Pure: never touches these paths itself, just describes what a caller
/// should write.
pub fn render_system(ops: &[Op]) -> SystemPlan {
    let dconf_keyfile = render_dconf_keyfile(ops);
    let dconf_update = !dconf_keyfile.is_empty();
    let profile = if dconf_update {
        dconf_profile()
    } else {
        String::new()
    };

    let files = [
        (
            PATH_GTK3_SETTINGS,
            render_ini(GTK3_SETTINGS_FILE, ops),
            WriteMode::Replace,
        ),
        (
            PATH_GTK4_SETTINGS,
            render_ini(GTK4_SETTINGS_FILE, ops),
            WriteMode::Replace,
        ),
        (PATH_DCONF_KEYFILE, dconf_keyfile, WriteMode::Replace),
        (PATH_DCONF_PROFILE, profile, WriteMode::CreateIfAbsent),
    ]
    .into_iter()
    .filter(|(_, content, _)| !content.is_empty())
    .map(|(path, content, mode)| SystemFile {
        path,
        content,
        mode,
    })
    .collect();

    SystemPlan {
        files,
        dconf_update,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{generate, FileBase};

    #[test]
    fn render_system_emits_all_four_files_for_dark_some() {
        let ops = generate(&serde_json::json!({}), Some(true));
        let plan = render_system(&ops);

        assert_eq!(
            plan.files.iter().map(|f| f.path).collect::<Vec<_>>(),
            SYSTEM_PATHS.to_vec()
        );
        assert!(plan.dconf_update);
        assert_eq!(plan.files[0].mode, WriteMode::Replace);
        assert_eq!(plan.files[3].mode, WriteMode::CreateIfAbsent);
    }

    #[test]
    fn system_paths_lists_every_path_render_system_can_emit() {
        let ops = generate(&serde_json::json!({}), Some(true));
        let plan = render_system(&ops);
        for file in &plan.files {
            assert!(SYSTEM_PATHS.contains(&file.path));
        }
        assert_eq!(plan.files.len(), SYSTEM_PATHS.len());
        // No KDE file is part of the system tier any more.
        for path in ["/etc/xdg/kdeglobals", "/etc/xdg/kcminputrc"] {
            assert!(!SYSTEM_PATHS.contains(&path), "{path} must not be listed");
            assert!(!plan.files.iter().any(|f| f.path == path));
        }
    }

    #[test]
    fn profile_only_present_when_dconf_keyfile_is() {
        // No `Gsettings` ops at all -> no dconf keyfile -> no profile file
        // either, even though other ini ops are present.
        let ops = vec![Op::Ini {
            target: "fonts".to_string(),
            file: GTK3_SETTINGS_FILE.to_string(),
            group: "Settings".to_string(),
            key: "gtk-font-name".to_string(),
            value: "DM Sans, 10.5".to_string(),
            notify: false,
        }];
        let plan = render_system(&ops);
        assert_eq!(plan.files.len(), 1);
        assert_eq!(plan.files[0].path, PATH_GTK3_SETTINGS);
        assert!(!plan.dconf_update);
        assert!(!plan.files.iter().any(|f| f.path == PATH_DCONF_PROFILE));
    }

    #[test]
    fn file_ops_are_ignored() {
        let ops = vec![Op::File {
            target: "hyprland".to_string(),
            base: FileBase::Config,
            path: "hypr/hyprnux/desktop.lua".to_string(),
            content: "-- x\n".to_string(),
        }];
        let plan = render_system(&ops);
        assert!(plan.files.is_empty());
        assert!(!plan.dconf_update);
    }

    #[test]
    fn line_hyprctl_signal_and_xrdb_ops_are_ignored() {
        let ops = vec![
            Op::Line {
                target: "theme".to_string(),
                base: FileBase::Config,
                file: "gtk-4.0/gtk.css".to_string(),
                marker: "/* hyprnux */".to_string(),
                line: "@import url(\"x.css\"); /* hyprnux */".to_string(),
                position: crate::ops::LinePosition::End,
            },
            Op::Hyprctl {
                target: "cursor".to_string(),
                args: vec!["setcursor".to_string(), "Foo".to_string(), "24".to_string()],
            },
            Op::Signal {
                target: "terminal".to_string(),
                process: "foot".to_string(),
                signal: "USR2".to_string(),
            },
            Op::Xrdb {
                target: "xwayland".to_string(),
                resource: "Xft.dpi".to_string(),
                value: "192".to_string(),
            },
        ];
        let plan = render_system(&ops);
        assert!(plan.files.is_empty());
        assert!(!plan.dconf_update);
    }

    #[test]
    fn empty_ops_produce_an_empty_plan() {
        let plan = render_system(&[]);
        assert!(plan.files.is_empty());
        assert!(!plan.dconf_update);
    }

    #[test]
    fn write_mode_serializes_camel_case() {
        assert_eq!(serde_json::to_value(WriteMode::Replace).unwrap(), "replace");
        assert_eq!(
            serde_json::to_value(WriteMode::CreateIfAbsent).unwrap(),
            "createIfAbsent"
        );
    }
}
