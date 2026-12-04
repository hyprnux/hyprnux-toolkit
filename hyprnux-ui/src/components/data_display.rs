use iced::widget::{column, container, image, row, text};
use iced::{Background, Border, Color, ContentFit, Element, Length};

use crate::icons::{icon_text, IconName};
use crate::theme::{Elevation, FontRole, HyprnuxTheme, SurfaceLevel};
use crate::tokens::colors::SemanticColor;

/// KPI metric display card: label on top, large value, subtitle below.
/// Renders `Base` — these are meant to nest inside a `Regular` `section()`/
/// `card()`, and glass-on-glass is forbidden (stacked translucent tiers
/// lose legibility).
pub fn stat_card<'a, Message: 'a>(
    label: &str,
    value: &str,
    subtitle: &str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let style = theme.surface_style(SurfaceLevel::Base, Elevation::Flat);
    container(
        column![
            text(label.to_string())
                .font(theme.fonts().small)
                .size(theme.typography().label)
                .style(theme.text_style(theme.colors().text_secondary)),
            text(value.to_string())
                .size(theme.typography().heading_large)
                .font(theme.text_at_weight(theme.typography().weights.semibold))
                .style(theme.text_style(theme.colors().text_primary)),
            text(subtitle.to_string())
                .font(theme.fonts().small)
                .size(theme.typography().caption)
                .style(theme.text_style(theme.colors().text_secondary)),
        ]
        .spacing(theme.spacing().xxs),
    )
    .padding(theme.spacing().md)
    .width(Length::Fill)
    .style(style)
    .into()
}

/// Stat card with a leading Phosphor icon. Renders `Base` — see `stat_card`.
pub fn stat_card_with_icon<'a, Message: 'a>(
    icon_name: IconName,
    label: &str,
    value: &str,
    subtitle: &str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let style = theme.surface_style(SurfaceLevel::Base, Elevation::Flat);
    container(
        row![
            container(
                icon_text(icon_name, theme.sizing().icon_large * 1.5)
                    .style(theme.text_style(theme.colors().accent)),
            )
            .center_y(Length::Shrink),
            column![
                text(label.to_string())
                    .font(theme.fonts().small)
                    .size(theme.typography().label)
                    .style(theme.text_style(theme.colors().text_secondary)),
                text(value.to_string())
                    .size(theme.typography().heading_large)
                    .font(theme.text_at_weight(theme.typography().weights.semibold))
                    .style(theme.text_style(theme.colors().text_primary)),
                text(subtitle.to_string())
                    .font(theme.fonts().small)
                    .size(theme.typography().caption)
                    .style(theme.text_style(theme.colors().text_secondary)),
            ]
            .spacing(theme.spacing().xxs),
        ]
        .spacing(theme.spacing().md)
        .align_y(iced::Alignment::Center),
    )
    .padding(theme.spacing().md)
    .width(Length::Fill)
    .style(style)
    .into()
}

/// Compact card with icon, title, status indicator, and optional action.
/// Renders `Base` — see `stat_card`.
pub fn device_card<'a, Message: 'a>(
    icon_name: IconName,
    title: &str,
    status: impl Into<Element<'a, Message>>,
    action: Option<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let style = theme.surface_style(SurfaceLevel::Base, Elevation::Flat);

    let mut content = row![
        icon_text(icon_name, theme.sizing().icon_large)
            .style(theme.text_style(theme.colors().accent)),
        column![
            text(title.to_string())
                .font(theme.fonts().text)
                .size(theme.typography().body)
                .style(theme.text_style(theme.colors().text_primary)),
            status.into(),
        ]
        .spacing(theme.spacing().xxs)
        .width(Length::Fill),
    ]
    .spacing(theme.spacing().sm)
    .align_y(iced::Alignment::Center);

    if let Some(action_element) = action {
        content = content.push(action_element);
    }

    container(content)
        .padding(theme.spacing().sm)
        .width(Length::Fill)
        .style(style)
        .into()
}

