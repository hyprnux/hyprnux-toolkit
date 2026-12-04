//! Third-party GTK and Qt color sync (`target: "colors"`), rendered from
//! the values contract ([`crate::values::ThemeValues`]):
//!
//! - `gtk-4.0/hyprnux.css` and `gtk-3.0/hyprnux.css` ([`crate::gtk_css`]),
//!   which the Hyprnux GTK theme's layer reads;
//! - `$XDG_STATE_HOME/hyprnux/qt-style.json`, the contract JSON itself plus
//!   the resolved `systemMode` of this apply
//!   ([`ThemeValues::to_qt_style_json`]), which the Qt style watches and
//!   applies live.
//!
//! No KDE file is written: Qt apps run under
//! `QT_QPA_PLATFORMTHEME=gtk3`, which reads the GTK settings, never
//! `kdeglobals` or a KDE `.colors` scheme.
//!
//! Reduce motion rides on the same switch, since it is how the
//! Hyprnux theme and style animate: the values file's `reduceMotion` for the
//! Qt style, and, only while it is on, GTK's `gtk-enable-animations=false`
//! (gtk-3.0 and gtk-4.0 `settings.ini`, gsettings `enable-animations`).
//! When it goes off those ops are no longer emitted, so the writer restores
//! whatever the user had.
//!
//! The `gtk.css` `@import` lines that pull `hyprnux.css` in carry `colors`
//! too, so a writer applies and restores them together with the file they
//! import: with `colors` off, nothing touches the user's `gtk.css`, and GTK
//! never sees an import of a missing file (it logs a parse error for one in
//! every app).
//!
//! The GTK4 import line carries a second import, the layer
//! `hyprnux-layer.css` from the installed theme (libadwaita apps ignore the
//! theme, so the layer reaches them through `gtk.css`). It is always the
//! `Hyprnux` directory: the theme installs the same layer into `Hyprnux` and
//! `Hyprnux-dark`, and the dark values come from `hyprnux.css`'s media query,
//! so the line never changes with the mode.

use crate::gtk_css::{gtk3_css, gtk4_css};
use crate::ops::{
    FileBase, LinePosition, Op, GSETTINGS_INTERFACE_SCHEMA, GTK3_SETTINGS_FILE, GTK4_SETTINGS_FILE,
};
use crate::values::ThemeValues;

/// [`Op`]'s `target` for every op this module builds — one on/off switch
/// covering the GTK `hyprnux.css` pair and the Qt
/// style's values file, since a user thinks of "third-party app colors" as a
/// single setting, not several independent ones.
pub const TARGET_COLORS: &str = "colors";

/// [`Op::File`]'s `path` for the GTK4/libadwaita CSS custom-property sheet —
/// relative to `$XDG_CONFIG_HOME` ([`FileBase::Config`]).
pub const GTK4_HYPRNUX_CSS_PATH: &str = "gtk-4.0/hyprnux.css";
/// [`Op::File`]'s `path` for the GTK3 `@define-color` sheet — see
/// [`GTK4_HYPRNUX_CSS_PATH`].
pub const GTK3_HYPRNUX_CSS_PATH: &str = "gtk-3.0/hyprnux.css";
/// [`Op::File`]'s `path` for the Qt style's values file — relative to
/// `$XDG_STATE_HOME` ([`FileBase::State`]).
pub const QT_STYLE_JSON_PATH: &str = "hyprnux/qt-style.json";
/// [`Op::Line`]'s `file` GTK4 actually loads on startup — this crate only
/// ever inserts the `@import` line into it, never owns it outright (unlike
/// [`GTK4_HYPRNUX_CSS_PATH`] itself).
pub const GTK4_CSS_FILE: &str = "gtk-4.0/gtk.css";
/// [`Op::Line`]'s `file` GTK3 loads on startup — see [`GTK4_CSS_FILE`].
pub const GTK3_CSS_FILE: &str = "gtk-3.0/gtk.css";

/// [`Op::Line`]'s `marker` for the GTK4 `@import` — see [`Op::Line`]'s doc:
/// `line` must contain `marker`, and a restore removes whichever line
/// carries it.
pub const GTK4_IMPORT_MARKER: &str = "hyprnux-managed-gtk4-colors-import";
/// [`Op::Line`]'s `marker` for the GTK3 `@import` — see [`GTK4_IMPORT_MARKER`].
pub const GTK3_IMPORT_MARKER: &str = "hyprnux-managed-gtk3-colors-import";

