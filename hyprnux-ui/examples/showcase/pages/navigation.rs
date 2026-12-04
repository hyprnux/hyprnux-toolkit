use iced::widget::{column, container, row, Column};
use iced::{Element, Length};

use hyprnux_ui::components::{self, ItemIcon, NavRailOptions, RichTooltip};
use hyprnux_ui::icons::IconName;
use hyprnux_ui::primitives::{self, NavBadge, SemanticColor};
use hyprnux_ui::theme::HyprnuxTheme;

use crate::Message;

/// State for the interactive accordion demo.
#[derive(Default)]
pub struct NavigationState {
    pub expanded_group: Option<usize>,
}

pub fn view<'a>(state: &NavigationState, theme: &HyprnuxTheme) -> Element<'a, Message> {
    column![
        rail_section(theme),
        category_card_section(theme),
        page_link_section(theme),
        tinted_section(theme),
        group_header_section(theme),
        badge_section(theme),
        indented_item_section(theme),
        accordion_section(state, theme),
    ]
    .spacing(theme.spacing().lg)
    .into()
}

/// A rail of top-level categories beside the open one's sidebar, one
/// slab: every rail state at once, with the options Settings turns on (cut
/// labels, the accented open entry, the full width, the arrow keys).
/// "Personal" is open (pill, accented label), "Nimbus Sync" carries a dot
/// (its tooltip says why), the long name is cut and drawn hovered with its
/// tooltip open. Up/Down/Home/End walk the rail once Tab has reached it,
/// never into the sidebar.
fn rail_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let colors = theme.colors();
    let tile = |icon, tint| ItemIcon::Tile { icon, tint };
    let tip = |title: &str, detail: Option<&str>| {
        let tip = RichTooltip::new(title);
        Some(match detail {
            Some(detail) => tip.detail(detail),
            None => tip,
        })
    };
    let entry = |icon: ItemIcon, label: &str, active, options: NavRailOptions| {
        let options = NavRailOptions {
            cut_label: true,
            accent_active: true,
            fill: true,
            ..options
        };
        components::nav_item_rail_with(icon, label, active, options, Message::Noop, theme)
    };
    let divider = || {
        container(primitives::divider(theme))
            .width(Length::Fill)
            .into()
    };
    let entries: Vec<Element<'a, Message>> = vec![
        entry(
            IconName::SquaresFour.into(),
            "All",
            false,
            NavRailOptions {
                tooltip: tip("All categories", None),
                ..NavRailOptions::default()
            },
        ),
        divider(),
        entry(
            tile(IconName::Palette, colors.accent),
            "Personal",
            true,
            NavRailOptions {
                tooltip: tip("Personalization", None),
                ..NavRailOptions::default()
            },
        ),
        entry(
            tile(IconName::GearSix, colors.text_secondary),
            "System",
            false,
            NavRailOptions {
                tooltip: tip("System", None),
                ..NavRailOptions::default()
            },
        ),
        entry(
            tile(IconName::Drop, colors.info),
            "Hyprglass",
            false,
            NavRailOptions {
                tooltip: tip("Hyprglass", Some("Hyprnux app")),
                ..NavRailOptions::default()
            },
        ),
        divider(),
        entry(
            ItemIcon::Initial("Lumen".into()),
            "Lumen",
            false,
            NavRailOptions {
                tooltip: tip("Lumen", Some("Publisher: org.example")),
                ..NavRailOptions::default()
            },
        ),
        entry(
            ItemIcon::Initial("Nimbus Sync".into()),
            "Nimbus Sync",
            false,
            NavRailOptions {
                badge: Some(NavBadge::Dot(SemanticColor::Warning)),
                tooltip: tip("Nimbus Sync", Some("Publisher: com.example · not verified")),
                ..NavRailOptions::default()
            },
        ),
        entry(
            ItemIcon::Tile {
                icon: IconName::CloudArrowUp,
                tint: components::app_icon_fill("Nebula Synchronisation", theme),
            },
            "Nebula Synchronisation",
            false,
            NavRailOptions {
                badge: Some(NavBadge::Dot(SemanticColor::Warning)),
                tooltip: tip(
                    "Nebula Synchronisation",
                    Some("Publisher: net.example · not verified"),
                ),
                highlighted: true,
                ..NavRailOptions::default()
            },
        ),
    ];
    let rail = components::sidebar_rail_with(
        None,
        entries,
        Vec::new(),
        None,
        Message::Noop,
        components::SidebarRailOptions {
            wide: true,
            fill: true,
            keys: true,
        },
        theme,
    );
    let page =
        |icon, label: &str, active| components::nav_item(icon, label, active, Message::Noop, theme);
    let title = row![
        components::item_icon(
            &tile(IconName::Palette, colors.accent),
            theme.sizing().icon_medium,
            theme
        ),
        primitives::heading("Personalization", primitives::HeadingLevel::Small, theme),
    ]
    .spacing(theme.spacing().xs)
    .align_y(iced::Alignment::Center);
    let header = column![
        title,
        primitives::search_field("Search", "", |_| Message::Noop, Message::Noop, theme)
    ]
    .spacing(theme.spacing().xs);
    let sidebar = components::sidebar_draggable_with_header(
        "Settings",
        None,
        header,
        vec![
            components::nav_section("Appearance", theme),
            page(IconName::Drop, "Theme", false),
            page(IconName::TextAa, "Fonts", false),
            page(IconName::Image, "Wallpaper", true),
            components::nav_section("Desktop", theme),
            page(IconName::Minus, "Bar", false),
            page(IconName::SquaresFour, "Hot corners", false),
        ],
        Vec::new(),
        None,
        Message::Noop,
        theme,
    );
    let slab =
        components::sidebar_with_rail(rail, sidebar, Some(components::RecessStyle::Tint), theme);
    components::section(
        "Rail and Sidebar",
        column![
            container(slab).height(Length::Fixed(470.0)),
            primitives::caption(
                "nav_item_rail_with(icon: impl Into<ItemIcon>, label, active, NavRailOptions { \
                 badge, tooltip: Option<RichTooltip>, highlighted, cut_label, accent_active, \
                 fill }, on_press, theme) — cut_label: the name on one line, cut with \u{2026} \
                 (whole in its tooltip); accent_active: the open entry's label accented; fill: \
                 the rail's width; NavBadge::Dot(color) on the icon's corner, highlighted draws \
                 the hover and opens the tooltip for captures. All off by default: the label \
                 wraps in 56px. sidebar_rail_with(brand, items, bottom, background, on_drag, \
                 SidebarRailOptions { wide, fill, keys }, theme) — keys: Up/Down/Home/End walk \
                 the rail and scroll it. sidebar_with_rail(rail, sidebar, background, theme) — \
                 one slab, the rail's edge drawn over it.",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// Categories as cards in a grid: a glyph on its tile, a name's initial,
/// a badge after the title, a description cut to one line, none at all,
/// and one drawn hovered (`highlighted`, as captures do).
fn category_card_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let colors = theme.colors();
    let card = |icon: ItemIcon,
                title: &str,
                description: Option<&str>,
                meta: &str,
                options: components::CategoryCardOptions<'a, Message>| {
        components::category_card(
            icon,
            title,
            description,
            meta,
            options,
            Message::Noop,
            theme,
        )
    };
    let plain = components::CategoryCardOptions::default;
    let cards = vec![
        card(
            ItemIcon::Tile {
                icon: IconName::Palette,
                tint: colors.accent,
            },
            "Personalization",
            Some("Appearance and desktop"),
            "17 pages",
            plain(),
        ),
        card(
            ItemIcon::Tile {
                icon: IconName::GearSix,
                tint: colors.text_secondary,
            },
            "System",
            Some("Network, hardware, accounts, security, language, time and everything else"),
            "22 pages",
            plain(),
        ),
        card(
            ItemIcon::Initial("Nimbus Sync".into()),
            "Nimbus Sync",
            Some("Your folders, synchronised"),
            "3 pages · com.example",
            components::CategoryCardOptions {
                badge: Some(components::badge(
                    "Not verified",
                    SemanticColor::Warning,
                    theme,
                )),
                ..plain()
            },
        ),
        card(
            ItemIcon::Initial("Carnet".into()),
            "Carnet",
            None,
            "1 page · org.example",
            components::CategoryCardOptions {
                highlighted: true,
                ..plain()
            },
        ),
    ];
    components::section(
        "Category Cards",
        column![
            components::reflow_grid(
                cards,
                components::ReflowGridOptions {
                    min_item_width: theme.sizing().sidebar_width,
                    max_columns: 2,
                    spacing: Some(theme.spacing().sm),
                },
                theme,
            ),
            primitives::caption(
                "category_card(icon: impl Into<ItemIcon>, title, description: Option<&str>, \
                 meta, CategoryCardOptions { badge, highlighted }, on_press, theme) — one Tab \
                 stop, every card category_card_height(theme) tall; highlighted draws the hover \
                 fill without a pointer (Carnet, for captures); reflow_grid_columns(width, \
                 options, theme) says how many columns a width holds.",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// The last pages opened as chips, and search results that say where
/// each page lives.
fn page_link_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let colors = theme.colors();
    let tile = |icon, tint| ItemIcon::Tile { icon, tint };
    let chips = row![
        components::page_chip(
            tile(IconName::Image, colors.accent),
            "Wallpaper",
            Some("Personalization"),
            Message::Noop,
            theme
        ),
        components::page_chip(
            tile(IconName::WifiHigh, colors.text_secondary),
            "Wi-Fi",
            Some("System"),
            Message::Noop,
            theme
        ),
        components::page_chip(
            tile(IconName::Drop, colors.info),
            "Glass effects",
            None,
            Message::Noop,
            theme
        ),
    ]
    .spacing(theme.spacing().sm)
    .wrap();
    let result = |icon: ItemIcon, title: &str, path: &str, badge, active| {
        let options = components::SearchResultOptions {
            badge,
            active,
            highlighted: false,
        };
        components::search_result_row(icon, title, path, options, Message::Noop, theme)
    };
    let results = column![
        result(
            tile(IconName::Image, colors.accent),
            "Wallpaper",
            "Personalization › Appearance › Wallpaper",
            None,
            true
        ),
        result(
            tile(IconName::Lock, colors.text_secondary),
            "Lock screen",
            "System › Lock screen",
            None,
            false
        ),
        result(
            ItemIcon::Initial("Lumen".into()),
            "Display profiles",
            "Lumen › Colour › Display profiles, calibration and everything about screens",
            Some(NavBadge::Text("Not verified".into())),
            false
        ),
    ]
    .spacing(theme.spacing().xxs)
    .width(theme.sizing().sidebar_width * 2.0);
    components::section(
        "Page Chips and Search Results",
        column![
            chips,
            results,
            primitives::caption(
                "page_chip(icon, label, detail: Option<&str>, on_press, theme) — one Tab stop. \
                 search_result_row(icon, title, path, SearchResultOptions { badge, active, \
                 highlighted }, on_press, theme) — the path on a caption line, both cut with \
                 \u{2026}, the nav fill when open, the hover fill when the keyboard points to it.",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn group_header_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Nav Group Header",
        column![
            components::nav_group_header(
                Some(IconName::Folder),
                "Collapsed Group",
                false,
                Message::NoOp,
                theme,
            ),
            components::nav_group_header(
                Some(IconName::Folder),
                "Expanded Group",
                true,
                Message::NoOp,
                theme,
            ),
            components::nav_group_header(None, "No Icon", false, Message::NoOp, theme,),
            primitives::caption(
                "nav_group_header(icon, label, is_expanded, on_toggle, theme)",
                theme,
            ),
        ]
        .spacing(theme.spacing().xs),
        theme,
    )
}

/// A count or a word at the end of a sidebar entry, and on the
/// rail's icon. 0 draws no badge, past 99 reads "99+".
/// The demo's categories: icon, label, tint (sRGB), count.
const CATEGORIES: [(IconName, &str, [u8; 3], u32); 10] = [
    (IconName::Globe, "Internet", [0x2F, 0x80, 0xED], 138),
    (
        IconName::ChatCircle,
        "Communication",
        [0x12, 0xB5, 0xCB],
        38,
    ),
    (IconName::FileText, "Office", [0xF2, 0x99, 0x4A], 118),
    (
        IconName::PaintBrush,
        "Photo & drawing",
        [0xEB, 0x57, 0x57],
        123,
    ),
    (
        IconName::MusicNotes,
        "Music & audio",
        [0xE8, 0x55, 0x9A],
        147,
    ),
    (IconName::FilmStrip, "Video", [0xF2, 0x71, 0x1C], 91),
    (IconName::GameController, "Games", [0x27, 0xAE, 0x60], 209),
    (IconName::GraduationCap, "Learning", [0xF2, 0xC9, 0x4C], 85),
    (IconName::Code, "Development", [0x9B, 0x51, 0xE0], 135),
    (IconName::Wrench, "Utilities", [0x82, 0x82, 0x82], 314),
];

/// A sidebar with a search field in its header slot and ten tinted
/// entries with their counts ("Video" active), next to the rail's tinted
/// entries.
fn tinted_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let tint = |[r, g, b]: [u8; 3]| iced::Color::from_rgb8(r, g, b);
    let entries = CATEGORIES
        .iter()
        .map(|&(icon, label, hex, count)| {
            components::nav_item_tinted(
                icon,
                tint(hex),
                label,
                Some(count),
                label == "Video",
                Message::Noop,
                theme,
            )
        })
        .collect();
    let sidebar = components::sidebar_draggable_with_header(
        "Library",
        None,
        primitives::search_field("Search", "", |_| Message::Noop, Message::Noop, theme),
        entries,
        Vec::new(),
        Some(components::RecessStyle::Tint),
        Message::Noop,
        theme,
    );
    // A rail entry fills its rail: outside one, it gets the rail's width.
    let rail = Column::with_children(CATEGORIES.iter().take(5).map(|&(icon, label, hex, _)| {
        components::nav_item_rail_tinted(
            icon,
            tint(hex),
            label,
            label == "Video",
            Message::Noop,
            theme,
        )
    }))
    .width(theme.sizing().nav_rail_item_width)
    .spacing(theme.spacing().xxs);

    components::section(
        "Tinted Entries",
        column![
            iced::widget::row![
                iced::widget::container(sidebar).height(iced::Length::Fixed(470.0)),
                rail
            ]
            .spacing(theme.spacing().lg),
            primitives::caption(
                "sidebar_draggable_with_header(title, icon, header, items, bottom, background, \
                 on_drag, theme) — the header (a search field) above the entries, staying while \
                 they scroll; nav_item_tinted(icon, tint, label, count, is_active, on_press, \
                 theme) — the icon on a tile of its colour, the count in quiet text; \
                 nav_item_rail_tinted — the tile alone, the label in a tooltip.",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn badge_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let entries = [
        (IconName::Storefront, "Discover", None, false),
        (
            IconName::ArrowsClockwise,
            "Updates",
            Some(NavBadge::Count(0)),
            false,
        ),
        (
            IconName::ArrowsClockwise,
            "Updates",
            Some(NavBadge::Count(1)),
            true,
        ),
        (
            IconName::ArrowsClockwise,
            "Updates",
            Some(NavBadge::Count(12)),
            false,
        ),
        (
            IconName::ArrowsClockwise,
            "Updates",
            Some(NavBadge::Count(120)),
            false,
        ),
        (
            IconName::Package,
            "Installed",
            Some(NavBadge::Text("New".into())),
            false,
        ),
        (
            IconName::Sparkle,
            "What's new",
            Some(NavBadge::Dot(SemanticColor::Accent)),
            false,
        ),
        (
            IconName::PuzzlePiece,
            "Extensions",
            Some(NavBadge::Dot(SemanticColor::Warning)),
            false,
        ),
    ];
    let mut sidebar = column![].spacing(theme.spacing().xxs);
    let mut rail = iced::widget::row![].spacing(theme.spacing().xs);
    for (icon, label, badge, active) in entries {
        sidebar = sidebar.push(components::nav_item_with_badge(
            icon,
            label,
            active,
            badge.clone(),
            Message::NoOp,
            theme,
        ));
        rail = rail.push(
            iced::widget::container(components::nav_item_rail_with_badge(
                icon,
                label,
                active,
                badge,
                Message::NoOp,
                theme,
            ))
            .width(theme.sizing().nav_rail_item_width),
        );
    }
    components::section(
        "Nav Item Badges",
        column![
            iced::widget::container(sidebar).width(theme.sizing().sidebar_width),
            rail,
            primitives::caption(
                "nav_item_with_badge / nav_item_rail_with_badge(icon, label, active, Option<NavBadge::{Count(n), Text, Dot(color)}>, on_press, theme) — 0 draws nothing, 99+ past 99, Dot(color) is the disc on a meaning's colour and needs the entry's tooltip; one Tab stop. A long label wraps; nav_item_with(…, NavItemOptions { badge, cut_label: true }, …) cuts it beside its badge",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn indented_item_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Nav Item Indented",
        column![
            components::nav_group_header(
                Some(IconName::TerminalWindow),
                "Shell",
                true,
                Message::NoOp,
                theme,
            ),
            components::nav_item_indented(IconName::Layout, "Bar", true, Message::NoOp, theme,),
            components::nav_item_indented(IconName::Rows, "Dock", false, Message::NoOp, theme,),
            components::nav_item_indented(
                IconName::SidebarSimple,
                "Sidebar",
                false,
                Message::NoOp,
                theme,
            ),
            components::nav_item_indented_with_badge(
                IconName::Wrench,
                "Acme tools",
                false,
                Some(primitives::NavBadge::Text("Not verified".into())),
                Message::NoOp,
                theme,
            ),
            primitives::caption(
                "nav_item_indented(icon, label, is_active, on_press, theme) · nav_item_indented_with_badge(…, Option<NavBadge>, …): nav_item_with_badge's pill on a page inside a group, the label cut beside it",
                theme,
            ),
        ]
        .spacing(theme.spacing().xxs),
        theme,
    )
}

/// A nav group: (label, icon, children), each child a (label, icon) pair.
type NavGroup<'a> = (&'a str, IconName, Vec<(&'a str, IconName)>);

fn accordion_section<'a>(state: &NavigationState, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let groups: Vec<NavGroup<'a>> = vec![
        (
            "Shell",
            IconName::TerminalWindow,
            vec![
                ("Bar", IconName::Layout),
                ("Dock", IconName::Rows),
                ("Sidebar", IconName::SidebarSimple),
            ],
        ),
        (
            "Overlays",
            IconName::Stack,
            vec![
                ("Launcher", IconName::MagnifyingGlass),
                ("Overview", IconName::SquaresFour),
            ],
        ),
        (
            "System",
            IconName::Gear,
            vec![("Settings", IconName::Sliders), ("About", IconName::Info)],
        ),
    ];

    let mut items = column![].spacing(theme.spacing().xxs);

    for (idx, (name, icon, children)) in groups.iter().enumerate() {
        let is_expanded = state.expanded_group == Some(idx);
        items = items.push(components::nav_group_header(
            Some(*icon),
            name,
            is_expanded,
            Message::AccordionToggle(idx),
            theme,
        ));
        if is_expanded {
            for (child_name, child_icon) in children {
                items = items.push(components::nav_item_indented(
                    *child_icon,
                    child_name,
                    false,
                    Message::NoOp,
                    theme,
                ));
            }
        }
    }

    components::section(
        "Accordion Pattern",
        column![
            items,
            primitives::caption(
                "Accordion: only one group open at a time. Managed by app logic, not component.",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}
