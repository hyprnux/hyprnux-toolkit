//! Pure `&[Op] -> String` renderers for the file formats this crate's `Op`s
//! ultimately land in. None of these touch the filesystem — a caller (the
//! shell for the user tier, `hyprnux-settings` for the system tier via
//! [`crate::system::render_system`]) does the actual write.

use crate::ops::Op;

/// Shared by every file this crate renders for `/etc` (INI files, the dconf
/// keyfile, the dconf profile) — ASCII only, without a trailing newline (the
/// caller adds the blank line after it). dconf's profile parser treats `#`
/// as a comment, and every INI parser this crate targets (KConfig, GLib's
/// `GKeyFile`) does too, so the same line works as a header in all of them.
pub const MANAGED_HEADER: &str =
    "# Managed by Hyprnux (hyprnux-desktop-sync). Local edits are overwritten.";

/// True iff `content`'s first line (a trailing `\r` stripped, so CRLF files
/// still match) equals [`MANAGED_HEADER`] exactly.
///
/// This is for [`MANAGED_HEADER`]-stamped files only (the ones
/// [`render_ini`]/[`render_dconf_keyfile`]/`dconf_profile` produce) — a
/// `desktop.lua` starting with [`crate::ops::DESKTOP_LUA_MARKER`] is a
/// different marker for a different file format and does **not** make this
/// return `true`; check that one directly instead
/// (`content.starts_with(DESKTOP_LUA_MARKER)`).
pub fn is_hyprnux_owned(content: &str) -> bool {
    let first_line = content.split('\n').next().unwrap_or("");
    first_line.trim_end_matches('\r') == MANAGED_HEADER
}

/// Renders every [`Op::Ini`] whose `file` equals `file` into one INI-format
/// string: [`MANAGED_HEADER`], a blank line, then each group (`[group]`) in
/// first-appearance order with its `key=value` lines in op order, one blank
/// line between groups, final `\n`. Empty (no matching op) returns `""`.
///
/// Values are escaped KConfig/`GKeyFile`-style — `\` → `\\`, a newline →
/// `\n`, a tab → `\t`, a carriage return → `\r`, a single leading space →
/// `\s` — defensively: every value this crate itself produces is already
/// INI-safe by construction (see [`Op::Ini`]'s doc).
pub fn render_ini(file: &str, ops: &[Op]) -> String {
    let mut groups = Groups::default();
    for op in ops {
        if let Op::Ini {
            file: op_file,
            group,
            key,
            value,
            ..
        } = op
        {
            if op_file == file {
                groups.push(group.clone(), key, escape_ini_value(value));
            }
        }
    }
    groups.render()
}

/// Renders every [`Op::Gsettings`] into a dconf keyfile: [`MANAGED_HEADER`],
/// a blank line, then groups — the schema id with `.` replaced by `/`
/// (`"org.gnome.desktop.interface"` → `"[org/gnome/desktop/interface]"`) —
/// in first-appearance order, `key=value` with the GVariant text raw (no INI
/// escaping — it's already GVariant syntax, not INI syntax), final `\n`.
/// Empty (no `Gsettings` op) returns `""`.
pub fn render_dconf_keyfile(ops: &[Op]) -> String {
    let mut groups = Groups::default();
    for op in ops {
        if let Op::Gsettings {
            schema, key, value, ..
        } = op
        {
            groups.push(schema.replace('.', "/"), key, value.clone());
        }
    }
    groups.render()
}

/// `[group]` sections with their `key=value` lines, both kept in
/// first-appearance order — the shared body of [`render_ini`] and
/// [`render_dconf_keyfile`].
#[derive(Default)]
struct Groups<'a>(Vec<(String, Vec<(&'a str, String)>)>);

impl<'a> Groups<'a> {
    fn push(&mut self, group: String, key: &'a str, value: String) {
        match self.0.iter_mut().find(|(name, _)| *name == group) {
            Some((_, lines)) => lines.push((key, value)),
            None => self.0.push((group, vec![(key, value)])),
        }
    }