/// Info + actions row in a glass card. Renders `Base` — see `stat_card`.
pub fn list_card<'a, Message: 'a>(
    left: impl Into<Element<'a, Message>>,
    right: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let style = theme.surface_style(SurfaceLevel::Base, Elevation::Flat);
    container(
        row![container(left).width(Length::Fill), right.into(),]
            .spacing(theme.spacing().sm)
            .align_y(iced::Alignment::Center),
    )
    .padding(theme.spacing().sm)
    .width(Length::Fill)
    .style(style)
    .into()
}

/// Key-column width for the `key_value` family at the default text size —
/// the "Label ..... Value" convention of settings pages, not a reusable
/// control-sizing token, so it lives here rather than in `Sizing`. It grows
/// with the text size ([`key_value_key_width`]).
const KEY_VALUE_KEY_WIDTH: f32 = 160.0;

/// The `key_value` family's key column width at the theme's text size:
/// 160 px at the default size, grown with the body text like the controls.
/// For a row that must line its value up with theirs.
pub fn key_value_key_width(theme: &HyprnuxTheme) -> f32 {
    KEY_VALUE_KEY_WIDTH * theme.text_growth()
}

/// Builds the key column shared by the horizontal `key_value` family: a
/// fixed width (grown with the text size, like the controls) where a key
/// longer than the column wraps at word boundaries and the row grows
/// taller. It never truncates: a clipped key ("Persistent keepalive
/// (sec…") loses the one piece of text that says what the value means,
/// and translations run longer than the English. A single word wider than
/// the column breaks between glyphs as a last resort.
fn key_column<'a, Message: 'a>(key: &str, theme: &HyprnuxTheme) -> Element<'a, Message> {
    key_cell(
        text(key.to_string())
            .font(theme.fonts().text)
            .size(theme.typography().body)
            .style(theme.text_style(theme.colors().text_secondary))
            .wrapping(text::Wrapping::WordOrGlyph)
            .shaping(text::Shaping::Advanced),
        theme,
    )
}

/// Any `key` in the key column's width ([`key_value_key_width`]).
fn key_cell<'a, Message: 'a>(
    key: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    container(key).width(key_value_key_width(theme)).into()
}

/// Horizontal `Label: Value` row — a fixed-width key column (160 px at the
/// default text size; a long key wraps, see [`key_column`]), not a growing
/// `FillPortion` split, so values line up from row to row. The key and value top-align, so
/// a wrapped key keeps the value on its first line. Long values never
/// wrap; they're single-line and clipped at the container edge instead
/// (`key_value_wrap` wraps them). No tooltip-on-hover for the full value
/// yet; add one here with `components::tooltip`.
pub fn key_value<'a, Message: 'a>(
    key: &str,
    value: &str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    row![
        key_column(key, theme),
        container(
            text(value.to_string())
                .font(theme.fonts().text)
                .size(theme.typography().body)
                .style(theme.text_style(theme.colors().text_primary))
                .wrapping(text::Wrapping::None)
                .shaping(text::Shaping::Advanced),
        )
        .width(Length::Fill)
        .clip(true),
    ]
    .spacing(theme.spacing().sm)
    .into()
}

/// `key_value`, but the value wraps at word boundaries instead of clipping
/// to one line — for a long read-only value (e.g. a sentence-length `info`
/// control tip) where losing text past the row's right edge is worse than
/// the row growing taller. Same fixed key column as `key_value`; only the
/// value side's `Wrapping`/`clip` differ, and the row is not vertically
/// centered (`key_value`'s `align_y` default) since the two
/// sides may legitimately differ in height — the key stays top-aligned
/// with the value's first line instead of drifting to the wrapped block's
/// vertical center.
///
/// The value `text` carries `Wrapping::Word` + `width(Length::Fill)`, so it
/// is never clipped, even at the showcase's 1000 px floor. The row also
/// declares `.width(Length::Fill)`, following the convention every other
/// `Length::Fill`-child row in this crate follows (see
/// `iced_widget::Row::from_vec`'s own doc: "if any of the children have a
/// `Length::Fill` strategy, you will need to call `Row::width`..."). That
/// declaration is cosmetic here, not load-bearing: this row is a *column*
/// child (`key_value_section`'s `column![...]`), and a column's flex
/// resolve (`iced_core::layout::flex::resolve`, iced 0.14) hands a
/// non-fill-cross child the column's own full inherited cross bound
/// (`max_cross`) regardless of the row's own `Shrink` — the row's own width
/// setting only changes what *the row itself* reports back to its parent
/// (shrink-to-content vs. full fill), not what bound its own `Fill` value
/// text gets to wrap against.
pub fn key_value_wrap<'a, Message: 'a>(
    key: &str,
    value: &str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    key_value_wrap_row(key_column(key, theme), value, theme)
}

