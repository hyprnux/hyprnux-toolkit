//! Sidebars: the full sidebar with its brand row, the compact sidebar and the
//! icon rail.

use iced::widget::column;

use super::*;

/// Glass sidebar: brand header (optional leading icon + heading), nav
/// items (in a [`themed_scrollable`](crate::components::scrollbar::themed_scrollable),
/// so a window shorter than the nav list scrolls instead of clipping the
/// last few items),
/// bottom items pinned below it. Wrapped in [`recessed_styled_radius`] —
/// same `Thin` glass as the rest of the chrome slab, plus a uniform
/// darkening tint layer for the shipped `RecessStyle::Tint` (see
/// [`recessed_styled`]) — no shadow, no hairline; the surface reads as
/// recessed by darkening itself, not by a shadow cast onto it.
pub fn sidebar<'a, Message: 'a>(
    title: &str,
    brand_icon: Option<IconName>,
    nav_items: Vec<Element<'a, Message>>,
    bottom_items: Vec<Element<'a, Message>>,
    recess_style: RecessStyle,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let brand = sidebar_brand(title, brand_icon, theme);
    sidebar_frame_with_brand(
        brand,
        None,
        nav_items,
        bottom_items,
        Some(recess_style),
        theme.sizing().sidebar_width,
        theme.radii_for(SurfaceLevel::Thin),
        theme,
    )
}

/// [`sidebar`], with its brand header row wrapped in
/// [`crate::components::window_chrome::drag_region`] and its recess treatment
/// explicit (`Some(style)` for [`ShellComposition::Flush`]'s
/// `RecessStyle::Tint`, `None` for a *bare* sidebar with no background at
/// all — [`ShellComposition::Card`]/`Panels`'s requirement, see
/// [`app_shell_composed`]). For `ShellComposition`'s "no separate title
/// strip" rule (see CONTRIBUTING.md, "Window chrome"): the sidebar's own
/// top row is the only remaining window-level drag surface on that side. A
/// deliberately separate function from [`sidebar`] (a drag region needs
/// `Message: Clone`) rather than tightening
/// `sidebar`'s own `Message` bound to `Clone` — `sidebar` is shared with
/// `hyprnux-droplet-gui`/`hyprnux-settings`, which don't need this.
pub fn sidebar_draggable<'a, Message: Clone + 'a>(
    title: &str,
    brand_icon: Option<IconName>,
    nav_items: Vec<Element<'a, Message>>,
    bottom_items: Vec<Element<'a, Message>>,
    background: Option<RecessStyle>,
    on_drag: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let brand = sidebar_brand(title, brand_icon, theme);
    let brand = crate::components::window_chrome::drag_region(brand, on_drag, theme);
    sidebar_frame_with_brand(
        brand,
        None,
        nav_items,
        bottom_items,
        background,
        theme.sizing().sidebar_width,
        theme.radii_for(SurfaceLevel::Thin),
        theme,
    )
}

/// [`sidebar_draggable`] with `header` (a search field) between its brand
/// row and its entries, at their width. It stays put while the entries
/// scroll.
#[allow(clippy::too_many_arguments)]
pub fn sidebar_draggable_with_header<'a, Message: Clone + 'a>(
    title: &str,
    brand_icon: Option<IconName>,
    header: impl Into<Element<'a, Message>>,
    nav_items: Vec<Element<'a, Message>>,
    bottom_items: Vec<Element<'a, Message>>,
    background: Option<RecessStyle>,
    on_drag: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let brand = sidebar_brand(title, brand_icon, theme);
    let brand = crate::components::window_chrome::drag_region(brand, on_drag, theme);
    sidebar_frame_with_brand(
        brand,
        Some(header.into()),
        nav_items,
        bottom_items,
        background,
        theme.sizing().sidebar_width,
        theme.radii_for(SurfaceLevel::Thin),
        theme,
    )
}

