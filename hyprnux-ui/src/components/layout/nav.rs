//! Navigation entries: section labels, nav items in every form (badge, tinted,
//! disabled, indented, icon only, rail) and group headers.

use iced::widget::column;

use super::*;
use crate::components::item_icon::{
    item_icon_in, item_icon_side, tile_side, tinted_tile, ItemIcon,
};
use crate::components::tooltip::{tooltip_rich, tooltip_rich_open, RichTooltip, TooltipPosition};

/// Section header for grouping related nav items: an 11px uppercase
/// `text_tertiary` label with 8px of top spacing. iced 0.14's `text`
/// widget has no letter-spacing/tracking field (checked `iced_core::text`
/// and docs.rs) — uppercasing is the closest available approximation of
/// the spec's "uppercase tracking".
pub fn nav_section<'a, Message: 'a>(label: &str, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let label: Element<'a, Message> = text(label.to_uppercase())
        .font(theme.font_at_weight(FontRole::Small, theme.typography().weights.medium))
        .size(theme.typography().label)
        .style(theme.text_style(theme.colors().text_tertiary))
        .into();
    container(recessed_text(label, theme))
        .padding(Padding {
            top: theme.spacing().xs,
            right: theme.spacing().sm,
            bottom: 0.0,
            left: theme.spacing().sm,
        })
        .into()
}

/// Sidebar navigation button with icon and label — the shipped, only nav
/// selection style: `accent` at 18% alpha fills the whole row, `text_primary`
/// label/icon. It is not a caller-selectable style.
///
/// The label is vertically centered via a `center_y`-sized wrapper
/// container rather than relying on `iced::widget::Button`'s own layout:
/// `Button` positions its content at the padding box's top-left
/// (`iced_core::layout::padded`/`positioned` apply no alignment), so a
/// `Length::Shrink` row inside a taller fixed-height button sits flush to
/// the top, not centered.
/// Wrapping the row in `container(..).center_y(Length::Fixed(h))` (which, in
/// iced 0.14, both *sets* the container's height to `h` and centers its
/// child within it — see `Container::center_y`) fixes that, since `Button`
/// then merely places an already-`h`-tall box at (0, 0). `line_height`
/// pinned to `Relative(1.0)` on the label removes DM Sans's own line-height
/// leading so the glyph's ink, not its line box, is what gets centered.
///
/// `icon_text` renders the Phosphor glyph through the same
/// `iced::widget::Text`, so it has the identical issue: with no explicit
/// `line_height`, the glyph would get iced's default `Relative(1.3)` line
/// box, `align_y(Center)` then centering that oversized (mostly-empty) box
/// within the row rather than the glyph's own ink — the icon would read
/// visibly lower than the label sitting right next to it. The icon pins
/// `line_height(Relative(1.0))` too, like the label (and like
/// `components::keycaps`' key labels).
///
/// Keyboard-focusable via [`crate::components::focus::focusable`]:
/// Tab/Shift+Tab traversal, a drawn `border_focus` ring at
/// `nav_button_style`'s own `radii_for(SurfaceLevel::Regular)`, and
/// `Enter`/`Space` activating `on_press`.
pub fn nav_item<'a, Message: Clone + 'a>(
    icon_name: IconName,
    label: &str,
    is_active: bool,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    nav_item_with_badge(icon_name, label, is_active, None, on_press, theme)
}

/// [`nav_item`] with a badge at its end: a count ("99+" past 99,
/// nothing for 0) or a short word. `None`, or a zero count, draws exactly
/// a [`nav_item`]. The label wraps where the row is short; see
/// [`nav_item_with`] to cut it instead. Still one Tab stop; the badge is
/// part of the row.
pub fn nav_item_with_badge<'a, Message: Clone + 'a>(
    icon_name: IconName,
    label: &str,
    is_active: bool,
    badge: Option<NavBadge>,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    nav_item_with(
        icon_name,
        label,
        is_active,
        NavItemOptions {
            badge,
            ..NavItemOptions::default()
        },
        on_press,
        theme,
    )
}

