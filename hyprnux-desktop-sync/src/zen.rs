//! Zen Browser accent sync (`target: "zen"`): one marked
//! `user_pref` line per Zen profile, setting `zen.theme.accent-color` to the
//! same standalone accent (`SemanticColors::accent` — see `crate::colors`'
//! module doc for the accent-mapping rationale) every `hyprnux-ui` app
//! renders. Never `accent_strong`: Zen reads this as a plain hue for its own
//! chrome, not a fill with white text painted on top of it.

use crate::ops::{FileBase, LinePosition, Op};
use crate::values::ThemeValues;

/// [`Op`]'s `target` for every op this module builds.
pub const TARGET_ZEN: &str = "zen";

/// [`Op::Line`]'s `marker` for the `user.js` accent line — see [`Op::Line`]'s
/// doc: `line` must contain `marker`, and a restore removes whichever line
/// carries it (so a changed accent hex never leaves a stale copy behind).
pub const ZEN_ACCENT_MARKER: &str = "hyprnux-managed-zen-accent";

/// One [`Op::Line`] per entry in `zen_profiles` (relative to `$HOME`, e.g.
/// `".zen/abcd.Default (release)"` — see [`parse_zen_profiles_ini`]),
/// appending `user_pref("zen.theme.accent-color", "#rrggbb");` to that
/// profile's `user.js`. Empty `zen_profiles`: no ops at all.
pub(crate) fn build_ops(values: &ThemeValues, dark: bool, zen_profiles: &[String]) -> Vec<Op> {
    let accent_hex = values.colors(dark).accent.format_hex();
    zen_profiles
        .iter()
        .map(|profile| Op::Line {
            target: TARGET_ZEN.to_string(),
            base: FileBase::Home,
            file: format!("{profile}/user.js"),
            marker: ZEN_ACCENT_MARKER.to_string(),
            line: format!(
                "user_pref(\"zen.theme.accent-color\", \"{accent_hex}\"); // {ZEN_ACCENT_MARKER}"
            ),
            position: LinePosition::End,
        })
        .collect()
}

/// Parses a Firefox/Zen `profiles.ini` file's text into each `[Profile*]`
/// section's profile directory, expressed relative to `home`. Pure: no I/O,
/// no environment reads — `hyprnux-desktop-sync`'s `main.rs` is the only
/// caller that actually reads `$HOME/.zen/profiles.ini` off disk and hands
/// this function the text (and `$HOME`) it read.
///
/// - A section only contributes a profile if its name starts with
///   `"Profile"` (Firefox/Zen's own convention — `[Profile0]`, `[Profile1]`,
///   …; `[General]`/`[Install...]` sections are ignored) and it has a `Path`
///   key.
/// - `IsRelative=1` (or the key absent, `.ini`'s own default) resolves
///   `Path` against `{home}/.zen`; `IsRelative=0` means `Path` is already
///   absolute.
/// - Only a profile whose resolved absolute path lives under `home` is kept
///   (made relative to it); anything else — a profile moved outside `$HOME`
///   — is silently dropped, since `zen_ops`'s `FileBase::Home` has nothing
///   sensible to write there.
/// - A missing/unreadable file (this function never sees that case itself —
///   its caller just never invokes it) is the same as an empty result: no
///   profiles.
pub fn parse_zen_profiles_ini(ini_text: &str, home: &str) -> Vec<String> {
    let home = home.trim_end_matches('/');
    let zen_dir = format!("{home}/.zen");

    let mut profiles = Vec::new();
    let mut section: Option<String> = None;
    let mut path: Option<String> = None;
    let mut is_relative = true;

    // A synthetic trailing `"[]"` line (a well-formed, if empty, section
    // header) forces one final flush for the last real section once the
    // real lines run out.
    for raw_line in ini_text.lines().chain(std::iter::once("[]")) {
        let line = raw_line.trim();

        if let Some(name) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            if let Some(profile) = resolved_profile_path(
                section.as_deref(),
                path.as_deref(),
                is_relative,
                &zen_dir,
                home,
            ) {
                profiles.push(profile);
            }
            section = Some(name.to_string());
            path = None;
            is_relative = true;
            continue;
        }

        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }

        if let Some((key, value)) = line.split_once('=') {
            match key.trim() {
                "Path" => path = Some(value.trim().to_string()),
                "IsRelative" => is_relative = value.trim() != "0",
                _ => {}
            }
        }
    }

    profiles
}

fn resolved_profile_path(
    section: Option<&str>,
    path: Option<&str>,
    is_relative: bool,
    zen_dir: &str,
    home: &str,
) -> Option<String> {
    let section = section?;
    if !section.starts_with("Profile") {
        return None;
    }
    let path = path?;
    let absolute = if is_relative {
        format!("{zen_dir}/{path}")
    } else {
        path.to_string()
    };
    relative_to_home(&absolute, home)
}