/// The sidebar's brand header row: optional leading icon + heading, at
/// [`brand_row_height`] — shared by [`sidebar`]/[`sidebar_draggable`],
/// factored out so the draggable variant can wrap it in
/// [`crate::components::window_chrome::drag_region`] before handing it to
/// [`sidebar_frame_with_brand`], which doesn't need to know either way.
fn sidebar_brand<'a, Message: 'a>(
    title: &str,
    brand_icon: Option<IconName>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let sizing = theme.sizing();
    let spacing = theme.spacing();
    let mut row = row![].spacing(spacing.xs).align_y(iced::Alignment::Center);
    // The window controls in the left corner share this band: the brand
    // starts after them.
    let leading = crate::components::window_chrome::window_controls_leading_width(theme);
    let mut taken = Vec::new();
    if leading > 0.0 {
        row = row.push(Space::new().width(leading - spacing.sm));
        taken.push(leading - spacing.sm);
    }
    // The brand is the window title of a composed shell: shown only with
    // `showWindowTitle`, cut with "…" when it doesn't fit beside
    // the controls.
    let show_title = theme.chrome_config().show_title;
    if show_title {
        if let Some(icon) = brand_icon {
            row = row.push(
                icon_text(icon, sizing.icon_medium)
                    .style(theme.text_style(theme.colors().text_primary)),
            );
            taken.push(sizing.icon_medium);
        }
        let room = sizing.sidebar_width
            - 2.0 * spacing.sm
            - taken.iter().map(|width| width + spacing.xs).sum::<f32>();
        let fitting = heading_fitting(title, HeadingLevel::Small, room.max(0.0), theme);
        row = row.push(heading(&fitting, HeadingLevel::Small, theme));
    }

    let below_band = if show_title {
        brand_below_band(theme, leading)
    } else {
        0.0
    };
    container(row)
        .width(Length::Fill)
        .height(Length::Fixed(brand_row_height(theme, show_title, leading)))
        .padding(iced::Padding {
            bottom: below_band,
            ..iced::Padding::from([0.0, spacing.sm])
        })
        .align_y(iced::Alignment::Center)
        .into()
}

/// The sidebar's top row height (px): the title row
/// (`title_bar_height`) while it shows the window title; the controls'
/// own band (`chrome_band`) while only the dots or the menu sit there, in
/// the left corner; else a thin band, still a drag area, so the nav moves
/// up. The handle, small enough, floats over the nav instead.
pub(super) fn brand_row_height(theme: &HyprnuxTheme, title_shown: bool, leading: f32) -> f32 {
    let sizing = theme.sizing();
    if title_shown {
        sizing.title_bar_height
    } else if leading > 0.0 && theme.chrome_config().style != ChromeStyle::Handle {
        sizing.chrome_band
    } else {
        theme.spacing().sm
    }
}

/// Where a rail's hairline beside a sidebar starts (px, from the top): under
/// the sidebar's top row while the window controls sit in the left corner,
/// the row they share; at the top otherwise.
pub(super) fn rail_hairline_top(theme: &HyprnuxTheme) -> f32 {
    let leading = crate::components::window_chrome::window_controls_leading_width(theme);
    if leading > 0.0 {
        brand_row_height(theme, theme.chrome_config().show_title, leading)
    } else {
        0.0
    }
}

/// The brand row's bottom padding (px): beside controls in the left corner
/// (`leading > 0`), the row centers on their band, the top `chrome_band`
/// of it, so the title and the dots share one center line like macOS's
/// title beside its dots. Elsewhere it centers on the whole row.
pub(super) fn brand_below_band(theme: &HyprnuxTheme, leading: f32) -> f32 {
    let sizing = theme.sizing();
    if leading > 0.0 {
        (sizing.title_bar_height - sizing.chrome_band).max(0.0)
    } else {
        0.0
    }
}

/// Shared body for [`sidebar`]/[`sidebar_draggable`]: `brand` (built by the
/// caller — see [`sidebar_brand`]), nav items in a
/// [`themed_scrollable`](crate::components::scrollbar::themed_scrollable) so a sidebar
/// taller than the window scrolls instead of clipping, and bottom items
/// pinned below the scrollable (outside it, so they never scroll out of
/// view). `background: Some(style)` wraps the whole thing in
/// [`recessed_styled_radius`] at `radius` (the flush `Thin` radius for
/// [`sidebar`]); `background: None` skips that wrapper entirely — a *bare*
/// sidebar with no fill of its own, sitting directly on whatever surface is
/// behind it (`ShellComposition::Card`/`Panels`'s requirement).
#[allow(clippy::too_many_arguments)]
fn sidebar_frame_with_brand<'a, Message: 'a>(
    brand: Element<'a, Message>,
    header: Option<Element<'a, Message>>,
    nav_items: Vec<Element<'a, Message>>,
    bottom_items: Vec<Element<'a, Message>>,
    background: Option<RecessStyle>,
    width: f32,
    radius: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let mut nav_column = column![].spacing(theme.spacing().xxs);
    for item in nav_items {
        nav_column = nav_column.push(item);
    }

    let mut bottom_column = column![].spacing(theme.spacing().xxs);
    for item in bottom_items {
        bottom_column = bottom_column.push(item);
    }

    let nav_scroll = crate::components::scrollbar::themed_scrollable(
        container(nav_column).padding([0.0, theme.spacing().sm]),
        theme,
    );

    // Brand -> nav gap, and nav -> bottom-items separation: both by
    // spacing, never a divider hairline (see `recessed`'s doc). The nav
    // starts just under the top band (a full `lg` there would leave the
    // first item far below the window controls). A header (a search
    // field) sits above the scrolling entries, so it stays while they
    // scroll.
    let mut inner = column![brand, Space::new().height(theme.spacing().xs)];
    if let Some(header) = header {
        inner = inner
            .push(container(header).padding([0.0, theme.spacing().sm]))
            .push(Space::new().height(theme.spacing().sm));
    }
    let inner = inner
        .push(container(nav_scroll).height(Length::Fill))
        .push(Space::new().height(theme.spacing().lg))
        .push(container(bottom_column).padding(theme.spacing().sm))
        .height(Length::Fill);

    let surfaced: Element<'a, Message> = match background {
        Some(style) => recessed_styled_radius(inner, theme, style, radius),
        None => inner.into(),
    };

    container(surfaced).width(width).height(Length::Fill).into()
}