/// [`key_value_wrap`] with any element as its key (an icon before the key
/// text, say), laid out in the same key column, so its value lines up
/// with the plain rows' values. Style the key as [`key_value_wrap`] does
/// (body size, `text_secondary`) to match them.
pub fn key_value_wrap_with<'a, Message: 'a>(
    key: impl Into<Element<'a, Message>>,
    value: &str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    key_value_wrap_row(key_cell(key, theme), value, theme)
}

fn key_value_wrap_row<'a, Message: 'a>(
    key: Element<'a, Message>,
    value: &str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    row![
        key,
        text(value.to_string())
            .font(theme.fonts().text)
            .size(theme.typography().body)
            .style(theme.text_style(theme.colors().text_primary))
            .wrapping(text::Wrapping::Word)
            .width(Length::Fill),
    ]
    .spacing(theme.spacing().sm)
    .width(Length::Fill)
    .into()
}

/// `key_value`, with the value rendered in `FONT_MONO` — paths, hex colors,
/// versions.
pub fn key_value_mono<'a, Message: 'a>(
    key: &str,
    value: &str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    row![
        key_column(key, theme),
        container(
            text(value.to_string())
                .font(theme.fonts().mono)
                .size(theme.typography().mono)
                .style(theme.text_style(theme.colors().text_mono))
                .wrapping(text::Wrapping::None)
                .shaping(text::Shaping::Advanced),
        )
        .width(Length::Fill)
        .clip(true),
    ]
    .spacing(theme.spacing().sm)
    .into()
}

/// Vertical `Label` above `Value`.
pub fn key_value_vertical<'a, Message: 'a>(
    key: &str,
    value: &str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    column![
        text(key.to_string())
            .font(theme.fonts().small)
            .size(theme.typography().label)
            .style(theme.text_style(theme.colors().text_secondary)),
        text(value.to_string())
            .font(theme.fonts().text)
            .size(theme.typography().body)
            .style(theme.text_style(theme.colors().text_primary)),
    ]
    .spacing(theme.spacing().xxs)
    .into()
}