/// [`nav_item_with`]'s options, built with `..Default::default()`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NavItemOptions {
    /// At the row's end, as [`nav_item_with_badge`]'s. `None`, or a zero
    /// count, draws none.
    pub badge: Option<NavBadge>,
    /// With a badge, the label gives way to it where the row is short (an
    /// indented entry, a long name): one line cut with "…", its whole text
    /// in a tooltip while cut, never the pill broken over two lines. Off:
    /// the label wraps. Without a badge the label is a [`nav_item`]'s.
    pub cut_label: bool,
}

/// [`nav_item`] with [`NavItemOptions`]: a badge at its end, and the label
/// cut rather than wrapped beside it. One Tab stop.
pub fn nav_item_with<'a, Message: Clone + 'a>(
    icon_name: IconName,
    label: &str,
    is_active: bool,
    options: NavItemOptions,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let NavItemOptions { badge, cut_label } = options;
    let text_color = nav_text_color(theme, is_active);
    let legible = |content: Element<'a, Message>| {
        if is_active {
            content
        } else {
            recessed_text(content, theme)
        }
    };

    let content = match badge.as_ref().and_then(|badge| nav_badge(badge, theme)) {
        Some(badge) if !cut_label => row![
            legible(nav_item_content(icon_name, label, text_color, theme).into()),
            Space::new().width(Length::Fill),
            badge
        ]
        .align_y(iced::Alignment::Center)
        .into(),
        Some(badge) => {
            let label = row![
                nav_icon(icon_name, text_color, theme),
                crate::primitives::text_ellipsis(label, theme)
                    .font(theme.label_font())
                    .size(theme.typography().body)
                    .color(text_color)
                    .tooltip_when_cut(),
            ]
            .spacing(theme.spacing().xs)
            .align_y(iced::Alignment::Center)
            .width(Length::Fill);
            row![legible(label.into()), badge]
                .spacing(theme.spacing().xs)
                .align_y(iced::Alignment::Center)
                .into()
        }
        None => legible(nav_item_content(icon_name, label, text_color, theme).into()),
    };

    nav_row_button(content, is_active, on_press, theme.spacing().sm, theme)
}

/// A sidebar entry's shell around `content`: centred on the entry's height
/// with the label's optical offset, `inset` on each side, the nav fill,
/// one Tab stop sending `on_press`. Shared by every full-width entry, so
/// their labels keep one baseline down a sidebar that mixes them.
fn nav_row_button<'a, Message: Clone + 'a>(
    content: Element<'a, Message>,
    is_active: bool,
    on_press: Message,
    inset: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let h = theme.sizing().nav_item_height;
    let centered = container(content)
        .width(Length::Fill)
        .center_y(Length::Fixed(h))
        .padding(Padding {
            top: theme.typography().label_optical_offset_y,
            ..Padding::ZERO
        });

    let activate = on_press.clone();
    let button = iced::widget::button(centered)
        .width(Length::Fill)
        .height(h)
        .padding([0.0, inset])
        .style(nav_button_style(theme, is_active, false))
        .on_press(on_press);
    focusable(
        button,
        Some(activate),
        theme.radii_for(SurfaceLevel::Regular),
        theme,
    )
}

