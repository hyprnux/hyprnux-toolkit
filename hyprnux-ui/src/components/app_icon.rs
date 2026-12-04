//! The tile that stands in for an app icon: the app's initial on a
//! color of its own while there is no icon, and a neutral tile while one is
//! loading. Same outline as a real icon ([`app_icon_radius`]), so the swap
//! does not move anything.

use iced::widget::{container, text, Space};
use iced::{Background, Border, Color, Element};
use unicode_segmentation::UnicodeSegmentation;

use crate::icons::{icon_text, IconName};
use crate::theme::HyprnuxTheme;
use crate::tokens::accent::{darken, with_contrast};
use crate::tokens::app_icon::{
    app_icon_contrast, app_icon_radius, APP_ICON_DARK_DEEPEN, APP_ICON_GLYPH_SHARE, APP_ICON_HUES,
};

/// A `size`-px tile for an app that has no icon: the first letter of
/// `name` ([`app_icon_initial`]) in `text_on_accent`, on one of
/// [`APP_ICON_HUES`] picked by a hash of the name, so an app keeps its
/// color from one run, card or window to the next. The fill is darkened
/// until the letter reaches the theme's contrast target. A name with no
/// letter at all gets the generic app glyph on the neutral tile.
pub fn app_icon_fallback<'a, Message: 'a>(
    name: &str,
    size: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let glyph_size = size * APP_ICON_GLYPH_SHARE;
    match app_icon_initial(name) {
        Some(initial) => tile(
            text(initial)
                .font(theme.text_at_weight(theme.typography().weights.semibold))
                .size(glyph_size)
                .line_height(1.0)
                .style(theme.text_style(theme.colors().text_on_accent))
                .into(),
            size,
            fallback_fill(name, theme),
            None,
        ),
        None => tile(
            icon_text(IconName::AppWindow, glyph_size)
                .style(theme.text_style(theme.colors().text_secondary))
                .into(),
            size,
            empty_slot_fill(theme),
            Some(theme.colors().border_subtle),
        ),
    }
}

/// A `size`-px neutral tile with nothing in it, for an icon that is still
/// loading: it holds the icon's place and outline without flashing a color
/// the real icon will replace a moment later.
pub fn app_icon_loading<'a, Message: 'a>(size: f32, theme: &HyprnuxTheme) -> Element<'a, Message> {
    tile(
        Space::new().into(),
        size,
        empty_slot_fill(theme),
        Some(theme.colors().border_subtle),
    )
}

/// The letter [`app_icon_fallback`] shows for `name`: its first grapheme
/// that starts with a letter or a digit, in upper case ("é" → "É", a
/// decomposed "e + ◌́" stays one letter, "ß" stays "ß" rather than turning
/// into two). A name with none (blank, only emoji or punctuation) gives
/// `None`: a color emoji ignores the `text_on_accent` ink, so its contrast
/// is not ours to guarantee, and the font may not have it.
pub fn app_icon_initial(name: &str) -> Option<String> {
    let grapheme = name
        .graphemes(true)
        .find(|g| g.chars().next().is_some_and(char::is_alphanumeric))?;
    let mut chars = grapheme.chars();
    let head = chars.next()?;
    let mut upper = head.to_uppercase();
    Some(match (upper.next(), upper.next()) {
        (Some(single), None) => std::iter::once(single).chain(chars).collect(),
        _ => grapheme.to_string(),
    })
}

/// The colour [`app_icon_fallback`] gives `name`'s tile: its hue, deepened
/// in dark mode, then darkened until `text_on_accent` reaches the contrast
/// target. For a glyph on the name's own colour
/// ([`ItemIcon::Tile`](crate::components::ItemIcon)'s `tint`).
pub fn app_icon_fill(name: &str, theme: &HyprnuxTheme) -> Color {
    fallback_fill(name, theme)
}

/// The tile's fill for `name`: its hue, deepened in dark mode, then
/// darkened until `text_on_accent` reaches the contrast target.
fn fallback_fill(name: &str, theme: &HyprnuxTheme) -> Color {
    let hue = APP_ICON_HUES[hue_index(name)];
    let hue = if theme.is_dark() {
        darken(hue, APP_ICON_DARK_DEEPEN)
    } else {
        hue
    };
    with_contrast(
        hue,
        theme.colors().text_on_accent,
        app_icon_contrast(theme.text_legibility()),
    )
}

/// Which of [`APP_ICON_HUES`] `name` gets: an FNV-1a hash of the trimmed,
/// lower-cased name, so it is the same on every run and every machine, and
/// "Firefox" and "firefox " match.
fn hue_index(name: &str) -> usize {
    let hash = name
        .trim()
        .to_lowercase()
        .bytes()
        .fold(0x811c_9dc5_u32, |hash, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
        });
    hash as usize % APP_ICON_HUES.len()
}