/// Colored tag pill badge — a fully opaque, saturated fill rather than a
/// low-alpha tint layered over an unknown page/card background.
///
/// **Why opaque:** a low-alpha tinted fill alpha-blends against *whatever
/// the badge happens to sit on*, which this component has no way to know —
/// on a light-mode surface a 28%-alpha tint measured only 1.13-1.27:1
/// pill-vs-surface (the pill nearly disappearing into the page), and
/// semantic-colored text on top of that same unreliable fill would have no
/// contrast guarantee at all. Badge text also never reads
/// `designSystem.textLegibility` (that axis only tunes the
/// `text_secondary`/`text_tertiary`/`text_disabled` scale — see
/// [`crate::tokens::colors::TextLegibility`]). Making the fill fully opaque
/// (`pill_color`, alpha forced to `1.0`) removes the "unknown backdrop"
/// problem entirely for the fill/text pair this function actually controls:
/// text ink is chosen at render time between white and near-black,
/// whichever clears WCAG AA (`>=4.5:1`, [`contrast_ratio`]) against that
/// *known* solid fill — every semantic color in both themes clears it with
/// margin either way today (worst case, light-mode `accent`, 4.78:1), so
/// this needs no per-color lookup table and stays correct automatically if
/// a semantic hue is ever retuned, unlike a hardcoded ink choice would.
///
/// Pill-vs-surface (not text-vs-pill) is a separate, honestly-reported gap
/// rather than a guarantee: measured at 5.68:1/6.25:1 (dark,
/// Success/Warning) but only 1.37:1/1.16:1 (light) against a card surface
/// — well under the 3:1 non-text-UI guideline, since `Success`/`Warning`'s
/// light-theme hues (`#6DC096`/`#D9BD49`) are themselves close in luminance
/// to the light card fill they're most often shown on. The pills still read
/// apart from the surface at a glance via hue/saturation, not just
/// luminance, so this isn't the "pill disappears" failure the opaque fill
/// avoids — but it is not "trivially distinguishable... regardless of
/// theme" either, and closing the gap would mean darkening/desaturating
/// the light-theme `Success`/`Warning` semantic colors themselves (used well
/// beyond this one component), not a `badge`-local change.
///
/// [`contrast_ratio`]: crate::contrast::contrast_ratio
pub fn badge<'a, Message: 'a>(
    label: &str,
    color: SemanticColor,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let resolved_color = theme.colors().resolve(color);
    let pill_color = Color {
        a: 1.0,
        ..resolved_color
    };
    let ink = if crate::contrast::contrast_ratio(Color::WHITE, pill_color)
        >= crate::contrast::contrast_ratio(Color::BLACK, pill_color)
    {
        Color::WHITE
    } else {
        Color::BLACK
    };
    // A faint edge in the chosen ink, not the semantic hue itself — enough
    // to define the pill's boundary on a same-hue background without
    // fighting the fill/text contrast this function just computed.
    let border_color = Color::from_rgba(ink.r, ink.g, ink.b, 0.18);
    let pill_radius = theme.radii().pill;

    container(
        text(label.to_string())
            .size(theme.typography().label)
            .font(theme.font_at_weight(FontRole::Small, theme.typography().weights.medium))
            .style(theme.text_style(ink)),
    )
    .padding([theme.spacing().xxs, theme.spacing().xs])
    .height(theme.sizing().badge_height)
    .center_y(Length::Shrink)
    .style(move |_theme: &iced::Theme| container::Style {
        background: Some(Background::Color(pill_color)),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: pill_radius.into(),
        },
        ..Default::default()
    })
    .into()
}

/// Colored dot + label for status display. Uses the real `IconName::Circle`
/// glyph rather than a literal `"●"` text glyph, so it's sized consistently
/// with every other icon in the system instead of relying on font metrics.
pub fn status_indicator<'a, Message: 'a>(
    label: &str,
    color: SemanticColor,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let dot_color = theme.colors().resolve(color);
    row![
        icon_text(IconName::Circle, theme.sizing().icon_small).style(theme.text_style(dot_color)),
        text(label.to_string())
            .font(theme.fonts().small)
            .size(theme.typography().caption)
            .style(theme.text_style(theme.colors().text_primary)),
    ]
    .spacing(theme.spacing().xxs)
    .align_y(iced::Alignment::Center)
    .into()
}

/// Placeholder for an empty content area: a large icon, a message and a
/// description, each line centered, then an optional action. No panel of
/// its own, so it reads the same on every surface; [`empty_state_framed`]
/// puts it in one. It doesn't center itself vertically: in a
/// [`page_fill`](super::page_fill) body, wrap it in
/// `container(..).center(Length::Fill)`.
pub fn empty_state<'a, Message: Clone + 'a>(
    icon_name: IconName,
    message: &str,
    description: &str,
    action: Option<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    empty_state_shell(
        empty_state_content(icon_name, message, description, action, theme),
        theme,
    )
    .into()
}

/// [`empty_state`] on a `Base`/`Flat` panel — see `stat_card` — edged
/// with `border_subtle`, for an empty area whose bounds must show (an
/// empty map or canvas): the panel alone fades into a light surface.
pub fn empty_state_framed<'a, Message: Clone + 'a>(
    icon_name: IconName,
    message: &str,
    description: &str,
    action: Option<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let panel = theme.surface_style(SurfaceLevel::Base, Elevation::Flat);
    let edge = iced::Border {
        color: theme.colors().border_subtle,
        width: 1.0,
        radius: theme.radii_for(SurfaceLevel::Base).into(),
    };
    empty_state_shell(
        empty_state_content(icon_name, message, description, action, theme),
        theme,
    )
    .style(move |t: &iced::Theme| iced::widget::container::Style {
        border: edge,
        ..panel(t)
    })
    .into()
}