/// A nav entry whose icon sits on a tile of its own colour, `count` at the
/// end of the line in quiet text (not [`nav_item_with_badge`]'s accent
/// pill): a list of categories. `tint` comes from the caller and is
/// softened in the dark theme; the icon's ink is white or black, at 3:1 on
/// the tile at least. Active, it keeps the standard active fill. One Tab
/// stop.
pub fn nav_item_tinted<'a, Message: Clone + 'a>(
    icon_name: IconName,
    tint: Color,
    label: &str,
    count: Option<u32>,
    is_active: bool,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let text_color = nav_text_color(theme, is_active);
    let label = text(label.to_string())
        .font(theme.label_font())
        .size(theme.typography().body)
        .line_height(LineHeight::Relative(1.0))
        .style(theme.text_style(text_color))
        .align_y(Vertical::Center);
    let mut words = row![container(label).width(Length::Fill)].align_y(iced::Alignment::Center);
    if let Some(count) = count {
        words = words.push(
            text(count.to_string())
                .font(theme.fonts().text)
                .size(theme.typography().caption)
                .line_height(LineHeight::Relative(1.0))
                .style(theme.text_style(theme.colors().text_secondary)),
        );
    }
    // Label and count recessed together on bare glass, as `nav_item`'s.
    let words: Element<'a, Message> = if is_active {
        words.into()
    } else {
        recessed_text(words, theme)
    };
    let content = row![
        tinted_tile(icon_name, tint, theme.sizing().nav_icon, theme),
        words
    ]
    .spacing(theme.spacing().xs)
    .align_y(iced::Alignment::Center);
    // The tile's own margin brings its glyph onto the plain entries' column.
    nav_row_button(
        content.into(),
        is_active,
        on_press,
        theme.spacing().xs,
        theme,
    )
}

/// The rail's [`nav_item_tinted`]: the tile alone, larger, the label in a
/// tooltip. As wide as [`nav_item_rail`] (`nav_rail_item_width`). One Tab
/// stop.
pub fn nav_item_rail_tinted<'a, Message: Clone + 'a>(
    icon_name: IconName,
    tint: Color,
    label: &str,
    is_active: bool,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let w = theme.sizing().nav_rail_item_width;
    let tile = tinted_tile(icon_name, tint, theme.sizing().icon_medium, theme);
    let centered = container(tile)
        .center_x(Length::Fixed(w))
        .padding([theme.spacing().xs, 0.0]);
    let activate = on_press.clone();
    let button = iced::widget::button(centered)
        .width(w)
        .padding(0.0)
        .style(nav_button_style(theme, is_active, false))
        .on_press(on_press);
    let item = focusable(
        button,
        Some(activate),
        theme.radii_for(SurfaceLevel::Regular),
        theme,
    );
    with_reason(item, Some(label), theme)
}

/// A [`nav_item`] that can't be chosen yet (a page that doesn't exist
/// yet): `text_disabled` ink, no hover, skipped by Tab, nothing on click.
/// `reason`, when given, shows as a tooltip ("Coming soon"). Same size and
/// layout as an enabled item, so a list mixing both stays aligned.
pub fn nav_item_disabled<'a, Message: 'a>(
    icon_name: IconName,
    label: &str,
    reason: Option<&str>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let content = nav_item_content(icon_name, label, theme.colors().text_disabled, theme);
    let row = container(recessed_text(content, theme))
        .width(Length::Fill)
        .center_y(Length::Fixed(theme.sizing().nav_item_height))
        .padding(Padding {
            top: theme.typography().label_optical_offset_y,
            right: theme.spacing().sm,
            bottom: 0.0,
            left: theme.spacing().sm,
        });
    with_reason(row, reason, theme)
}

/// The compact sidebar's [`nav_item_disabled`]: the icon alone, dimmed, at
/// [`nav_item_icon_only`]'s size; `reason` shows as a tooltip, and the
/// label is worth giving there, since nothing else names the item.
pub fn nav_item_icon_only_disabled<'a, Message: 'a>(
    icon_name: IconName,
    reason: Option<&str>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let h = theme.sizing().nav_item_height;
    let icon = nav_icon_content(icon_name, theme.colors().text_disabled, theme);
    let cell = container(recessed_text(icon, theme))
        .center_x(Length::Fixed(h))
        .center_y(Length::Fixed(h));
    with_reason(cell, reason, theme)
}

/// The rail's [`nav_item_disabled`]: icon over label, both dimmed, at
/// [`nav_item_rail`]'s size.
pub fn nav_item_rail_disabled<'a, Message: 'a>(
    icon_name: IconName,
    label: &str,
    reason: Option<&str>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let content = nav_rail_content(
        &ItemIcon::Glyph(icon_name),
        RailLabel {
            text: label,
            ink: theme.colors().text_disabled,
            accented: false,
            cut: false,
            tooltip_when_cut: false,
        },
        None,
        theme,
    );
    let cell = container(recessed_text(content, theme))
        .center_x(Length::Fixed(theme.sizing().nav_rail_item_width))
        .padding([rail_entry_inset(false, theme), 0.0]);
    with_reason(cell, reason, theme)
}