/// The GTK4 layer the `gtk.css` import line pulls in, an absolute
/// `file://` URL into the installed theme (see this module's doc).
const GTK4_LAYER_URL: &str = "file:///usr/share/themes/Hyprnux/gtk-4.0/hyprnux-layer.css";

/// CSS-comment spelling of [`crate::render::MANAGED_HEADER`]'s message — CSS
/// (`gtk-3.0`/`gtk-4.0`'s `hyprnux.css`) has no `#`-comment syntax, only
/// `/* ... */`. A test asserts the message text matches
/// [`crate::render::MANAGED_HEADER`]'s own, so the two can't drift apart.
pub const CSS_MANAGED_HEADER: &str =
    "/* Managed by Hyprnux (hyprnux-desktop-sync). Local edits are overwritten. */";

fn colors_file(base: FileBase, path: &str, content: String) -> Op {
    Op::File {
        target: TARGET_COLORS.to_string(),
        base,
        path: path.to_string(),
        content,
    }
}

/// The `gtk.css` `@import` line, `target: "colors"` like the file it
/// imports (see this module's own doc). `imports` is everything before the
/// marker comment.
fn import_line(file: &str, marker: &str, imports: &str) -> Op {
    Op::Line {
        target: TARGET_COLORS.to_string(),
        base: FileBase::Config,
        file: file.to_string(),
        marker: marker.to_string(),
        line: format!("{imports} /* {marker} */"),
        position: LinePosition::Start,
    }
}

/// GTK's animations off (reduce motion): gsettings `enable-animations`
/// (GTK's `gtk-enable-animations` source on Wayland) and
/// `gtk-enable-animations` in both `settings.ini` files.
fn gtk_no_animation_ops() -> Vec<Op> {
    let mut ops = vec![Op::Gsettings {
        target: TARGET_COLORS.to_string(),
        schema: GSETTINGS_INTERFACE_SCHEMA.to_string(),
        key: "enable-animations".to_string(),
        value: "false".to_string(),
    }];
    for file in [GTK3_SETTINGS_FILE, GTK4_SETTINGS_FILE] {
        ops.push(Op::Ini {
            target: TARGET_COLORS.to_string(),
            file: file.to_string(),
            group: "Settings".to_string(),
            key: "gtk-enable-animations".to_string(),
            value: "false".to_string(),
            notify: false,
        });
    }
    ops
}

