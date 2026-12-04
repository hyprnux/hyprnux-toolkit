//! The daemon's only contact with `hyprnux-appearance`: turns the on-disk
//! cascade into a [`Snapshot`]. Everything about what the desktop looks like
//! is decided by that crate; this module only composes its calls.

use std::path::{Path, PathBuf};

use hyprnux_appearance::appearance::cascade;
use hyprnux_appearance::appearance::palette::{self, Palette};
use hyprnux_appearance::appearance::{gtk_decoration_layout, scheme, Appearance};
use hyprnux_appearance::color::semantic::SemanticColors;
use hyprnux_appearance::color::Rgba;

use crate::snapshot::{Snapshot, SCHEME_DARK, SCHEME_LIGHT};

#[derive(Debug, thiserror::Error)]
pub enum ResolveError {
    #[error("{}: {reason}", path.display())]
    Source { path: PathBuf, reason: String },
}

/// A resolved snapshot and when the theme would next flip by itself.
#[derive(Debug, Clone, Copy)]
pub struct Resolved {
    pub snapshot: Snapshot,
    /// Unix instant of the next day/night switch; `None` when nothing will
    /// change on its own (fixed theme, frozen clock, empty dark window).
    pub next_transition_unix: Option<i64>,
}

/// Whether the QA frozen clock is in use (no timer must be armed), decided
/// the way hyprnux-ui's system theme subscription decides it.
pub fn clock_is_frozen() -> bool {
    std::env::var_os(scheme::DAYNIGHT_NOW_ENV).is_some()
}

/// What the files on disk say, before any clock is applied.
pub struct Loaded {
    appearance: Appearance,
    palette: Option<Palette<Rgba>>,
}

/// The tolerant cascade as it is, defaults included: for the very first
/// publish.
pub fn load_lenient() -> Loaded {
    Loaded {
        appearance: cascade::load(),
        palette: palette::load_palette(),
    }
}

/// Load after a change. A source file that exists but cannot be used is an
/// error: the cascade would silently skip a broken tier and hand back a lower
/// tier's values, and a broken palette would flip the accent, neither of
/// which may replace the last good ones.
pub fn load() -> Result<Loaded, ResolveError> {
    // The palette has its own strict reader below.
    for path in cascade::tier_paths() {
        check_source(&path)?;
    }
    // No home folder known: no palette file, the accent applies.
    let palette = match palette::palette_source_path() {
        Some(path) => palette::read_palette_from(&path).map_err(|e| ResolveError::Source {
            path,
            reason: e.to_string(),
        })?,
        None => None,
    };
    Ok(Loaded {
        appearance: cascade::load(),
        palette,
    })
}

/// Apply the clock to loaded files: the published values, and when the
/// theme would next flip by itself.
pub fn resolve(loaded: &Loaded, now: i64) -> Resolved {
    let appearance = &loaded.appearance;
    let effective = scheme::effective_scheme(appearance, now);
    let (effective_dark, next_transition_unix) = (effective.dark, effective.next_transition_unix);
    let colors =
        SemanticColors::for_appearance(appearance, effective_dark, loaded.palette.as_ref());
    // The plain accent: consumers derive their own contrast from it.
    let accent = colors.accent;
    Resolved {
        snapshot: Snapshot {
            color_scheme: if effective_dark {
                SCHEME_DARK
            } else {
                SCHEME_LIGHT
            },
            accent: (
                f64::from(accent.r),
                f64::from(accent.g),
                f64::from(accent.b),
            ),
            contrast: u32::from(appearance.increase_contrast),
            reduced_motion: u32::from(appearance.reduce_motion),
            button_layout: gtk_decoration_layout(
                appearance.window_controls,
                appearance.window_controls_style,
                appearance.window_controls_side,
            ),
        },
        next_transition_unix,
    }
}

/// Missing is fine (a tier that is not there); present must be a readable
/// JSON object.
fn check_source(path: &Path) -> Result<(), ResolveError> {
    let fail = |reason: String| ResolveError::Source {
        path: path.to_path_buf(),
        reason,
    };
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(fail(e.to_string())),
    };
    match serde_json::from_str::<serde_json::Value>(&text) {
        Ok(value) if value.is_object() => Ok(()),
        Ok(_) => Err(fail("not a JSON object".to_string())),
        Err(e) => Err(fail(format!("invalid JSON: {e}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyprnux_appearance::appearance::ThemeMode;
    use hyprnux_appearance::color::semantic::ResolveInputs;

    fn loaded(theme: ThemeMode, accent: Option<&str>) -> Loaded {
        let appearance = Appearance {
            theme,
            accent_color: accent.map(str::to_string),
            ..Appearance::default()
        };
        Loaded {
            appearance,
            palette: None,
        }
    }

    #[test]
    fn publishes_the_accent_of_the_effective_mode() {
        for (theme, scheme) in [
            (ThemeMode::Dark, SCHEME_DARK),
            (ThemeMode::Light, SCHEME_LIGHT),
        ] {
            let l = loaded(theme, Some("#3b82f6"));
            let resolved = resolve(&l, 0);
            let expected = SemanticColors::resolve_for(ResolveInputs {
                dark_mode: scheme == SCHEME_DARK,
                text_legibility: l.appearance.text_legibility,
                accent_override: Rgba::parse_hex("#3b82f6"),
                color_scheme_source: l.appearance.color_scheme.source,
                palette: None,
            })
            .accent;
            assert_eq!(resolved.snapshot.color_scheme, scheme);
            assert_eq!(
                resolved.snapshot.accent,
                (
                    f64::from(expected.r),
                    f64::from(expected.g),
                    f64::from(expected.b)
                )
            );
            assert_eq!(resolved.next_transition_unix, None);
        }
    }

    #[test]
    fn contrast_and_motion_map_the_two_flags() {
        let mut l = loaded(ThemeMode::Dark, None);
        l.appearance.increase_contrast = true;
        l.appearance.reduce_motion = true;
        let snap = resolve(&l, 0).snapshot;
        assert_eq!((snap.contrast, snap.reduced_motion), (1, 1));
        let snap = resolve(&loaded(ThemeMode::Dark, None), 0).snapshot;
        assert_eq!((snap.contrast, snap.reduced_motion), (0, 0));
    }

    #[test]
    fn button_layout_follows_the_window_controls() {
        use hyprnux_appearance::appearance::{ChromeStyle, ChromeVisibility, WindowControlsSide};
        let mut l = loaded(ThemeMode::Dark, None);
        l.appearance.window_controls = ChromeVisibility::Always;
        l.appearance.window_controls_style = ChromeStyle::Dots;
        l.appearance.window_controls_side = WindowControlsSide::Left;
        assert_eq!(resolve(&l, 0).snapshot.button_layout, "close,maximize:");
        l.appearance.window_controls = ChromeVisibility::Hidden;
        assert_eq!(resolve(&l, 0).snapshot.button_layout, ":");
    }
}