/// A [`nav_item`]'s icon and label in `ink`, shared by the enabled and
/// disabled items so both keep the same layout.
fn nav_item_content<'a, Message: 'a>(
    icon_name: IconName,
    label: &str,
    ink: Color,
    theme: &HyprnuxTheme,
) -> iced::widget::Row<'a, Message> {
    row![
        nav_icon(icon_name, ink, theme),
        text(label.to_string())
            .font(theme.label_font())
            .size(theme.typography().body)
            .line_height(LineHeight::Relative(1.0))
            .style(theme.text_style(ink))
            .align_y(Vertical::Center),
    ]
    .spacing(theme.spacing().xs)
    .align_y(iced::Alignment::Center)
}

/// A full-width entry's icon, in `ink`, its line box pinned like its
/// label's (see [`nav_item`]).
fn nav_icon<'a>(icon_name: IconName, ink: Color, theme: &HyprnuxTheme) -> iced::widget::Text<'a> {
    icon_text(icon_name, theme.sizing().nav_icon)
        .style(theme.text_style(ink))
        .line_height(LineHeight::Relative(1.0))
        .align_y(Vertical::Center)
}

/// The room above and below a rail entry's content: `spacing.xs`, less,
/// for a cut label's entry, the margin its icon's tile box adds, so a
/// glyph keeps `spacing.xs` above it and a tile reaches into that margin.
fn rail_entry_inset(cut: bool, theme: &HyprnuxTheme) -> f32 {
    if !cut {
        return theme.spacing().xs;
    }
    let glyph = theme.sizing().icon_medium;
    theme.spacing().xs - (tile_side(glyph, theme) - glyph) / 2.0
}

/// A rail entry's label as [`nav_rail_content`] draws it.
struct RailLabel<'s> {
    text: &'s str,
    ink: Color,
    /// The label in `accent_text`, semibold (an open entry's, by choice).
    accented: bool,
    /// One line cut with "…", the icon in a tile's box; else the label
    /// wraps under a bare icon.
    cut: bool,
    /// Its whole text in a tooltip while it is cut. Off when the entry has
    /// a tooltip of its own that already names it.
    tooltip_when_cut: bool,
}

/// A rail entry's icon over its label: the icon (`icon_medium`, a tile
/// round it for [`ItemIcon::Tile`]/[`ItemIcon::Initial`]) with `badge` on
/// its top-right corner, the label under it, centred, wrapping to the
/// entry's width. Cut ([`RailLabel::cut`]), the label is one line cut with
/// "…" and the icon sits in a tile's box whatever its kind, so every entry
/// of a rail, glyphs and tiles mixed, is one height and the rail keeps its
/// rhythm.
fn nav_rail_content<'a, Message: 'a>(
    icon: &ItemIcon,
    label: RailLabel<'_>,
    badge: Option<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> iced::widget::Column<'a, Message> {
    let glyph = theme.sizing().icon_medium;
    let side = item_icon_side(icon, glyph, theme);
    let art = item_icon_in(icon, glyph, label.ink, theme);
    let art: Element<'a, Message> = match badge {
        Some(badge) => on_icon_corner(art, badge, iced::Point::ORIGIN, side),
        None => art,
    };
    let (ink, font) = if label.accented {
        (
            theme.accent_text(),
            theme.text_at_weight(theme.typography().weights.semibold),
        )
    } else {
        (label.ink, theme.label_font())
    };
    if !label.cut {
        return column![
            art,
            text(label.text.to_string())
                .font(font)
                .size(theme.typography().label)
                .line_height(LineHeight::Relative(1.0))
                .align_x(Horizontal::Center)
                .style(theme.text_style(ink)),
        ]
        .spacing(theme.spacing().xxs)
        .align_x(iced::Alignment::Center);
    }
    let room = tile_side(glyph, theme);
    let art = container(art)
        .center_x(Length::Fixed(room))
        .center_y(Length::Fixed(room));
    let mut line = crate::primitives::text_ellipsis(label.text, theme)
        .size(theme.typography().label)
        .font(font)
        .color(ink)
        .line_height(1.0)
        .width(Length::Shrink);
    if label.tooltip_when_cut {
        line = line.tooltip_when_cut();
    }
    // The label keeps a margin inside the entry's pill.
    let line = container(line)
        .center_x(Length::Fill)
        .padding([0.0, theme.spacing().xxs]);
    column![art, line]
        .spacing(theme.spacing().xxs)
        .align_x(iced::Alignment::Center)
        .width(Length::Fill)
}