/// Icon-only slim sidebar for compact layouts (no text labels). Same
/// `recessed_styled` treatment and row metrics as the expanded [`sidebar`].
pub fn sidebar_compact<'a, Message: 'a>(
    nav_items: Vec<Element<'a, Message>>,
    bottom_items: Vec<Element<'a, Message>>,
    recess_style: RecessStyle,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let mut nav_column = column![]
        .spacing(theme.spacing().xxs)
        .align_x(iced::Alignment::Center);
    for item in nav_items {
        nav_column = nav_column.push(item);
    }

    let mut bottom_column = column![]
        .spacing(theme.spacing().xxs)
        .align_x(iced::Alignment::Center);
    for item in bottom_items {
        bottom_column = bottom_column.push(item);
    }

    let inner = column![
        container(nav_column)
            .height(Length::Fill)
            .padding([theme.spacing().sm, theme.spacing().xxs]),
        container(bottom_column).padding([theme.spacing().sm, theme.spacing().xxs]),
    ]
    .height(Length::Fill)
    .align_x(iced::Alignment::Center);

    container(recessed_styled(inner, theme, recess_style))
        .width(theme.sizing().sidebar_collapsed_width)
        .height(Length::Fill)
        .into()
}

/// Icon rail sidebar — `NavStyle::Rail`'s 72px (`sizing.sidebar_rail_width`)
/// nav rendering (see the showcase's `--nav` flag and CONTRIBUTING.md, "Layout
/// and shell"), orthogonal to [`ShellComposition`]: `background`
/// is `Some(RecessStyle::Tint)` for `Flush` (same continuous-slab treatment
/// as the expanded [`sidebar`], just narrower, brand header reduced to the
/// app icon alone) or `None` for a *bare* rail with no fill at all
/// (`Card`/`Panels`'s requirement — see [`app_shell_composed`]). Nav items
/// scroll in a [`themed_scrollable`](crate::components::scrollbar::themed_scrollable)
/// so a rail taller than the window scrolls instead of clipping, like
/// [`sidebar`]. The brand icon row is wrapped in
/// [`crate::components::window_chrome::drag_region`] — always draggable: every caller
/// (`hyprnux-droplet-gui`, `hyprnux-settings`, the showcase) wants a
/// draggable rail, so there's no non-draggable case to keep compatible.
///
/// The nav items sit in a centred column as wide as its widest item
/// (`nav_rail_item_width` for [`nav_item_rail`]'s entries), and the keys
/// are the app's: [`sidebar_rail_with`]'s options fill the rail's width
/// and walk its entries with the arrow keys.
pub fn sidebar_rail<'a, Message: Clone + 'a>(
    brand_icon: IconName,
    nav_items: Vec<Element<'a, Message>>,
    bottom_items: Vec<Element<'a, Message>>,
    background: Option<RecessStyle>,
    on_drag: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    sidebar_rail_with(
        Some(brand_icon),
        nav_items,
        bottom_items,
        background,
        on_drag,
        SidebarRailOptions::default(),
        theme,
    )
}

/// [`sidebar_rail_with`]'s options, built with `..Default::default()`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SidebarRailOptions {
    /// At `sizing.sidebar_rail_width_wide` rather than
    /// `sizing.sidebar_rail_width`: its entries' one-line labels have more
    /// room, for names longer than a word.
    pub wide: bool,
    /// The nav column and the bottom items fill the rail less `spacing.xs`
    /// on each side (56px in the 72px rail), so an item as wide as its room
    /// (a divider, [`NavRailOptions::fill`](crate::components::NavRailOptions)
    /// entries) takes the rail's width less that margin. Off: a centred
    /// column as wide as its widest item.
    pub fill: bool,
    /// While the focus is on one of the nav items, Up and Down move it to
    /// the entry above or below, Home and End to the first and last, never
    /// out of the rail (Tab still leaves it), and the rail scrolls to show
    /// it; those keys no longer reach the app. Off: the rail takes no key.
    pub keys: bool,
}