/// The full, ordered list of `colors` ops: GTK's animations off under reduce
/// motion, GTK3's then GTK4's `hyprnux.css`, the Qt style's `qt-style.json`,
/// then GTK3's then GTK4's `@import` line — GTK3-before-GTK4 matches the
/// convention of every other op kind (see the README's "Op order" list).
/// `dark` is this apply's resolved mode, written into `qt-style.json` as
/// `systemMode`.
pub(crate) fn build_ops(values: &ThemeValues, dark: bool) -> Vec<Op> {
    let mut ops = Vec::with_capacity(16);

    if values.reduce_motion {
        ops.extend(gtk_no_animation_ops());
    }

    ops.push(colors_file(
        FileBase::Config,
        GTK3_HYPRNUX_CSS_PATH,
        gtk3_css(values),
    ));
    ops.push(colors_file(
        FileBase::Config,
        GTK4_HYPRNUX_CSS_PATH,
        gtk4_css(values),
    ));
    ops.push(colors_file(
        FileBase::State,
        QT_STYLE_JSON_PATH,
        values.to_qt_style_json(dark),
    ));

    ops.push(import_line(
        GTK3_CSS_FILE,
        GTK3_IMPORT_MARKER,
        "@import url(\"hyprnux.css\");",
    ));
    ops.push(import_line(
        GTK4_CSS_FILE,
        GTK4_IMPORT_MARKER,
        &format!("@import url(\"hyprnux.css\"); @import url(\"{GTK4_LAYER_URL}\");"),
    ));

    ops
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{generate, GTK3_SETTINGS_FILE};
    use serde_json::json;

    fn default_values() -> ThemeValues {
        ThemeValues::resolve(&json!({}), None, true)
    }

    fn file<'a>(ops: &'a [Op], path: &str) -> &'a Op {
        ops.iter()
            .find(|op| matches!(op, Op::File { path: p, .. } if p == path))
            .unwrap_or_else(|| panic!("{path} present"))
    }

    #[test]
    fn css_managed_header_message_matches_the_ini_one() {
        let ini_message = crate::render::MANAGED_HEADER
            .strip_prefix("# ")
            .expect("MANAGED_HEADER starts with \"# \"");
        let css_message = CSS_MANAGED_HEADER
            .strip_prefix("/* ")
            .and_then(|s| s.strip_suffix(" */"))
            .expect("CSS_MANAGED_HEADER is a /* ... */ comment");
        assert_eq!(ini_message, css_message);
    }

    #[test]
    fn dark_none_emits_no_colors_ops() {
        let ops = generate(&json!({}), None);
        assert!(!ops.iter().any(|op| matches!(
            op,
            Op::File { target, .. } | Op::Ini { target, .. } | Op::Line { target, .. }
                if target == TARGET_COLORS
        )));
        assert!(!ops.iter().any(|op| matches!(
            op,
            Op::Line { file, .. } if file == GTK3_CSS_FILE || file == GTK4_CSS_FILE
        )));
    }

    #[test]
    fn every_colors_op_carries_the_colors_target() {
        let ops = generate(&json!({}), Some(true));
        let colors_ops: Vec<&Op> = ops
            .iter()
            .filter(|op| {
                matches!(op, Op::File { path, .. }
                    if path.ends_with("hyprnux.css") || path == QT_STYLE_JSON_PATH)
                    || matches!(op, Op::Ini { target, .. } if target == TARGET_COLORS)
                    || matches!(op, Op::Line { file, .. } if file == GTK3_CSS_FILE || file == GTK4_CSS_FILE)
            })
            .collect();
        // Both hyprnux.css, qt-style.json, both gtk.css imports.
        assert_eq!(colors_ops.len(), 5);
        for op in colors_ops {
            let target = match op {
                Op::File { target, .. } | Op::Ini { target, .. } | Op::Line { target, .. } => {
                    target
                }
                _ => unreachable!(),
            };
            assert_eq!(target, TARGET_COLORS);
        }
    }

    #[test]
    fn build_ops_order() {
        let ops = build_ops(&default_values(), true);
        let tail: Vec<String> = ops[..]
            .iter()
            .map(|op| match op {
                Op::File { path, .. } => path.clone(),
                Op::Line { file, .. } => format!("line {file}"),
                other => panic!("unexpected {other:?}"),
            })
            .collect();
        assert_eq!(
            tail,
            [
                GTK3_HYPRNUX_CSS_PATH,
                GTK4_HYPRNUX_CSS_PATH,
                QT_STYLE_JSON_PATH,
                "line gtk-3.0/gtk.css",
                "line gtk-4.0/gtk.css",
            ]
        );
    }

    /// Reduce motion turns GTK's animations off, and without it none
    /// of those keys is written (the writer then restores the user's own).
    #[test]
    fn reduce_motion_turns_gtk_animations_off() {
        let keys = |ops: &[Op]| -> Vec<(String, String, String)> {
            ops.iter()
                .filter_map(|op| match op {
                    Op::Ini {
                        file, key, value, ..
                    } if key == "gtk-enable-animations" => {
                        Some((file.clone(), key.clone(), value.clone()))
                    }
                    Op::Gsettings { key, value, .. } if key == "enable-animations" => {
                        Some(("gsettings".to_string(), key.clone(), value.clone()))
                    }
                    _ => None,
                })
                .collect()
        };
        assert!(keys(&build_ops(&default_values(), true)).is_empty());

        let reduced = ThemeValues::resolve(&json!({"reduceMotion": true}), None, true);
        let ops = build_ops(&reduced, true);
        assert!(ops.iter().all(|op| match op {
            Op::Gsettings { target, .. }
            | Op::Ini { target, .. }
            | Op::File { target, .. }
            | Op::Line { target, .. }
            | Op::Hyprctl { target, .. }
            | Op::Signal { target, .. }
            | Op::JsonKey { target, .. }
            | Op::Xrdb { target, .. } => target == TARGET_COLORS,
        }));
        let triple = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
        assert_eq!(
            keys(&ops),
            [
                triple("gsettings", "enable-animations", "false"),
                triple(GTK3_SETTINGS_FILE, "gtk-enable-animations", "false"),
                triple(GTK4_SETTINGS_FILE, "gtk-enable-animations", "false"),
            ]
        );
    }

    #[test]
    fn qt_style_json_is_the_contract_under_the_state_base() {
        let values = default_values();
        for (dark, name) in [(true, "dark"), (false, "light")] {
            let ops = build_ops(&values, dark);
            let Op::File {
                target,
                base,
                content,
                ..
            } = file(&ops, QT_STYLE_JSON_PATH)
            else {
                unreachable!()
            };
            assert_eq!(target, TARGET_COLORS);
            assert_eq!(*base, FileBase::State);
            assert_eq!(content, &values.to_qt_style_json(dark));
            assert_eq!(serde_json::to_value(base).unwrap(), "state");
            // The resolved mode rides along; the user's pin stays null.
            let parsed: serde_json::Value = serde_json::from_str(content).expect("valid JSON");
            assert_eq!(parsed["systemMode"], name, "dark {dark}");
            assert!(parsed["mode"].is_null(), "dark {dark}");
        }
    }

    /// generate() writes the mode of its own `dark` answer into qt-style.json.
    #[test]
    fn generate_writes_the_system_mode_of_its_dark_answer() {
        for (dark, name) in [(true, "dark"), (false, "light")] {
            let ops = generate(&json!({}), Some(dark));
            let Op::File { content, .. } = file(&ops, QT_STYLE_JSON_PATH) else {
                unreachable!()
            };
            let parsed: serde_json::Value = serde_json::from_str(content).expect("valid JSON");
            assert_eq!(parsed["systemMode"], name);
        }
    }

    #[test]
    fn hyprnux_css_files_live_under_the_config_base() {
        let ops = build_ops(&default_values(), true);
        for path in [GTK3_HYPRNUX_CSS_PATH, GTK4_HYPRNUX_CSS_PATH] {
            let Op::File { base, content, .. } = file(&ops, path) else {
                unreachable!()
            };
            assert_eq!(*base, FileBase::Config);
            assert!(content.starts_with(CSS_MANAGED_HEADER));
        }
        // Both modes are always in the files, whichever mode this apply is.
        let Op::File { content, .. } = file(&ops, GTK3_HYPRNUX_CSS_PATH) else {
            unreachable!()
        };
        assert!(content.contains("hx_dark_accent") && content.contains("hx_light_accent"));
    }

    #[test]
    fn import_lines_contain_their_own_marker_and_insert_at_start() {
        let ops = build_ops(&default_values(), true);
        let lines: Vec<&Op> = ops
            .iter()
            .filter(|op| matches!(op, Op::Line { .. }))
            .collect();
        assert_eq!(lines.len(), 2);
        for op in lines {
            let Op::Line {
                marker,
                line,
                position,
                base,
                ..
            } = op
            else {
                unreachable!()
            };
            assert!(line.contains(marker.as_str()));
            assert_eq!(*position, LinePosition::Start);
            assert_eq!(*base, FileBase::Config);
        }
    }

    #[test]
    fn gtk4_import_line_carries_the_layer_and_never_changes_with_the_mode() {
        let line = |dark: bool, file: &str| {
            generate(&json!({}), Some(dark))
                .into_iter()
                .find_map(|op| match op {
                    Op::Line { file: f, line, .. } if f == file => Some(line),
                    _ => None,
                })
                .expect("import line")
        };
        assert_eq!(
            line(true, GTK4_CSS_FILE),
            "@import url(\"hyprnux.css\"); @import url(\"file:///usr/share/themes/Hyprnux/gtk-4.0/hyprnux-layer.css\"); /* hyprnux-managed-gtk4-colors-import */"
        );
        assert_eq!(line(true, GTK4_CSS_FILE), line(false, GTK4_CSS_FILE));
        assert_eq!(
            line(false, GTK3_CSS_FILE),
            "@import url(\"hyprnux.css\"); /* hyprnux-managed-gtk3-colors-import */"
        );
    }

    #[test]
    fn generate_writes_the_gtk_theme_names() {
        for (dark, name) in [(true, "Hyprnux-dark"), (false, "Hyprnux")] {
            let ops = generate(&json!({}), Some(dark));
            assert!(ops.iter().any(|op| matches!(
                op,
                Op::Gsettings { key, value, .. } if key == "gtk-theme" && *value == format!("'{name}'")
            )));
            for file in [GTK3_SETTINGS_FILE, crate::ops::GTK4_SETTINGS_FILE] {
                assert!(ops.iter().any(|op| matches!(
                    op,
                    Op::Ini { target, file: f, group, key, value, notify: false }
                        if target == crate::ops::TARGET_THEME && f == file && group == "Settings"
                            && key == "gtk-theme-name" && value == name
                )));
            }
        }
    }
}