/// A [`nav_item_icon_only`]'s icon, in `ink`.
fn nav_icon_content<'a>(
    icon_name: IconName,
    ink: Color,
    theme: &HyprnuxTheme,
) -> iced::widget::Text<'a> {
    icon_text(icon_name, theme.sizing().nav_icon)
        .style(theme.text_style(ink))
        .line_height(LineHeight::Relative(1.0))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
}

/// `content`, with `reason` as its tooltip when there is one.
fn with_reason<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    reason: Option<&str>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    match reason {
        Some(reason) => crate::components::tooltip::tooltip(
            content,
            reason,
            crate::components::tooltip::TooltipPosition::Right,
            theme,
        ),
        None => content.into(),
    }
}

/// Resolves a nav item's icon/label color: `text_secondary` inactive,
/// `text_primary` active (the pill's own fill carries the selected cue).
fn nav_text_color(theme: &HyprnuxTheme, is_active: bool) -> Color {
    if is_active {
        theme.colors().text_primary
    } else {
        theme.colors().text_secondary
    }
}

/// `primitives::text::recessed_legible_text`, applied only to a nav item's
/// *inactive* rendering — the active state's `text_primary` ink already
/// clears AA in every measured case, and it sits on the pill's own accent
/// fill rather than raw `Thin` glass, so it needs no backplate.
fn recessed_text<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    recessed_legible_text(content, theme)
}

/// Shared nav-button style: `radii_for(Regular)`, `accent` at 18% alpha
/// when active, `hover_overlay`/`pressed_overlay` otherwise, the hover fill
/// at rest too when `highlighted` (a capture's forced hover). Backs both
/// [`nav_item`] and [`nav_item_icon_only`] so expanded/compact sidebars
/// share identical row treatment.
fn nav_button_style(
    theme: &HyprnuxTheme,
    is_active: bool,
    highlighted: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style + 'static {
    let radius = theme.radii_for(SurfaceLevel::Regular);
    let hover_overlay = theme.colors().hover_overlay;
    let pressed_overlay = theme.colors().pressed_overlay;
    let text_color = nav_text_color(theme, is_active);
    let selected_fill = Background::Color(theme.selection_fill());

    move |_theme: &Theme, status: button::Status| {
        let background = if is_active {
            Some(selected_fill)
        } else {
            match status {
                _ if highlighted => Some(Background::Color(hover_overlay)),
                button::Status::Hovered => Some(Background::Color(hover_overlay)),
                button::Status::Pressed => Some(Background::Color(pressed_overlay)),
                _ => None,
            }
        };

        button::Style {
            background,
            text_color,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: radius.into(),
            },
            shadow: Shadow::default(),
            snap: false,
        }
    }
}