/// The loading and no-name icon's ground: the primary ink at a faint
/// alpha, an empty slot the glass shows through in both modes. Lighter
/// than [`HyprnuxTheme::neutral_tile`]: an icon slot is small and sits in a
/// row of real icons.
fn empty_slot_fill(theme: &HyprnuxTheme) -> Color {
    Color {
        a: 0.08,
        ..theme.colors().text_primary
    }
}

fn tile<'a, Message: 'a>(
    content: Element<'a, Message>,
    size: f32,
    fill: Color,
    edge: Option<Color>,
) -> Element<'a, Message> {
    container(content)
        .width(size)
        .height(size)
        .align_x(iced::Alignment::Center)
        .align_y(iced::Alignment::Center)
        .style(move |_: &iced::Theme| container::Style {
            background: Some(Background::Color(fill)),
            border: Border {
                color: edge.unwrap_or(Color::TRANSPARENT),
                width: if edge.is_some() { 1.0 } else { 0.0 },
                radius: app_icon_radius(size).into(),
            },
            ..Default::default()
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contrast::contrast_ratio;
    use crate::tokens::colors::TextLegibility;

    #[test]
    fn the_initial_is_one_upper_case_grapheme() {
        assert_eq!(app_icon_initial("firefox").as_deref(), Some("F"));
        assert_eq!(app_icon_initial("éditeur").as_deref(), Some("É"));
        // "e" + U+0301 COMBINING ACUTE ACCENT: one grapheme, two chars.
        assert_eq!(
            app_icon_initial("e\u{301}cran").as_deref(),
            Some("E\u{301}")
        );
        assert_eq!(app_icon_initial("ßtudio").as_deref(), Some("ß"));
        assert_eq!(app_icon_initial("日本語").as_deref(), Some("日"));
        assert_eq!(app_icon_initial("0 A.D.").as_deref(), Some("0"));
    }

    #[test]
    fn the_initial_skips_what_is_not_a_letter() {
        assert_eq!(app_icon_initial("  (gnome) Disks").as_deref(), Some("G"));
        assert_eq!(app_icon_initial("🎮 Games").as_deref(), Some("G"));
    }

    #[test]
    fn a_name_without_a_letter_has_no_initial() {
        assert_eq!(app_icon_initial("👩\u{200d}👩\u{200d}👧"), None);
        assert_eq!(app_icon_initial("🇫🇷"), None);
        assert_eq!(app_icon_initial("+ - *"), None);
    }

    #[test]
    fn a_blank_name_has_no_initial() {
        assert_eq!(app_icon_initial(""), None);
        assert_eq!(app_icon_initial(" \t "), None);
    }

    #[test]
    fn a_name_keeps_its_color() {
        let theme = HyprnuxTheme::new(true);
        assert_eq!(
            fallback_fill("Firefox", &theme),
            fallback_fill("Firefox", &theme)
        );
        assert_eq!(hue_index("Firefox"), hue_index(" firefox "));
        // Pinned, so a change to the hash (which would recolor every app a
        // user already knows) fails here rather than going unnoticed.
        let pinned: Vec<usize> = ["Firefox", "GIMP", "Inkscape", "Krita", "Thunderbird"]
            .iter()
            .map(|name| hue_index(name))
            .collect();
        assert_eq!(pinned, vec![2, 0, 3, 4, 6]);
    }

    #[test]
    fn names_spread_over_the_hues() {
        let names = [
            "Firefox",
            "GIMP",
            "Inkscape",
            "Krita",
            "Thunderbird",
            "Blender",
            "Steam",
            "VLC",
            "Discord",
            "Signal",
            "Spotify",
            "Obsidian",
            "Kdenlive",
            "Audacity",
            "LibreOffice",
            "Evince",
        ];
        let mut used = [false; APP_ICON_HUES.len()];
        for name in names {
            used[hue_index(name)] = true;
        }
        assert!(used.iter().filter(|u| **u).count() >= 5, "{used:?}");
    }

    #[test]
    fn the_letter_reads_on_every_hue() {
        for dark in [false, true] {
            for legibility in [TextLegibility::Standard, TextLegibility::Maximum] {
                let mut theme = HyprnuxTheme::new(true);
                theme.set_dark(dark);
                theme.set_text_legibility(legibility);
                let ink = theme.colors().text_on_accent;
                for index in 0..APP_ICON_HUES.len() {
                    let name = (0..)
                        .map(|n| format!("app{n}"))
                        .find(|name| hue_index(name) == index)
                        .unwrap();
                    let ratio = contrast_ratio(ink, fallback_fill(&name, &theme));
                    assert!(
                        ratio >= app_icon_contrast(legibility),
                        "hue {index}, dark {dark}, {legibility:?}: {ratio}"
                    );
                }
            }
        }
    }
}