/// The full-width, padded box both empty states center their content in.
fn empty_state_shell<'a, Message: 'a>(
    content: Element<'a, Message>,
    theme: &HyprnuxTheme,
) -> iced::widget::Container<'a, Message> {
    container(content)
        .width(Length::Fill)
        .padding(theme.spacing().xxl)
        .center_x(Length::Fill)
}

fn empty_state_content<'a, Message: Clone + 'a>(
    icon_name: IconName,
    message: &str,
    description: &str,
    action: Option<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    // `width(Fill)` on each line, so a line that wraps centers too.
    let mut content = column![
        icon_text(icon_name, theme.sizing().icon_large * 2.0)
            .style(theme.text_style(theme.colors().text_tertiary)),
        text(message.to_string())
            .font(theme.fonts().text)
            .size(theme.typography().heading_small)
            .width(Length::Fill)
            .align_x(iced::alignment::Horizontal::Center)
            .style(theme.text_style(theme.colors().text_secondary)),
        text(description.to_string())
            .font(theme.fonts().small)
            .size(theme.typography().caption)
            .width(Length::Fill)
            .align_x(iced::alignment::Horizontal::Center)
            .style(theme.text_style(theme.colors().text_tertiary)),
    ]
    .spacing(theme.spacing().sm)
    .align_x(iced::Alignment::Center);

    if let Some(action_element) = action {
        content = content.push(action_element);
    }

    container(content)
        .max_width(360.0)
        .align_x(iced::Alignment::Center)
        .into()
}

/// A round profile photo: `photo` fills a `size`-px circle
/// (`ContentFit::Cover`, centered, so a non-square photo is cropped, never
/// squashed). Without a photo it is [`avatar`] with `initials`, so a user
/// row keeps its place and its look while a photo loads or when there is
/// none. The caller decodes and checks the file and passes the handle
/// (`image::Handle::from_rgba`, or `from_path` for PNG/JPEG/WebP).
pub fn avatar_image<'a, Message: 'a>(
    photo: Option<image::Handle>,
    initials: &str,
    size: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    match photo {
        None => avatar(initials, size, theme),
        Some(handle) => image(handle)
            .width(size)
            .height(size)
            .content_fit(ContentFit::Cover)
            .border_radius(size / 2.0)
            .into(),
    }
}

/// Circular avatar / identifier with accent background.
pub fn avatar<'a, Message: 'a>(
    initials_or_icon: &str,
    size: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    // `accent_strong`, not plain `accent`: the initials/icon text rendered
    // on top is `text_on_accent`, so this is a text-bearing accent fill —
    // see `SemanticColors::accent_strong`'s doc.
    let accent = theme.colors().accent_strong;
    let bg_color = Color::from_rgba(accent.r, accent.g, accent.b, 0.80);

    // `center_x`/`center_y` set width/height to their *argument*, which
    // would clobber the fixed `size` set just above and stretch the
    // avatar to fill its parent row/column instead of staying a `size`x
    // `size` circle. `align_x`/`align_y` only center the text glyph
    // inside the already-fixed box.
    container(
        text(initials_or_icon.to_string())
            .font(theme.fonts().text)
            .size(size * 0.5)
            .style(theme.text_style(theme.colors().text_on_accent)),
    )
    .width(size)
    .height(size)
    .align_x(iced::Alignment::Center)
    .align_y(iced::Alignment::Center)
    .style(move |_theme: &iced::Theme| container::Style {
        background: Some(Background::Color(bg_color)),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: (size / 2.0).into(),
        },
        ..Default::default()
    })
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::appearance::FontPrefs;

    #[test]
    fn the_key_column_grows_with_the_text() {
        let mut theme = HyprnuxTheme::new(true);
        assert_eq!(key_value_key_width(&theme), 160.0);
        theme.set_fonts(&FontPrefs {
            scale: 1.5,
            ..FontPrefs::default()
        });
        let grown = key_value_key_width(&theme);
        assert!((grown - 160.0 * theme.typography().body / 14.0).abs() < 1e-3);
        assert!(grown > 160.0);
    }
}