/// Collapsible group header in sidebar navigation.
/// Shows a chevron (▶/▼) + optional icon + label. Click toggles expand state.
///
/// Keyboard-focusable via [`crate::components::focus::focusable`]:
/// Tab/Shift+Tab traversal, a drawn `border_focus` ring at the same
/// `radii_for(SurfaceLevel::Regular)` radius `theme.button_style`'s `Ghost`
/// variant renders at, and `Enter`/`Space` activating `on_toggle`.
pub fn nav_group_header<'a, Message: Clone + 'a>(
    icon_name: Option<IconName>,
    label: &str,
    is_expanded: bool,
    on_toggle: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let btn_style = theme.button_style(crate::theme::ButtonVariant::Ghost);
    // The same ink as an inactive `nav_item`: a group header is a
    // sidebar row like the others. `text_tertiary` read almost like them in
    // dark but much paler in light.
    let text_color = nav_text_color(theme, false);
    let chevron = if is_expanded {
        IconName::CaretDown
    } else {
        IconName::CaretRight
    };

    let mut content = row![]
        .spacing(theme.spacing().xs)
        .align_y(iced::Alignment::Center);

    if let Some(icon) = icon_name {
        content = content
            .push(icon_text(icon, theme.sizing().icon_medium).style(theme.text_style(text_color)));
    }

    content = content.push(
        text(label.to_string())
            .size(theme.typography().body)
            .font(theme.label_font())
            .style(theme.text_style(text_color)),
    );

    content = content.push(iced::widget::Space::new().width(Length::Fill));
    content = content
        .push(icon_text(chevron, theme.sizing().icon_small).style(theme.text_style(text_color)));
    // And the same legibility backplate as an inactive `nav_item`.
    let content = recessed_text(content, theme);

    let activate = on_toggle.clone();
    let button = iced::widget::button(content)
        .width(Length::Fill)
        .padding([theme.spacing().xs, theme.spacing().sm])
        .style(btn_style)
        .on_press(on_toggle);
    focusable(
        button,
        Some(activate),
        theme.radii_for(SurfaceLevel::Regular),
        theme,
    )
}

/// Sidebar navigation button indented for use inside a group.
pub fn nav_item_indented<'a, Message: Clone + 'a>(
    icon_name: IconName,
    label: &str,
    is_active: bool,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    nav_item_indented_with_badge(icon_name, label, is_active, None, on_press, theme)
}

/// [`nav_item_indented`] with [`nav_item_with_badge`]'s badge at its end
/// (a count or a short word, the same pill, the same tokens): a page
/// inside a group that says something about itself (a count, or a short
/// word such as "Not verified"). Beside a badge the label is one line cut
/// with "…" ([`NavItemOptions::cut_label`]). `None`, or a zero count,
/// draws exactly a [`nav_item_indented`]. Still one Tab stop.
pub fn nav_item_indented_with_badge<'a, Message: Clone + 'a>(
    icon_name: IconName,
    label: &str,
    is_active: bool,
    badge: Option<NavBadge>,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    container(nav_item_with(
        icon_name,
        label,
        is_active,
        NavItemOptions {
            badge,
            cut_label: true,
        },
        on_press,
        theme,
    ))
    .padding(Padding {
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        left: theme.spacing().md,
    })
    .into()
}

/// Icon-only navigation button for compact sidebar — same metrics/states/
/// centering fix as [`nav_item`], minus the label — including the icon's
/// own `line_height(Relative(1.0))`: without it, the
/// glyph's default 1.3 line box is what `center_y` actually centers, not
/// the glyph's ink. Keyboard-focusable the same way as [`nav_item`].
pub fn nav_item_icon_only<'a, Message: Clone + 'a>(
    icon_name: IconName,
    is_active: bool,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let text_color = nav_text_color(theme, is_active);
    let h = theme.sizing().nav_item_height;

    let icon: Element<'a, Message> = nav_icon_content(icon_name, text_color, theme).into();
    let icon = if is_active {
        icon
    } else {
        recessed_text(icon, theme)
    };

    let centered = container(icon)
        .center_x(Length::Fixed(h))
        .center_y(Length::Fixed(h));

    let activate = on_press.clone();
    let button = iced::widget::button(centered)
        .width(h)
        .height(h)
        .padding(0.0)
        .style(nav_button_style(theme, is_active, false))
        .on_press(on_press);
    focusable(
        button,
        Some(activate),
        theme.radii_for(SurfaceLevel::Regular),
        theme,
    )
}

