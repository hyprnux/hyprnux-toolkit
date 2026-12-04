//! Code following the desktop's light/dark mode (`target: "code"`).
//!
//! Code (Code - OSS, Microsoft's build and VSCodium alike) keeps its own
//! colour theme, dark by default, whatever the desktop is. Its
//! `window.autoDetectColorScheme` setting makes it follow the system's
//! light/dark mode instead (`workbench.preferredLightColorTheme` and
//! `workbench.preferredDarkColorTheme`, left at Code's own defaults).
//!
//! - One [`Op::JsonKey`] per editor: `"window.autoDetectColorScheme": true`
//!   in `<app>/User/settings.json` under `$XDG_CONFIG_HOME`, for the three
//!   folder names of [`CODE_APPS`]. Emitted whatever `dark` is, like foot's
//!   `include=` line: the setting is the same in both modes.
//! - The writer inserts the key only when neither it nor
//!   `workbench.colorTheme` is a top-level key of the file: a key the user
//!   has, whatever its value, is never touched, and a user who picked a
//!   colour theme keeps it. The op's `dir` (`<app>/User`) must already
//!   exist: Hyprnux never creates the folder of an app that is not
//!   installed, or not yet started once. The rest of the rules (JSONC kept
//!   to the character, no write on any doubt, atomic write, restore) are
//!   the shell's, as described in its documentation.
//! - Per-user only, like every op under a user's home:
//!   [`crate::render_system`] ignores it.

use crate::ops::{FileBase, Op};

/// [`Op`]'s `target` for the ops this module builds.
pub const TARGET_CODE: &str = "code";

/// The Code setting that makes it follow the system's light/dark mode.
pub const CODE_AUTO_DETECT_KEY: &str = "window.autoDetectColorScheme";

/// The Code setting of a colour theme the user picked: while it is in the
/// file, [`CODE_AUTO_DETECT_KEY`] is not added.
pub const CODE_THEME_KEY: &str = "workbench.colorTheme";

/// The folders the three Code builds keep their settings in, under
/// `$XDG_CONFIG_HOME`: Code - OSS (Arch's `code`), Microsoft's build and
/// VSCodium.
pub const CODE_APPS: [&str; 3] = ["Code - OSS", "Code", "VSCodium"];

/// The ops of the `code` target: one [`Op::JsonKey`] per [`CODE_APPS`]
/// folder, in that order.
pub fn build_ops() -> Vec<Op> {
    CODE_APPS
        .iter()
        .map(|app| Op::JsonKey {
            target: TARGET_CODE.to_string(),
            base: FileBase::Config,
            dir: format!("{app}/User"),
            file: format!("{app}/User/settings.json"),
            key: CODE_AUTO_DETECT_KEY.to_string(),
            value: "true".to_string(),
            unless_keys: vec![CODE_THEME_KEY.to_string()],
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_op_per_code_build_with_the_exact_shape() {
        let ops = build_ops();
        assert_eq!(ops.len(), 3);
        let json = serde_json::to_value(&ops[0]).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "kind": "jsonkey",
                "target": "code",
                "base": "config",
                "dir": "Code - OSS/User",
                "file": "Code - OSS/User/settings.json",
                "key": "window.autoDetectColorScheme",
                "value": "true",
                "unlessKeys": ["workbench.colorTheme"],
            })
        );
        let files: Vec<String> = ops
            .iter()
            .map(|op| match op {
                Op::JsonKey { dir, file, .. } => {
                    assert_eq!(format!("{dir}/settings.json"), *file);
                    file.clone()
                }
                other => panic!("not a jsonkey op: {other:?}"),
            })
            .collect();
        assert_eq!(
            files,
            [
                "Code - OSS/User/settings.json",
                "Code/User/settings.json",
                "VSCodium/User/settings.json"
            ]
        );
    }

    #[test]
    fn the_value_is_json_text() {
        for op in build_ops() {
            let Op::JsonKey { value, .. } = op else {
                unreachable!()
            };
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&value).unwrap(),
                true
            );
        }
    }
}