    /// [`MANAGED_HEADER`], a blank line, then each group, one blank line
    /// between groups, final `\n`. No group at all renders as `""`.
    fn render(&self) -> String {
        if self.0.is_empty() {
            return String::new();
        }
        let mut out = format!("{MANAGED_HEADER}\n");
        for (group, lines) in &self.0 {
            out.push_str(&format!("\n[{group}]\n"));
            for (key, value) in lines {
                out.push_str(&format!("{key}={value}\n"));
            }
        }
        out
    }
}

/// `/etc/dconf/profile/user`'s content — a fixed two-line profile naming the
/// `local` system database, so [`render_dconf_keyfile`]'s output under
/// `/etc/dconf/db/local.d/` actually gets picked up. dconf's profile parser
/// treats `#` as a comment, same as [`MANAGED_HEADER`]'s doc notes.
pub fn dconf_profile() -> String {
    format!("{MANAGED_HEADER}\nuser-db:user\nsystem-db:local\n")
}

/// True iff some line of `existing`, cut at its first `#` and trimmed of
/// ASCII whitespace, equals `"system-db:local"` — used to check an
/// already-existing `/etc/dconf/profile/user` before overwriting it (a
/// `CreateIfAbsent` file — see [`crate::system::WriteMode`]).
pub fn dconf_profile_reads_local(existing: &str) -> bool {
    existing.lines().any(|line| {
        let before_comment = line.split('#').next().unwrap_or("");
        before_comment.trim_ascii() == "system-db:local"
    })
}