/// Icon-above-label rail nav item for [`sidebar_rail`]: an `icon_medium`
/// (20px) icon over an 11px (`typography.label`) label, centred,
/// `nav_rail_item_width` (56px) wide; a label longer than that wraps. The
/// open entry is a tinted pill — [`nav_button_style`]'s fill/hover/press
/// treatment, so selection reads identically to [`nav_item`]'s pill, just
/// reflowed vertically — its label in `text_primary`. Backs
/// `NavStyle::Rail`, a decided, user-selectable setting (see CONTRIBUTING.md,
/// "Layout and shell"). [`nav_item_rail_with`]'s options cut the label,
/// accent the open entry and fill the rail's width.
///
/// Height is content-driven (`Length::Shrink`), never a fixed height on
/// the button: a label that wraps to two lines makes the entry taller, and
/// a fixed height would clamp the size the button reports while the
/// content still draws at its own, so the rail's scrollable would miscount
/// its range and never reach its last entries.
///
/// Keyboard-focusable the same way as [`nav_item`].
pub fn nav_item_rail<'a, Message: Clone + 'a>(
    icon_name: IconName,
    label: &str,
    is_active: bool,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    nav_item_rail_with(
        icon_name,
        label,
        is_active,
        NavRailOptions::default(),
        on_press,
        theme,
    )
}

/// [`nav_item_rail`] with a badge on its icon's top-right corner,
/// drawn over the item without changing its size. `None`, or a zero count,
/// draws exactly a [`nav_item_rail`].
pub fn nav_item_rail_with_badge<'a, Message: Clone + 'a>(
    icon_name: IconName,
    label: &str,
    is_active: bool,
    badge: Option<NavBadge>,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    nav_item_rail_with(
        icon_name,
        label,
        is_active,
        NavRailOptions {
            badge,
            ..NavRailOptions::default()
        },
        on_press,
        theme,
    )
}

/// [`nav_item_rail_with`]'s options, built with `..Default::default()`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NavRailOptions {
    /// On the icon's top-right corner, drawn over the entry without
    /// changing its size: a count, a word, or a [`NavBadge::Dot`] (say
    /// what the dot means in `tooltip`). `None`, or a zero count, draws none.
    pub badge: Option<NavBadge>,
    /// Shown to the entry's right on hover, in place of the cut label's
    /// own: its full name and a quieter second line (who publishes it,
    /// its state). `None` keeps the cut label's tooltip, if any.
    pub tooltip: Option<RichTooltip>,
    /// QA: draws the hover fill and opens `tooltip` without a pointer, as
    /// `PressableRowOptions::highlighted` does for a row.
    pub highlighted: bool,
    /// The label on one line under the icon, cut with "…" to the entry's
    /// width less `spacing.xxs` on each side (its whole text in a tooltip
    /// while cut, unless `tooltip` names it), the icon in a tile's box:
    /// every entry of the rail one height, glyphs and tiles mixed. Off: the
    /// label wraps, as [`nav_item_rail`]'s.
    pub cut_label: bool,
    /// The open entry's label in `accent_text`, semibold. Off: in
    /// `text_primary`, as [`nav_item_rail`]'s.
    pub accent_active: bool,
    /// The entry fills the width it is given (a
    /// [`SidebarRailOptions::fill`](crate::components::SidebarRailOptions)
    /// rail's, less its margin) rather than `nav_rail_item_width`.
    pub fill: bool,
}

