//! The app name every stderr message of this crate starts with
//! (`hyprnux-settings: i18n: …`), set once by the app's `main`.

use std::sync::OnceLock;

/// The name used until an app sets its own.
pub(crate) const DEFAULT_APP_NAME: &str = "hyprnux-i18n";

static APP_NAME: OnceLock<&'static str> = OnceLock::new();

/// Names the app in this crate's messages. Only the first call counts
/// (later ones are ignored), so `main` calls it before anything else.
pub fn set_app_name(name: &'static str) {
    let _ = APP_NAME.set(name);
}

/// The app name messages use: [`set_app_name`]'s, else
/// [`DEFAULT_APP_NAME`].
pub(crate) fn app_name() -> &'static str {
    APP_NAME.get().copied().unwrap_or(DEFAULT_APP_NAME)
}

/// Prints `message` on stderr as `<app>: i18n: <message>`.
pub(crate) fn warn(message: &str) {
    eprintln!("{}", line(app_name(), message));
}

/// The line [`warn`] prints for app `name`.
fn line(name: &str, message: &str) -> String {
    format!("{name}: i18n: {message}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_names_the_app_then_i18n() {
        assert_eq!(
            line("hyprnux-settings", "missing key \"a\""),
            "hyprnux-settings: i18n: missing key \"a\""
        );
    }

    /// No test of this crate sets a name, so the default is in force.
    #[test]
    fn the_default_prefix_names_the_crate() {
        assert_eq!(DEFAULT_APP_NAME, "hyprnux-i18n");
        assert_eq!(app_name(), "hyprnux-i18n");
    }
}