/// Escapes one INI value KConfig/`GKeyFile`-style: `\` → `\\`, `\n` → `\n`,
/// `\t` → `\t`, `\r` → `\r`, and — only if it's the very first character —
/// a leading space → `\s`.
fn escape_ini_value(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            '\t' => escaped.push_str("\\t"),
            '\r' => escaped.push_str("\\r"),
            other => escaped.push(other),
        }
    }
    match escaped.strip_prefix(' ') {
        Some(rest) => format!("\\s{rest}"),
        None => escaped,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Test-only constructor: `target`/`notify` don't affect any
    /// `render_*` function's output, so a fixed placeholder is fine here.
    fn ini(file: &str, group: &str, key: &str, value: &str) -> Op {
        Op::Ini {
            target: "fonts".to_string(),
            file: file.to_string(),
            group: group.to_string(),
            key: key.to_string(),
            value: value.to_string(),
            notify: false,
        }
    }

    fn gsettings(schema: &str, key: &str, value: &str) -> Op {
        Op::Gsettings {
            target: "fonts".to_string(),
            schema: schema.to_string(),
            key: key.to_string(),
            value: value.to_string(),
        }
    }

    #[test]
    fn render_ini_groups_in_first_appearance_order() {
        let ops = vec![
            ini("gtk-4.0/settings.ini", "General", "font", "DM Sans, 10.5"),
            ini("gtk-4.0/settings.ini", "WM", "activeFont", "DM Sans, 12"),
            ini(
                "gtk-4.0/settings.ini",
                "General",
                "fixed",
                "JetBrains Mono, 9.5",
            ),
        ];
        let rendered = render_ini("gtk-4.0/settings.ini", &ops);
        let expected = format!(
            "{MANAGED_HEADER}\n\n[General]\nfont=DM Sans, 10.5\nfixed=JetBrains Mono, 9.5\n\n[WM]\nactiveFont=DM Sans, 12\n"
        );
        assert_eq!(rendered, expected);
    }

    #[test]
    fn render_ini_filters_by_file_and_ignores_other_op_kinds() {
        let ops = vec![
            ini("gtk-4.0/settings.ini", "General", "font", "DM Sans, 10.5"),
            ini(
                "gtk-3.0/settings.ini",
                "Settings",
                "gtk-font-name",
                "DM Sans, 10.5",
            ),
            gsettings(
                "org.gnome.desktop.interface",
                "font-name",
                "'DM Sans, 10.5'",
            ),
        ];
        let rendered = render_ini("gtk-3.0/settings.ini", &ops);
        assert_eq!(
            rendered,
            format!("{MANAGED_HEADER}\n\n[Settings]\ngtk-font-name=DM Sans, 10.5\n")
        );
    }

    #[test]
    fn render_ini_empty_when_no_matching_ops() {
        assert_eq!(render_ini("gtk-4.0/settings.ini", &[]), "");
        let ops = vec![ini("gtk-3.0/settings.ini", "Settings", "k", "v")];
        assert_eq!(render_ini("gtk-4.0/settings.ini", &ops), "");
    }

    #[test]
    fn render_ini_escapes_a_leading_space_only() {
        let ops = vec![ini("gtk-4.0/settings.ini", "General", "k", " leading")];
        let rendered = render_ini("gtk-4.0/settings.ini", &ops);
        assert_eq!(
            rendered,
            format!("{MANAGED_HEADER}\n\n[General]\nk=\\sleading\n")
        );
    }

    #[test]
    fn render_ini_escapes_backslash_and_control_characters() {
        let ops = vec![ini("gtk-4.0/settings.ini", "General", "k", "a\\b\nc\td\re")];
        let rendered = render_ini("gtk-4.0/settings.ini", &ops);
        assert_eq!(
            rendered,
            format!("{MANAGED_HEADER}\n\n[General]\nk=a\\\\b\\nc\\td\\re\n")
        );
    }

    #[test]
    fn render_dconf_keyfile_groups_by_schema_path() {
        let ops = vec![
            gsettings(
                "org.gnome.desktop.interface",
                "font-name",
                "'DM Sans, 10.5'",
            ),
            gsettings(
                "org.gnome.desktop.interface",
                "color-scheme",
                "'prefer-dark'",
            ),
        ];
        let rendered = render_dconf_keyfile(&ops);
        assert_eq!(
            rendered,
            format!(
                "{MANAGED_HEADER}\n\n[org/gnome/desktop/interface]\nfont-name='DM Sans, 10.5'\ncolor-scheme='prefer-dark'\n"
            )
        );
    }

    #[test]
    fn render_dconf_keyfile_empty_when_no_gsettings_ops() {
        let ops = vec![ini("gtk-4.0/settings.ini", "General", "font", "x")];
        assert_eq!(render_dconf_keyfile(&ops), "");
        assert_eq!(render_dconf_keyfile(&[]), "");
    }

    #[test]
    fn header_and_is_hyprnux_owned() {
        assert!(is_hyprnux_owned(&format!("{MANAGED_HEADER}\nrest")));
        // CRLF.
        assert!(is_hyprnux_owned(&format!("{MANAGED_HEADER}\r\nrest")));
        // Missing entirely.
        assert!(!is_hyprnux_owned("not managed\nrest"));
        // Present, but not on line 1.
        assert!(!is_hyprnux_owned(&format!("[General]\n{MANAGED_HEADER}\n")));
        // Empty content.
        assert!(!is_hyprnux_owned(""));
    }

    #[test]
    fn dconf_profile_contents_and_self_check() {
        let profile = dconf_profile();
        assert_eq!(
            profile,
            format!("{MANAGED_HEADER}\nuser-db:user\nsystem-db:local\n")
        );
        assert!(dconf_profile_reads_local(&profile));
    }

    #[test]
    fn dconf_profile_reads_local_ignores_comments_and_whitespace() {
        assert!(dconf_profile_reads_local("  system-db:local  "));
        assert!(dconf_profile_reads_local(
            "system-db:local # trailing comment"
        ));
        assert!(dconf_profile_reads_local("# comment\nsystem-db:local\n"));
        assert!(dconf_profile_reads_local("\tsystem-db:local\t"));
    }

    #[test]
    fn dconf_profile_reads_local_false_when_absent() {
        assert!(!dconf_profile_reads_local(""));
        assert!(!dconf_profile_reads_local("user-db:user\n"));
        assert!(!dconf_profile_reads_local("# system-db:local\n"));
    }
}