/// [`sidebar_rail`] with [`SidebarRailOptions`] and an optional brand icon:
/// `None` keeps the top band empty (still a drag area), for a rail beside a
/// sidebar whose own top row carries the window title
/// ([`sidebar_with_rail`]).
pub fn sidebar_rail_with<'a, Message: Clone + 'a>(
    brand_icon: Option<IconName>,
    nav_items: Vec<Element<'a, Message>>,
    bottom_items: Vec<Element<'a, Message>>,
    background: Option<RecessStyle>,
    on_drag: Message,
    options: SidebarRailOptions,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    // The app icon stands for the window title here: shown only with
    // `showWindowTitle`, and never under controls sitting in the
    // window's left corner, which span this narrow band. Without
    // it the row shrinks as the sidebar's does.
    let leading = crate::components::window_chrome::window_controls_leading_width(theme);
    let brand_icon = brand_icon.filter(|_| theme.chrome_config().show_title && leading == 0.0);
    let shown = brand_icon.is_some();
    let icon: Element<'a, Message> = match brand_icon {
        Some(icon) => icon_text(icon, theme.sizing().icon_medium)
            .style(theme.text_style(theme.colors().text_primary))
            .into(),
        None => Space::new().into(),
    };
    let brand = container(icon)
        .width(Length::Fill)
        .height(Length::Fixed(brand_row_height(theme, shown, leading)))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center);
    let brand = crate::components::window_chrome::drag_region(brand, on_drag, theme);

    // Filled, the entries take the rail less a margin on each side: 56px
    // in the 72px rail.
    let margin = if options.fill {
        theme.spacing().xs
    } else {
        0.0
    };
    let column_of = |items: Vec<Element<'a, Message>>| {
        let mut column = column![]
            .spacing(theme.spacing().xxs)
            .align_x(iced::Alignment::Center);
        if options.fill {
            column = column.width(Length::Fill);
        }
        for item in items {
            column = column.push(item);
        }
        column
    };
    let nav_column = column_of(nav_items);
    let bottom_column = column_of(bottom_items);

    let nav_column = if options.fill {
        container(nav_column)
            .width(Length::Fill)
            .padding([0.0, margin])
    } else {
        container(nav_column)
            .width(Length::Fill)
            .align_x(Horizontal::Center)
    };
    let nav_scroll = crate::components::scrollbar::themed_scrollable(nav_column, theme);
    let nav_scroll = if options.keys {
        crate::components::shelf_keys::rail_keys(nav_scroll, theme)
    } else {
        nav_scroll
    };

    // As the sidebar's: the nav just under the top band, the
    // bottom items `lg` below it.
    let inner = column![
        brand,
        Space::new().height(theme.spacing().xs),
        container(nav_scroll).height(Length::Fill),
        Space::new().height(theme.spacing().lg),
        container(bottom_column)
            .width(Length::Fill)
            .align_x(Horizontal::Center)
            .padding([theme.spacing().sm, margin]),
    ]
    .height(Length::Fill);

    let surfaced: Element<'a, Message> = match background {
        Some(style) => recessed_styled(inner, theme, style),
        None => inner.into(),
    };

    container(surfaced)
        .width(if options.wide {
            theme.sizing().sidebar_rail_width_wide
        } else {
            theme.sizing().sidebar_rail_width
        })
        .height(Length::Fill)
        .into()
}

/// A rail and a sidebar side by side as one slab — a permanent switcher
/// (`sidebar_rail_with`, built bare) next to the sidebar of what it
/// switches to (`sidebar_draggable_with_header`, built bare). `background`
/// is the slab's: `Some(RecessStyle::Tint)` for [`ShellComposition::Flush`],
/// `None` for `Card`/`Panels` (the composition wraps the whole, as it does a
/// lone sidebar). The rail's trailing hairline is drawn over the slab, at
/// the rail's edge, taking no room; with the window controls in the left
/// corner it starts under the sidebar's top row ([`rail_hairline_top`]),
/// so it never runs behind them. Hand the result to
/// [`app_shell_composed`] as its sidebar.
pub fn sidebar_with_rail<'a, Message: 'a>(
    rail: impl Into<Element<'a, Message>>,
    sidebar: impl Into<Element<'a, Message>>,
    background: Option<RecessStyle>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let hairline =
        container(crate::internal::shading::hairline_edge(theme)).padding(iced::Padding {
            top: rail_hairline_top(theme),
            ..iced::Padding::ZERO
        });
    let rail = iced::widget::stack![rail.into(), hairline];
    let pair = row![rail, sidebar.into()].height(Length::Fill);
    match background {
        // The slab under the pair, at the pair's size: the two keep their
        // own widths.
        Some(style) => iced::widget::Stack::new()
            .push(pair)
            .push_under(recessed_styled_radius(
                Space::new(),
                theme,
                style,
                theme.radii_for(SurfaceLevel::Thin),
            ))
            .into(),
        None => pair.into(),
    }
}