/// [`nav_item_rail`] with any [`ItemIcon`] (a glyph, a glyph on a tile of
/// its colour, a name's initial) and [`NavRailOptions`]: a badge on the
/// icon's corner, a rich tooltip, a forced hover for captures, a cut label,
/// an accented open entry, the rail's full width. The tile keeps its own
/// colours when the entry is open. With the default options, a glyph draws
/// exactly a [`nav_item_rail`]. One Tab stop.
pub fn nav_item_rail_with<'a, Message: Clone + 'a>(
    icon: impl Into<ItemIcon>,
    label: &str,
    is_active: bool,
    options: NavRailOptions,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let NavRailOptions {
        badge,
        tooltip,
        highlighted,
        cut_label,
        accent_active,
        fill,
    } = options;
    let icon = icon.into();
    let text_color = nav_text_color(theme, is_active);
    let width = if fill {
        Length::Fill
    } else {
        Length::Fixed(theme.sizing().nav_rail_item_width)
    };

    let badge = badge.as_ref().and_then(|badge| nav_badge(badge, theme));
    let content = nav_rail_content(
        &icon,
        RailLabel {
            text: label,
            ink: text_color,
            accented: is_active && accent_active,
            cut: cut_label,
            tooltip_when_cut: tooltip.is_none(),
        },
        badge,
        theme,
    );
    let content: Element<'a, Message> = if is_active {
        content.into()
    } else {
        recessed_text(content, theme)
    };

    let centered = container(content)
        .center_x(width)
        .padding([rail_entry_inset(cut_label, theme), 0.0]);

    let activate = on_press.clone();
    let button = iced::widget::button(centered)
        .width(width)
        .padding(0.0)
        .style(nav_button_style(theme, is_active, highlighted))
        .on_press(on_press);
    let item = focusable(
        button,
        Some(activate),
        theme.radii_for(SurfaceLevel::Regular),
        theme,
    );
    match tooltip {
        Some(tip) if highlighted => tooltip_rich_open(item, &tip, theme),
        Some(tip) => tooltip_rich(item, &tip, TooltipPosition::Right, theme),
        None => item,
    }
}

/// [`search_result_row`]'s options, built with `..Default::default()`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SearchResultOptions {
    /// At the row's end, as [`nav_item_with_badge`]'s.
    pub badge: Option<NavBadge>,
    /// The open result: the nav fill, as a [`nav_item`]'s.
    pub active: bool,
    /// The result the keyboard points to (a
    /// [`crate::components::results_panel`]'s `Up`/`Down`): the hover
    /// fill, without a pointer.
    pub highlighted: bool,
}

/// One search result in a sidebar or a search panel: `icon` at `nav_icon`
/// (a tile round it for [`ItemIcon::Tile`]/[`ItemIcon::Initial`]), `title`
/// and under it `path`, where the result lives ("System › Network ›
/// Wi-Fi"), in the caption size and the secondary ink, both on one line cut
/// with "…" (the whole text in a tooltip while cut), and the options'
/// badge at its end. One Tab stop, none inside a
/// [`crate::components::results_panel`].
pub fn search_result_row<'a, Message: Clone + 'a>(
    icon: impl Into<ItemIcon>,
    title: &str,
    path: &str,
    options: SearchResultOptions,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let SearchResultOptions {
        badge,
        active: is_active,
        highlighted,
    } = options;
    let icon = icon.into();
    let ink = nav_text_color(theme, is_active);
    let glyph = theme.sizing().nav_icon;
    let words = column![
        crate::primitives::text_ellipsis(title, theme)
            .font(theme.label_font())
            .size(theme.typography().body)
            .color(theme.colors().text_primary)
            .tooltip_when_cut(),
        crate::primitives::text_ellipsis(path, theme)
            .font(theme.fonts().small)
            .size(theme.typography().caption)
            .color(theme.colors().text_secondary)
            .tooltip_when_cut(),
    ]
    .spacing(theme.spacing().xxs)
    .width(Length::Fill);
    let mut content = row![
        container(item_icon_in(&icon, glyph, ink, theme))
            .center_x(Length::Fixed(item_icon_side(&icon, glyph, theme))),
        words
    ]
    .spacing(theme.spacing().sm)
    .align_y(iced::Alignment::Center);
    if let Some(badge) = badge.as_ref().and_then(|badge| nav_badge(badge, theme)) {
        content = content.push(badge);
    }
    let content: Element<'a, Message> = if is_active {
        content.into()
    } else {
        recessed_text(content, theme)
    };

    let activate = on_press.clone();
    let button = iced::widget::button(content)
        .width(Length::Fill)
        .padding([theme.spacing().xs, theme.spacing().sm])
        .style(nav_button_style(theme, is_active, highlighted))
        .on_press(on_press);
    focusable(
        button,
        Some(activate),
        theme.radii_for(SurfaceLevel::Regular),
        theme,
    )
}