/// `absolute`, made relative to `home` — `None` if `absolute` doesn't
/// actually live under `home` (or isn't `home` itself, which resolves to
/// `""`).
fn relative_to_home(absolute: &str, home: &str) -> Option<String> {
    if absolute == home {
        return Some(String::new());
    }
    absolute
        .strip_prefix(home)
        .and_then(|rest| rest.strip_prefix('/'))
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::generate;

    const HOME: &str = "/home/user";

    fn resolved() -> ThemeValues {
        ThemeValues::resolve(&serde_json::json!({}), None, true)
    }

    #[test]
    fn build_ops_one_line_per_profile_with_the_resolved_accent() {
        let resolved = resolved();
        let accent_hex = resolved.dark.accent.format_hex();
        let profiles = vec![
            ".zen/abcd.Default (release)".to_string(),
            ".zen/xyz.Other".to_string(),
        ];
        let ops = build_ops(&resolved, true, &profiles);
        assert_eq!(ops.len(), 2);

        for (op, profile) in ops.iter().zip(&profiles) {
            let Op::Line {
                target,
                base,
                file,
                marker,
                line,
                position,
            } = op
            else {
                panic!("expected a Line op");
            };
            assert_eq!(target, TARGET_ZEN);
            assert_eq!(*base, FileBase::Home);
            assert_eq!(file, &format!("{profile}/user.js"));
            assert_eq!(marker, ZEN_ACCENT_MARKER);
            assert!(line.contains(marker));
            assert!(line.contains(&accent_hex));
            assert!(line.starts_with("user_pref(\"zen.theme.accent-color\", \""));
            assert_eq!(*position, LinePosition::End);
        }
    }

    #[test]
    fn build_ops_empty_profiles_is_empty() {
        assert!(build_ops(&resolved(), true, &[]).is_empty());
    }

    #[test]
    fn dark_none_emits_no_zen_ops_even_with_profiles() {
        // `generate()` never passes profiles through (it always calls
        // `generate_from` with `zen_profiles: &[]`), but the `dark: None`
        // contract is what actually matters here: verified via the
        // lower-level `build_ops`/`generate_from` split in `ops.rs`'s own
        // tests. This just double-checks `generate`'s own shorthand stays
        // empty for `zen` regardless of `dark`.
        for dark in [None, Some(true), Some(false)] {
            let ops = generate(&serde_json::json!({}), dark);
            assert!(!ops
                .iter()
                .any(|op| matches!(op, Op::Line { target, .. } if target == TARGET_ZEN)));
        }
    }

    #[test]
    fn zen_uses_the_standalone_accent_not_accent_strong() {
        let resolved = resolved();
        assert_ne!(resolved.dark.accent, resolved.dark.accent_strong);
        let ops = build_ops(&resolved, true, &[".zen/p".to_string()]);
        let Op::Line { line, .. } = &ops[0] else {
            panic!("expected a Line op");
        };
        assert!(line.contains(&resolved.dark.accent.format_hex()));
        assert!(!line.contains(&resolved.dark.accent_strong.format_hex()));
    }

    // --- parse_zen_profiles_ini --------------------------------------------

    #[test]
    fn parses_a_relative_profile_under_home() {
        let ini = "\
[Profile0]
Name=default
IsRelative=1
Path=abcd.Default (release)
Default=1
";
        assert_eq!(
            parse_zen_profiles_ini(ini, HOME),
            vec![".zen/abcd.Default (release)".to_string()]
        );
    }

    #[test]
    fn is_relative_absent_defaults_to_relative() {
        let ini = "[Profile0]\nPath=abcd.Default\n";
        assert_eq!(
            parse_zen_profiles_ini(ini, HOME),
            vec![".zen/abcd.Default".to_string()]
        );
    }

    #[test]
    fn absolute_path_under_home_is_kept_relative() {
        let ini = format!("[Profile0]\nIsRelative=0\nPath={HOME}/.zen/abcd.Default\n");
        assert_eq!(
            parse_zen_profiles_ini(&ini, HOME),
            vec![".zen/abcd.Default".to_string()]
        );
    }

    #[test]
    fn absolute_path_outside_home_is_dropped() {
        let ini = "[Profile0]\nIsRelative=0\nPath=/var/lib/zen/abcd\n";
        assert!(parse_zen_profiles_ini(ini, HOME).is_empty());
    }

    #[test]
    fn multiple_profiles_are_all_kept_in_order() {
        let ini = "\
[Profile0]
Path=first

[Profile1]
Path=second
";
        assert_eq!(
            parse_zen_profiles_ini(ini, HOME),
            vec![".zen/first".to_string(), ".zen/second".to_string()]
        );
    }

    #[test]
    fn non_profile_sections_are_ignored() {
        let ini = "\
[General]
StartWithLastProfile=1

[Install12345]
Default=abcd.Default
Locked=1

[Profile0]
Path=abcd.Default
";
        assert_eq!(
            parse_zen_profiles_ini(ini, HOME),
            vec![".zen/abcd.Default".to_string()]
        );
    }

    #[test]
    fn profile_section_without_path_is_skipped() {
        let ini = "[Profile0]\nName=orphan\n";
        assert!(parse_zen_profiles_ini(ini, HOME).is_empty());
    }

    #[test]
    fn missing_file_content_is_empty() {
        assert!(parse_zen_profiles_ini("", HOME).is_empty());
    }

    #[test]
    fn comments_and_blank_lines_are_ignored() {
        let ini = "\
; a leading comment
# another style of comment

[Profile0]
; comment inside the section
Path=abcd.Default
";
        assert_eq!(
            parse_zen_profiles_ini(ini, HOME),
            vec![".zen/abcd.Default".to_string()]
        );
    }

    #[test]
    fn trailing_slash_on_home_is_tolerated() {
        let ini = "[Profile0]\nPath=abcd.Default\n";
        assert_eq!(
            parse_zen_profiles_ini(ini, "/home/user/"),
            vec![".zen/abcd.Default".to_string()]
        );
    }
}
