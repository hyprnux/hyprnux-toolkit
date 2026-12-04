use iced::widget::{column, container, row};
use iced::{alignment, Element, Length};

use hyprnux_ui::components;
use hyprnux_ui::components::{Elevation, RecessStyle, SurfaceLevel};
use hyprnux_ui::icons::IconName;
use hyprnux_ui::primitives;
use hyprnux_ui::theme::HyprnuxTheme;

use crate::Message;

/// Maps the showcase's `--variant` CLI flag to the real
/// `components::surfaces::RecessStyle` — 1 (default) = `Tint`, 2 = `None`,
/// 3 = `Soft`, 4 = `Wide`, 5 = `HairlineOnly`. Any other value falls back
/// to `Tint`, same as `--variant 1`. The dedicated A/B comparison section
/// (below) always renders all five side by side regardless of which is
/// active; this only changes what the full-shell mockups' sidebars render
/// (only `Tint`/`HairlineOnly` actually change their appearance —
/// `None`/`Soft`/`Wide` all render as plain glass on
/// `recessed`/`recessed_styled` itself, since the shadow `Soft`/`Wide`
/// name is cast by the content plane, not the sidebar — see
/// `RecessStyle::shadow`). Every mockup's sidebar renders
/// `nav_item`/`nav_item_icon_only` unconditionally.
fn recess_style_for_variant(variant: u8) -> RecessStyle {
    match variant {
        2 => RecessStyle::None,
        3 => RecessStyle::Soft,
        4 => RecessStyle::Wide,
        5 => RecessStyle::HairlineOnly,
        _ => RecessStyle::Tint,
    }
}

pub fn view<'a>(theme: &HyprnuxTheme, variant: u8) -> Element<'a, Message> {
    let style = recess_style_for_variant(variant);

    column![
        list_header_section(theme),
        recess_shadow_variants_section(theme, variant),
        shell_compositions_section(theme, style),
        sidebar_sections_section(theme, style),
        disabled_nav_items_section(theme),
        page_fill_section(theme),
        raised_toolbar_section(theme),
        page_header_actions_section(theme),
        masonry_section(theme),
    ]
    .spacing(theme.spacing().lg)
    .into()
}

