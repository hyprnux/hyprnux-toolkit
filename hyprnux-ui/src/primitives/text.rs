use iced::widget::{container, row, text};
use iced::Element;

use crate::icons::{icon_text, IconName};
use crate::theme::{Elevation, HeadingLevel, HyprnuxTheme, SurfaceLevel, TextRole};
use crate::tokens::colors::SemanticColor;

/// Heading text — uses engraved renderer internally.
/// `HeadingLevel::Display` for page titles, `Large` for sections, `Small` for cards.
pub fn heading<'a, Message: 'a>(
    content: &str,
    level: HeadingLevel,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    crate::internal::engraved::engraved_text(
        content.to_string(),
        heading_size(level, theme),
        theme.fonts().text,
        theme.is_dark(),
        theme.heading_etch(),
    )
}

/// A dimmed [`heading`] — the same engraved title in `text_disabled`, at
/// exactly the same size, for the title of a section that's inactive
/// (`components::section_disabled`).
pub fn heading_disabled<'a, Message: 'a>(
    content: &str,
    level: HeadingLevel,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    crate::internal::engraved::engraved_text_dimmed(
        content.to_string(),
        heading_size(level, theme),
        theme.fonts().text,
        theme.is_dark(),
        theme.heading_etch(),
        theme.colors().text_disabled,
    )
}

/// The width a [`heading`] (or [`heading_disabled`]) of `content` needs:
/// its text's shaped width on one line, rounded up. A heading's canvas
/// spans the row it is in; give it this width (`container(heading)
/// .width(heading_width(...))`) to place something right after the text,
/// such as a padlock.
pub fn heading_width(content: &str, level: HeadingLevel, theme: &HyprnuxTheme) -> f32 {
    crate::internal::text_fade::line_width(content, theme.fonts().text, heading_size(level, theme))
        .ceil()
}

/// `content` as a [`heading`] of `level` shows it in `max_width` px: whole
/// when it fits, else cut with "…".
pub fn heading_fitting(
    content: &str,
    level: HeadingLevel,
    max_width: f32,
    theme: &HyprnuxTheme,
) -> String {
    let size = heading_size(level, theme);
    crate::internal::text_fade::ellipsized(content, max_width, |line| {
        crate::internal::text_fade::line_width(line, theme.fonts().text, size).ceil()
    })
}

/// A [`HeadingLevel`]'s font size.
fn heading_size(level: HeadingLevel, theme: &HyprnuxTheme) -> f32 {
    match level {
        HeadingLevel::Display => theme.typography().display,
        HeadingLevel::Large => theme.typography().heading_large,
        HeadingLevel::Small => theme.typography().heading_small,
    }
}

/// A setting's label: the line that dominates its row — see
/// [`HyprnuxTheme::setting_label`] for the look. Pair it with
/// [`setting_description`], [`HyprnuxTheme::setting_description_gap`]
/// under it.
pub fn setting_label<'a, Message: 'a>(
    content: impl Into<String>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    role_text(content.into(), theme.setting_label(false), theme)
}

/// [`setting_label`] for a setting that can't be changed right now.
pub fn setting_label_disabled<'a, Message: 'a>(
    content: impl Into<String>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    role_text(content.into(), theme.setting_label(true), theme)
}

/// A setting's description: clearly quieter than its label — see
/// [`HyprnuxTheme::setting_description`]. Wraps at word boundaries.
pub fn setting_description<'a, Message: 'a>(
    content: impl Into<String>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    role_text(content.into(), theme.setting_description(false), theme)
}

/// [`setting_description`] under a [`setting_label_disabled`].
pub fn setting_description_disabled<'a, Message: 'a>(
    content: impl Into<String>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    role_text(content.into(), theme.setting_description(true), theme)
}

fn role_text<'a, Message: 'a>(
    content: String,
    role: TextRole,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    text(content)
        .font(role.font)
        .size(role.size)
        .style(theme.text_style(role.color))
        .wrapping(text::Wrapping::Word)
        .into()
}

/// Primary body text.
pub fn body<'a, Message: 'a>(content: &str, theme: &HyprnuxTheme) -> Element<'a, Message> {
    text(content.to_string())
        .font(theme.fonts().text)
        .size(theme.typography().body)
        .style(theme.text_style(theme.colors().text_primary))
        .into()
}

/// De-emphasized body text.
pub fn body_secondary<'a, Message: 'a>(
    content: &str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    text(content.to_string())
        .font(theme.fonts().text)
        .size(theme.typography().body)
        .style(theme.text_style(theme.colors().text_secondary))
        .into()
}

/// Small secondary text for descriptions and help text. KDE "Small" role —
/// `theme.fonts().small`, not the body text family.
pub fn caption<'a, Message: 'a>(content: &str, theme: &HyprnuxTheme) -> Element<'a, Message> {
    text(content.to_string())
        .font(theme.fonts().small)
        .size(theme.typography().caption)
        .style(theme.text_style(theme.colors().text_tertiary))
        .into()
}