/// Two list page headers: one folding its tools to icons, with chips; one
/// whose tools only go under the title. Resize the window to see both
/// steps.
fn list_header_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let sort_items = || {
        ["A–Z", "Recently updated"]
            .iter()
            .enumerate()
            .map(|(i, label)| {
                components::MenuItem::new(None, *label, Message::Noop).checked(i == 0)
            })
            .collect::<Vec<_>>()
    };
    let filter_items = || {
        vec![
            components::MenuItem::new(None, "Free software only", Message::Noop).checked(true),
            components::MenuItem::new(None, "Hide installed apps", Message::Noop).checked(true),
        ]
    };
    let sort = |compact: bool| {
        let trigger = if compact {
            primitives::menu_trigger_compact(IconName::SortAscending, None, false, theme)
        } else {
            primitives::menu_trigger(Some("Sort:"), "A–Z", None, false, theme)
        };
        components::menu_button(trigger, sort_items(), "showcase-header-sort", theme)
    };
    let filters = |compact: bool| {
        let trigger = if compact {
            primitives::menu_trigger_compact(IconName::Funnel, Some(2), true, theme)
        } else {
            primitives::menu_trigger_with_icon(
                IconName::Funnel,
                None,
                "Filters",
                Some(2),
                true,
                theme,
            )
        };
        components::menu_button(trigger, filter_items(), "showcase-header-filters", theme)
    };
    let chips = || {
        vec![
            primitives::removable_chip("Free", Message::Noop, theme),
            primitives::removable_chip("Hide installed", Message::Noop, theme),
            primitives::add_chip("Add a filter", Message::Noop, theme),
        ]
    };
    // At fixed widths, the page around being wider than the window here:
    // the tools at the end of the line, folded to icons, under the title.
    let folding = |width: f32| {
        column![
            primitives::caption(&format!("{width} px"), theme),
            container(components::list_header_folding(
                Some("Category"),
                "Video",
                Some("91 apps".into()),
                vec![sort(false), filters(false)],
                vec![sort(true), filters(true)],
                chips(),
                theme,
            ))
            .width(Length::Fixed(width)),
        ]
        .spacing(theme.spacing().xs)
    };

    // At the page's width, then at 300 px: the title wraps, the count goes
    // under it.
    let plain = |width: Option<f32>| {
        container(components::list_header(
            None,
            "Results for “editing”",
            Some("6 results".into()),
            vec![sort(false)],
            Vec::new(),
            theme,
        ))
        .width(width.map_or(Length::Fill, Length::Fixed))
    };

    components::section(
        "List Header",
        column![
            folding(640.0),
            folding(380.0),
            folding(200.0),
            primitives::divider(theme),
            plain(None),
            plain(Some(300.0)),
            primitives::caption(
                "list_header(overline, title, count, tools, chips, theme) and \
                 list_header_folding(.., tools, compact_tools, chips, theme) — the tools end \
                 the title's line; short of room they fold to their icons \
                 (menu_trigger_compact), then go under the title with their labels back. \
                 The title and the count are never cut; no chip row when there are none.",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

// -- Shared mockup builders -------------------------------------------------

/// A nav item for a page that doesn't exist yet, in the three
/// sidebar shapes, next to an enabled one.
fn disabled_nav_items_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let sidebar = column![
        components::nav_item(IconName::House, "Discover", true, Message::Noop, theme),
        components::nav_item_disabled(
            IconName::SquaresFour,
            "Categories",
            Some("Coming soon"),
            theme
        ),
    ]
    .width(Length::Fixed(220.0));
    let rail = column![
        components::nav_item_rail(IconName::House, "Discover", true, Message::Noop, theme),
        components::nav_item_rail_disabled(
            IconName::SquaresFour,
            "Categories",
            Some("Coming soon"),
            theme
        ),
    ];
    let compact = column![
        components::nav_item_icon_only(IconName::House, true, Message::Noop, theme),
        components::nav_item_icon_only_disabled(
            IconName::SquaresFour,
            Some("Categories — coming soon"),
            theme
        ),
    ];
    components::section(
        "Disabled nav items",
        column![
            row![sidebar, rail, compact].spacing(theme.spacing().xl),
            primitives::caption(
                "nav_item_disabled / nav_item_rail_disabled / nav_item_icon_only_disabled: dimmed, \
                 no hover, skipped by Tab, an optional reason as tooltip.",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

/// A page whose body fills the column, an empty state centered in
/// it, inside a fixed-size frame standing in for the content pane.
fn page_fill_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let empty = components::empty_state(
        IconName::Storefront,
        "Your apps will show here",
        "Apps you can add to your computer will show here, once the catalog loads.",
        None,
        theme,
    );
    let page = components::page_fill("Discover", container(empty).center(Length::Fill), theme);
    let frame = container(page)
        .width(Length::Fixed(640.0))
        .height(Length::Fixed(360.0))
        .style(theme.surface_style(SurfaceLevel::Base, Elevation::Flat));
    components::section(
        "Page fill",
        column![
            frame,
            primitives::caption(
                "page_fill(title, content, theme) / page_fill_with_actions_draggable(…): the \
                 body fills the space under the title instead of scrolling, so an empty state \
                 can sit in the middle.",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn mock_nav_items<'a>(theme: &HyprnuxTheme) -> Vec<Element<'a, Message>> {
    vec![
        components::nav_item(IconName::House, "Dashboard", true, Message::Noop, theme),
        components::nav_item(IconName::Cpu, "Hardware", false, Message::Noop, theme),
        components::nav_item(IconName::Package, "Droplets", false, Message::Noop, theme),
        components::nav_item_disabled(
            IconName::ArrowsClockwise,
            "Updates",
            Some("Coming soon"),
            theme,
        ),
    ]
}

fn mock_nav_items_icon_only<'a>(theme: &HyprnuxTheme) -> Vec<Element<'a, Message>> {
    vec![
        components::nav_item_icon_only(IconName::House, true, Message::Noop, theme),
        components::nav_item_icon_only(IconName::Cpu, false, Message::Noop, theme),
        components::nav_item_icon_only(IconName::Package, false, Message::Noop, theme),
        components::nav_item_icon_only_disabled(
            IconName::ArrowsClockwise,
            Some("Updates — coming soon"),
            theme,
        ),
    ]
}

fn mock_content<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    container(
        column![
            primitives::heading("Content", primitives::HeadingLevel::Small, theme),
            primitives::body_secondary("Base plane, inset top-left corner.", theme),
        ]
        .spacing(theme.spacing().xs),
    )
    .padding(theme.spacing().md)
    .into()
}

/// A single `app_shell_composed` mockup, clipped to a fixed `(w, h)` box.
fn shell_mockup<'a>(
    theme: &HyprnuxTheme,
    composition: components::ShellComposition,
    style: RecessStyle,
) -> Element<'a, Message> {
    let shell = components::app_shell_composed(
        composition,
        components::sidebar(
            "App",
            Some(IconName::Drop),
            mock_nav_items(theme),
            vec![],
            style,
            theme,
        ),
        mock_content(theme),
        None,
        theme,
    );

    container(shell)
        .width(Length::Fixed(520.0))
        .height(Length::Fixed(240.0))
        .clip(true)
        .into()
}

// -- Sections -----------------------------------------------------------

fn shell_compositions_section<'a>(
    theme: &HyprnuxTheme,
    style: RecessStyle,
) -> Element<'a, Message> {
    use components::ShellComposition;
    let mockup = |composition, caption: &'static str| {
        column![
            shell_mockup(theme, composition, style),
            primitives::caption(caption, theme),
        ]
        .spacing(theme.spacing().xs)
    };
    let compact = column![
        container(components::sidebar_compact(
            mock_nav_items_icon_only(theme),
            vec![],
            style,
            theme,
        ))
        .height(Length::Fixed(240.0)),
        primitives::caption("sidebar_compact", theme),
    ]
    .spacing(theme.spacing().xs);
    let mockups = row![
        mockup(ShellComposition::Flush, "Flush"),
        mockup(ShellComposition::Card, "Card"),
        mockup(ShellComposition::Panels, "Panels"),
        compact,
    ]
    .spacing(theme.spacing().md);

    components::section(
        "Shell Compositions",
        column![
            components::themed_scrollable_horizontal(mockups, theme),
            primitives::caption(
                "app_shell_composed(composition, sidebar, content, controls_overlay, theme) — the \
                 shell every app uses; the window controls come from \
                 chrome::Controller::controls_overlay (None here).",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn sidebar_sections_section<'a>(theme: &HyprnuxTheme, style: RecessStyle) -> Element<'a, Message> {
    let nav_items = vec![
        components::nav_section("Workspace", theme),
        components::nav_item(IconName::House, "Dashboard", true, Message::Noop, theme),
        components::nav_item(IconName::Cpu, "Hardware", false, Message::Noop, theme),
        components::nav_section("System", theme),
        components::nav_item(IconName::Package, "Droplets", false, Message::Noop, theme),
        components::nav_item(IconName::Gear, "Settings", false, Message::Noop, theme),
    ];

    let sidebar = components::sidebar(
        "Hyprnux",
        Some(IconName::Drop),
        nav_items,
        vec![primitives::theme_toggle(
            theme.is_dark(),
            Message::Noop,
            theme,
        )],
        style,
        theme,
    );

    components::section(
        "Sidebar With Sections",
        column![
            container(sidebar).height(Length::Fixed(340.0)),
            primitives::caption(
                "nav_section(label, theme) groups related nav_item rows.",
                theme
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn raised_toolbar_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let content = container(
        column![
            primitives::heading("Page Content", primitives::HeadingLevel::Small, theme),
            primitives::body_secondary(
                "The toolbar below floats above this content plane — Raised glass, real drop shadow.",
                theme,
            ),
        ]
        .spacing(theme.spacing().xs),
    )
    .padding(theme.spacing().lg)
    .width(Length::Fill)
    .height(Length::Fixed(180.0))
    .style(theme.surface_style(SurfaceLevel::Base, Elevation::Flat));

    let toolbar = components::toolbar(
        vec![
            primitives::icon_button(IconName::Plus, Message::Noop, theme),
            primitives::icon_button(IconName::ArrowsClockwise, Message::Noop, theme),
            primitives::icon_button(IconName::Trash, Message::Noop, theme),
        ],
        theme,
    );

    let floating = container(toolbar)
        .width(Length::Fill)
        .padding(theme.spacing().md)
        .align_x(alignment::Horizontal::Center);

    components::section(
        "Raised Floating Toolbar",
        column![
            iced::widget::stack![content, floating],
            primitives::caption(
                "toolbar(items, theme) — Raised glass pill over the content plane.",
                theme
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn page_header_actions_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let actions = row![
        primitives::button(
            "Refresh",
            primitives::ButtonVariant::Secondary,
            Message::Noop,
            theme,
        ),
        primitives::button(
            "Add",
            primitives::ButtonVariant::Primary,
            Message::Noop,
            theme,
        ),
    ]
    .spacing(theme.spacing().xs);

    let body = column![
        primitives::body(
            "Reading-width column, left-aligned, 24px gutter applied once.",
            theme
        ),
        primitives::body_secondary(
            "PageOptions { wide: true, .. } drops the 960px clamp for tables/dashboards.",
            theme,
        ),
    ]
    .spacing(theme.spacing().xs);

    let options = components::PageOptions {
        actions: Some(actions.into()),
        ..Default::default()
    };
    let page_mockup = components::page_with("Repositories", body, options, theme);

    components::section(
        "Page Header With Actions",
        column![
            container(page_mockup)
                .height(Length::Fixed(220.0))
                .style(theme.surface_style(SurfaceLevel::Base, Elevation::Flat)),
            primitives::caption(
                "page_with(title, content, PageOptions { actions, wide, .. }, theme)",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn masonry_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let card = |title: &str, lines: usize| -> Element<'a, Message> {
        let mut body = column![primitives::body(title, theme)].spacing(theme.spacing().xs);
        for i in 0..lines {
            body = body.push(primitives::caption(
                &format!("Line {} of this card's content.", i + 1),
                theme,
            ));
        }
        // `Thick` rather than `components::card`'s `Regular`: the demo sits
        // inside a `section`, which is itself a `Regular` card, and a card in
        // a card of the same fill would be invisible.
        container(body)
            .padding(theme.spacing().md)
            .width(Length::Fill)
            .style(theme.surface_style(SurfaceLevel::Thick, Elevation::Flat))
            .into()
    };

    let items = vec![
        card("Tall card", 9),
        card("Short card", 1),
        card("Medium card", 4),
        card("Very tall card", 12),
        card("Small card", 2),
        card("Another medium card", 5),
        card("Tiny card", 0),
    ];

    components::section(
        "Masonry",
        column![
            components::masonry(items, 360.0, 3, theme),
            primitives::caption(
                "masonry(items, min_column_width, max_columns, theme) — columns = as many ≥ 360px as fit, up to 3; each card goes to the shortest column.",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

// -- Recess style A/B comparison -----------------------------------------

/// One `RecessStyle` mockup: a mini `app_shell`-shaped composition — a
/// full-width title strip over `recessed_styled` sidebar + a content box —
/// so the actual seam corner (content's top-left rounded corner, where the
/// sidebar's right edge and the title strip's bottom edge meet) is in
/// view, exactly like the real shell. The shadow (`Soft`/`Wide`) or tint
/// (`Tint`) lives on the content box / sidebar respectively — see
/// `RecessStyle::shadow` and `recessed_styled`'s doc. At least 220x200
/// total (280x210 here) so the junction corner and any diffusion are both
/// visible, not cropped.
fn recess_variant_mockup<'a>(
    theme: &HyprnuxTheme,
    label: &'a str,
    style: RecessStyle,
) -> Element<'a, Message> {
    const SIDEBAR_W: f32 = 140.0;
    const CONTENT_W: f32 = 140.0;
    const TITLE_H: f32 = 40.0;
    const BODY_H: f32 = 170.0;

    let nav_mock = column![
        primitives::caption("Sidebar", theme),
        components::nav_item(IconName::House, "Dashboard", true, Message::Noop, theme),
        components::nav_item(IconName::Gear, "Settings", false, Message::Noop, theme),
    ]
    .spacing(theme.spacing().xs)
    .padding(theme.spacing().sm);

    let sidebar = container(components::recessed_styled(nav_mock, theme, style))
        .width(Length::Fixed(SIDEBAR_W))
        .height(Length::Fixed(BODY_H));

    let title_strip = container(primitives::caption("Title", theme))
        .padding(theme.spacing().xs)
        .width(Length::Fixed(SIDEBAR_W + CONTENT_W))
        .height(Length::Fixed(TITLE_H))
        .style(theme.surface_style(SurfaceLevel::Thin, Elevation::Flat));

    let content_style = {
        let base_style = theme.surface_style(SurfaceLevel::Base, Elevation::Flat);
        let radius = iced::border::top_left(theme.radii_for(SurfaceLevel::Thick));
        let shadow = style.shadow(theme).unwrap_or_default();
        move |t: &iced::Theme| {
            let mut resolved = base_style(t);
            resolved.border.radius = radius;
            resolved.shadow = shadow;
            resolved
        }
    };

    let content = container(primitives::caption("Content", theme))
        .padding(theme.spacing().sm)
        .width(Length::Fixed(CONTENT_W))
        .height(Length::Fixed(BODY_H))
        .style(content_style);

    let mockup = column![title_strip, row![sidebar, content]];

    column![mockup, primitives::caption(label, theme)]
        .spacing(theme.spacing().xs)
        .into()
}

/// A `raised()` reference tile — the same real `Elevation::Raised` drop
/// shadow used elsewhere in the crate (see [`raised_toolbar_section`]) —
/// alongside the five `RecessStyle` mockups, so a capture of this section
/// can compare how iced's SDF-smoothstep shadow (see CONTRIBUTING.md, "Materials
/// and elevation") renders a conventional floating shadow versus the recess
/// seam's `Soft`/`Wide` styles above. Not a `RecessStyle` itself — always
/// shown, regardless of `--variant`.
fn raised_reference_mockup<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let content = container(primitives::caption("Raised", theme))
        .padding(theme.spacing().sm)
        .width(Length::Fixed(180.0))
        .height(Length::Fixed(130.0));

    let raised_box = components::raised(content, theme.radii_for(SurfaceLevel::Thin), theme);

    // Padded well around the raised box so its own drop shadow has room to
    // spill without being cropped by the tile's own bounds — the same
    // >=220x200 footprint as the RecessStyle mockups beside it.
    let well = container(raised_box)
        .width(Length::Fixed(280.0))
        .height(Length::Fixed(210.0))
        .padding(theme.spacing().xl)
        .style(theme.surface_style(SurfaceLevel::Base, Elevation::Flat));

    column![
        well,
        primitives::caption(
            "Raised reference — real Elevation::Raised shadow, for comparison",
            theme,
        ),
    ]
    .spacing(theme.spacing().xs)
    .into()
}

fn recess_shadow_variants_section<'a>(theme: &HyprnuxTheme, variant: u8) -> Element<'a, Message> {
    let active_label = match variant {
        2 => "Active --variant: 2 (RecessStyle::None — pure glass, no separation)",
        3 => "Active --variant: 3 (RecessStyle::Soft — 30%/16%, offset (-4,2), 36px blur)",
        4 => "Active --variant: 4 (RecessStyle::Wide — 22%/12%, offset (-8,4), 56px blur)",
        5 => "Active --variant: 5 (RecessStyle::HairlineOnly — no shadow, 1px control)",
        _ => "Active --variant: 1 (RecessStyle::Tint — shipped default, black 8%/6% dark/light)",
    };

    let comparison = row![
        recess_variant_mockup(
            theme,
            "1 — Tint (black 8%/6% dark/light, shipped default)",
            RecessStyle::Tint,
        ),
        recess_variant_mockup(
            theme,
            "2 — None (pure glass, no separation)",
            RecessStyle::None
        ),
        recess_variant_mockup(
            theme,
            "3 — Soft (30%/16%, offset (-4,2), 36px blur)",
            RecessStyle::Soft,
        ),
        recess_variant_mockup(
            theme,
            "4 — Wide (22%/12%, offset (-8,4), 56px blur)",
            RecessStyle::Wide,
        ),
        recess_variant_mockup(
            theme,
            "5 — HairlineOnly (no shadow + 1px control)",
            RecessStyle::HairlineOnly,
        ),
        raised_reference_mockup(theme),
    ]
    .spacing(theme.spacing().lg);

    components::section(
        "Recess Style — A/B Comparison",
        column![
            primitives::caption(active_label, theme),
            components::themed_scrollable_horizontal(comparison, theme),
            primitives::caption(
                "RecessStyle::Tint (shipped default) darkens the sidebar/title slab itself — a plain container between its glass and its content, no shadow, no hairline. Soft/Wide instead apply RecessStyle::shadow(theme) to a content box beside recessed_styled(content, theme, RecessStyle) — the shadow is cast by the content plane, not drawn by the sidebar. The trailing 'Raised reference' tile is a real components::raised() drop shadow, not a RecessStyle, shown for comparison. --variant N (1-5) picks the RecessStyle every full-shell mockup below renders with (only Tint/HairlineOnly visibly change those — app_shell always casts Tint's own lack of shadow, see content_pane).",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}