/// A small icon + [`caption`] line — e.g. a lock glyph next to "Asks for
/// your password". Same size/color tokens as `caption` for both the icon
/// (`sizing.icon_small`, `text_tertiary`, same convention as
/// `components::data_display::status_indicator`'s icon+label row) and the
/// text, center-aligned so the glyph sits on the text's own baseline area
/// rather than its cap-height.
pub fn caption_with_icon<'a, Message: 'a>(
    icon: IconName,
    content: &str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    row![
        icon_text(icon, theme.sizing().icon_small)
            .style(theme.text_style(theme.colors().text_tertiary)),
        caption(content, theme),
    ]
    .spacing(theme.spacing().xxs)
    .align_y(iced::Alignment::Center)
    .into()
}

/// `caption`'s size at `text_secondary` weight — for a caption-sized line
/// that still needs to read as more prominent than the usual metadata tone
/// (e.g. a description directly under a row's title, next to a dimmer
/// `text_tertiary` timestamp on the same row).
pub fn caption_secondary<'a, Message: 'a>(
    content: &str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    text(content.to_string())
        .font(theme.fonts().small)
        .size(theme.typography().caption)
        .style(theme.text_style(theme.colors().text_secondary))
        .into()
}

/// `body`'s size at `text_tertiary` weight — metadata-weight text that
/// still needs a full-size line (e.g. a de-emphasized value in a
/// `key_value` row). Never on `Thin` — see `SemanticColors::text_tertiary`.
pub fn body_tertiary<'a, Message: 'a>(content: &str, theme: &HyprnuxTheme) -> Element<'a, Message> {
    text(content.to_string())
        .font(theme.fonts().text)
        .size(theme.typography().body)
        .style(theme.text_style(theme.colors().text_tertiary))
        .into()
}

/// Tiny metadata text. Font weight follows `theme.label_weight()` — see
/// `HyprnuxTheme::label_font`. Label is caption-sized (KDE "Small" role), so
/// this carries `theme.fonts().small` at the requested weight, not the body
/// text family.
pub fn label_text<'a, Message: 'a>(content: &str, theme: &HyprnuxTheme) -> Element<'a, Message> {
    text(content.to_string())
        .font(theme.label_font())
        .size(theme.typography().label)
        .style(theme.text_style(theme.colors().text_tertiary))
        .into()
}

/// Monospace text for code, paths, config values.
pub fn mono<'a, Message: 'a>(content: &str, theme: &HyprnuxTheme) -> Element<'a, Message> {
    text(content.to_string())
        .font(theme.fonts().mono)
        .size(theme.typography().mono)
        .style(theme.text_style(theme.colors().text_mono))
        .into()
}

/// Text colored by semantic meaning (success, warning, danger, info, accent).
pub fn colored_text<'a, Message: 'a>(
    content: &str,
    color: SemanticColor,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    text(content.to_string())
        .font(theme.fonts().text)
        .size(theme.typography().body)
        .style(theme.text_style(theme.colors().resolve(color)))
        .into()
}

/// A further, local solid backdrop directly behind a text run that must
/// still sit on `Thin`/`Thin`-adjacent glass (a dialog scrim, a badge drawn
/// over chrome) — the one place a literal backplate layers on top of the
/// tier's own fill, rather than threading a new primitive through every
/// `body()`/`heading()` call site (dense/multi-line copy needs a
/// guarantee stronger than any glass tier's screenshot-tuned alpha). Unlike every other surface in this crate, this one is **always**
/// `SurfaceLevel::opaque_floor` — not `resolve_tier_alpha` — regardless of
/// `material_mode()`: it exists specifically so a caller has an
/// always-legible option even in `Glass` mode, at a compact `radii().small`
/// corner (not `Thick`'s own `large` tier radius, since this is a small
/// chip-like backdrop, not a panel).
pub fn text_backplate<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let dark = theme.is_dark();
    let floor = SurfaceLevel::Thick.opaque_floor(dark);
    let alpha = if theme.increase_contrast() {
        (floor + 0.10).min(0.97)
    } else {
        floor
    };
    let style = crate::internal::materials::surface_style(
        SurfaceLevel::Thick,
        Elevation::Flat,
        dark,
        theme.surface_tint_for(SurfaceLevel::Thick),
        alpha,
        theme.radii().small,
    );
    container(content)
        .padding([theme.spacing().xxs, theme.spacing().xs])
        .style(style)
        .into()
}

/// Wraps `content` in [`text_backplate`] when `theme.text_legibility()`
/// requests it (`TextLegibility::Maximum` — see that enum's doc), otherwise
/// returns it unchanged. Shared by every `Thin`/`Recessed`-surface caller
/// that opts into the backplate treatment (sidebar nav items and
/// group headers in `components::layout`, the disclosure header in
/// `components::disclosure`) so they can't independently disagree on when
/// the backplate treatment kicks in.
pub fn recessed_legible_text<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let content = content.into();
    if theme.text_legibility().backplates_recessed_text() {
        text_backplate(content, theme)
    } else {
        content
    }
}
