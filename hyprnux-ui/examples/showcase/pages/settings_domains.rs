//! "Settings Domains" pages (a mockup): Settings with a new root level, the *domain*.
//! Static fake data, French copy (the Settings app's own language for this review), drawn
//! from hyprnux-ui components only. Two screens, two page slugs:
//!
//! - `settings-domains`: the arrival grid. A global search field at the top (its fake
//!   results, with `--search-text`, show the path « Domaine › Section › Page »), a
//!   « Récents » row of three page chips, then the domain cards in two zones: « Hyprnux »
//!   (the base domains Personnalisation and Système, then the Hyprnux apps Hyprglass and
//!   Logithèque) and « Applications » (third-party publishers, two « non vérifiée »).
//! - `settings-domains-inside`: the Personnalisation domain open, its sidebar sections
//!   (Apparence, Bureau) and a page body placeholder. A permanent rail of domain icons
//!   sits at the far left: each item is the icon with its short name
//!   under it, always visible; one click switches domain, no return to the grid. The open
//!   domain is a pill with its name in the accent; an unverified publisher wears a dot on
//!   its icon; a tooltip gives the full name and the publisher (`--hover-rail <index>`
//!   draws it as if hovered, for captures: 0 is the grid entry, then the domains in rail
//!   order). Up/Down/Home/End walk the rail once Tab has reached it (the rail's own
//!   keys, `SidebarRailOptions::keys`), never into the sidebar. The rail takes the options
//!   Settings turns on: cut labels, the accented open entry, the full width, the keys.
//!
//! Built on hyprnux-ui's components only: `app_shell_without_sidebar` (the grid), `category_card`
//! in a `reflow_grid`, `page_chip`, `search_result_row`, `sidebar_rail_with` with
//! `nav_item_rail_with` entries, `sidebar_with_rail`. Both screens replace the showcase's
//! own shell (they are a whole window, as Settings is). A click on a domain card opens the
//! inside screen; the rail's grid entry comes back to the grid. Nothing else does anything.

use iced::widget::{column, container, row, Space};
use iced::{Alignment, Color, Element, Length};

use hyprnux_ui::components::{self, ItemIcon, NavRailOptions, RichTooltip, ShellComposition};
use hyprnux_ui::icons::IconName;
use hyprnux_ui::primitives::{self, HeadingLevel, NavBadge, SemanticColor};
use hyprnux_ui::theme::HyprnuxTheme;

use crate::{Message, Page};

/// Which screen of the mockup is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Grid,
    Inside,
}

/// QA state the bench sets from the command line.
#[derive(Debug, Clone, Copy, Default)]
pub struct Qa<'a> {
    /// `--search-text`: the grid's search field holds it and its results show.
    pub search: Option<&'a str>,
    /// `--hover-rail <index>`: the rail item at that index shows its tooltip as if hovered.
    pub hover_rail: Option<usize>,
}

/// A domain's tile colour, taken from the theme's own semantic palette.
#[derive(Debug, Clone, Copy)]
enum Hue {
    Accent,
    Info,
    Warning,
    Neutral,
}

impl Hue {
    fn color(self, theme: &HyprnuxTheme) -> Color {
        let colors = theme.colors();
        match self {
            Hue::Accent => colors.accent,
            Hue::Info => colors.info,
            Hue::Warning => colors.warning,
            Hue::Neutral => colors.text_secondary,
        }
    }
}

/// What a domain shows as its icon: a Hyprnux domain a Phosphor glyph on a tinted tile, a
/// third-party publisher its app icon (here its initial, as an app with no icon file).
#[derive(Debug, Clone, Copy)]
enum Art {
    Tile(IconName, Hue),
    AppIcon,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A base domain of the system.
    Base,
    /// A Hyprnux app's own domain.
    HyprnuxApp,
    /// A third-party publisher's domain.
    ThirdParty {
        publisher: &'static str,
        verified: bool,
    },
}

struct Domain {
    name: &'static str,
    /// What the rail writes under the icon (cut with « … » when it still does not fit).
    rail_label: &'static str,
    description: &'static str,
    pages: u32,
    art: Art,
    kind: Kind,
}

const HYPRNUX: [Domain; 4] = [
    Domain {
        name: "Personnalisation",
        rail_label: "Perso",
        description: "Apparence et bureau",
        pages: 16,
        art: Art::Tile(IconName::Palette, Hue::Accent),
        kind: Kind::Base,
    },
    Domain {
        name: "Système",
        rail_label: "Système",
        description: "Réseau, matériel, comptes et sécurité",
        pages: 21,
        art: Art::Tile(IconName::GearSix, Hue::Neutral),
        kind: Kind::Base,
    },
    Domain {
        name: "Hyprglass",
        rail_label: "Hyprglass",
        description: "Effets de verre des fenêtres et des panneaux",
        pages: 2,
        art: Art::Tile(IconName::Drop, Hue::Info),
        kind: Kind::HyprnuxApp,
    },
    Domain {
        name: "Logithèque",
        rail_label: "Logithèque",
        description: "Sources et mises à jour des logiciels",
        pages: 2,
        art: Art::Tile(IconName::Storefront, Hue::Warning),
        kind: Kind::HyprnuxApp,
    },
];

const APPLICATIONS: [Domain; 5] = [
    Domain {
        name: "Lumen",
        rail_label: "Lumen",
        description: "Retouche photo et profils de couleur",
        pages: 5,
        art: Art::AppIcon,
        kind: Kind::ThirdParty {
            publisher: "Studio Lumen",
            verified: true,
        },
    },
    Domain {
        name: "Brume",
        rail_label: "Brume",
        description: "Mixage audio et effets en temps réel",
        pages: 4,
        art: Art::AppIcon,
        kind: Kind::ThirdParty {
            publisher: "Brume Audio",
            verified: true,
        },
    },
    Domain {
        name: "Nimbus Sync",
        rail_label: "Nimbus Sync",
        description: "Synchronisation de vos dossiers en ligne",
        pages: 3,
        art: Art::AppIcon,
        kind: Kind::ThirdParty {
            publisher: "Nimbus",
            verified: false,
        },
    },
    Domain {
        name: "Carnet",
        rail_label: "Carnet",
        description: "Notes, rappels et modèles",
        pages: 2,
        art: Art::AppIcon,
        kind: Kind::ThirdParty {
            publisher: "Atelier Carnet",
            verified: true,
        },
    },
    // A long name, to show the rail's cut and its tooltip.
    Domain {
        name: "Synchronisation Nébuleuse",
        rail_label: "Synchronisation Nébuleuse",
        description: "Sauvegarde et partage de vos fichiers",
        pages: 6,
        art: Art::AppIcon,
        kind: Kind::ThirdParty {
            publisher: "Nébuleuse Labs",
            verified: false,
        },
    },
];

/// A page somewhere in a domain: where it lives, for the recents and the search results.
struct PageRef {
    icon: IconName,
    hue: Hue,
    domain: &'static str,
    section: &'static str,
    page: &'static str,
}

const RECENTS: [PageRef; 3] = [
    PageRef {
        icon: IconName::Image,
        hue: Hue::Accent,
        domain: "Personnalisation",
        section: "Apparence",
        page: "Fond d’écran",
    },
    PageRef {
        icon: IconName::WifiHigh,
        hue: Hue::Neutral,
        domain: "Système",
        section: "Réseau",
        page: "Wi-Fi",
    },
    PageRef {
        icon: IconName::Drop,
        hue: Hue::Info,
        domain: "Hyprglass",
        section: "Verre",
        page: "Effets de verre",
    },
];

/// The fake results of the query « écran », across domains, a third-party one included.
const RESULTS: [PageRef; 5] = [
    PageRef {
        icon: IconName::Image,
        hue: Hue::Accent,
        domain: "Personnalisation",
        section: "Apparence",
        page: "Fond d’écran",
    },
    PageRef {
        icon: IconName::Aperture,
        hue: Hue::Accent,
        domain: "Personnalisation",
        section: "Bureau",
        page: "Captures d’écran",
    },
    PageRef {
        icon: IconName::Monitor,
        hue: Hue::Neutral,
        domain: "Système",
        section: "Matériel",
        page: "Écrans",
    },
    PageRef {
        icon: IconName::Lock,
        hue: Hue::Neutral,
        domain: "Système",
        section: "Sécurité",
        page: "Écran de verrouillage",
    },
    PageRef {
        icon: IconName::Monitor,
        hue: Hue::Info,
        domain: "Lumen",
        section: "Couleur",
        page: "Profils d’écran",
    },
];

/// The window: one of the two screens, in an app shell of its own.
pub fn view<'a>(
    screen: Screen,
    qa: Qa<'a>,
    controls_overlay: Option<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    match screen {
        Screen::Grid => grid_window(qa, controls_overlay, theme),
        Screen::Inside => inside_window(qa, controls_overlay, theme),
    }
}

fn on_drag() -> Message {
    Message::Chrome(hyprnux_ui::chrome::Msg::Action(
        components::ChromeAction::Drag,
    ))
}

fn page_options<'a>() -> components::PageOptions<'a, Message> {
    components::PageOptions {
        actions: Some(Space::new().into()),
        on_drag: Some(on_drag()),
        ..Default::default()
    }
}

/// A domain's art: a Hyprnux domain's glyph on its hue's tile, a publisher's initial.
fn art(domain: &Domain, theme: &HyprnuxTheme) -> ItemIcon {
    match domain.art {
        Art::Tile(icon, hue) => ItemIcon::Tile {
            icon,
            tint: hue.color(theme),
        },
        Art::AppIcon => ItemIcon::Initial(domain.name.to_string()),
    }
}

/// A page's art: its glyph on its domain's hue.
fn page_art(page: &PageRef, theme: &HyprnuxTheme) -> ItemIcon {
    ItemIcon::Tile {
        icon: page.icon,
        tint: page.hue.color(theme),
    }
}

/// The composition's own slab: the recess tint when flush, none on cards.
fn slab_background(composition: ShellComposition) -> Option<components::RecessStyle> {
    (composition == ShellComposition::Flush).then_some(components::RecessStyle::Tint)
}

// -- The arrival grid ---------------------------------------------------------------------

/// The grid is the root level: no sidebar, one pane on the window glass.
fn grid_window<'a>(
    qa: Qa<'a>,
    controls_overlay: Option<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let body = column![
        global_search(qa.search, theme),
        recents(theme),
        zone("Hyprnux", "Le système et les apps Hyprnux", &HYPRNUX, theme),
        zone(
            "Applications",
            "Réglages ajoutés par les applications installées",
            &APPLICATIONS,
            theme
        ),
    ]
    .spacing(theme.spacing().xl);
    let content = components::page_with("Réglages", body, page_options(), theme);
    components::app_shell_without_sidebar(theme.shell_layout().1, content, controls_overlay, theme)
}

/// The search field over every domain, its fake results in a
/// `results_panel` under it (the field keeps the keyboard while they show).
fn global_search<'a>(search: Option<&'a str>, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let value = search.unwrap_or_default();
    let field = primitives::search_field(
        "Rechercher dans tous les réglages…",
        value,
        |_| Message::Noop,
        Message::Noop,
        theme,
    );
    let mut results = column![primitives::caption(
        &format!("{} résultats dans 3 domaines", RESULTS.len()),
        theme
    )]
    .spacing(theme.spacing().xxs);
    for result in &RESULTS {
        let path = format!("{} › {} › {}", result.domain, result.section, result.page);
        results = results.push(components::search_result_row(
            page_art(result, theme),
            result.page,
            &path,
            components::SearchResultOptions::default(),
            Message::NavigateTo(Page::SettingsDomainsInside),
            theme,
        ));
    }
    components::results_panel(
        field,
        results,
        !value.is_empty(),
        Message::Noop,
        components::PanelOptions {
            align: components::PopoverAlign::Start,
            width: theme.sizing().reading_width,
        },
        theme,
    )
}

/// « Récents »: three page chips.
fn recents<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let chips = RECENTS.iter().map(|recent| {
        components::page_chip(
            page_art(recent, theme),
            recent.page,
            Some(recent.domain),
            Message::NavigateTo(Page::SettingsDomainsInside),
            theme,
        )
    });
    column![
        primitives::heading("Récents", HeadingLevel::Small, theme),
        row(chips).spacing(theme.spacing().sm).wrap(),
    ]
    .spacing(theme.spacing().sm)
    .into()
}

/// A zone of the grid: its title, one line under it, its cards two per row.
fn zone<'a>(
    title: &str,
    subtitle: &str,
    domains: &[Domain],
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let cards = domains.iter().map(|d| domain_card(d, theme)).collect();
    let grid = components::reflow_grid(
        cards,
        components::ReflowGridOptions {
            min_item_width: theme.sizing().sidebar_width,
            max_columns: 2,
            spacing: Some(theme.spacing().sm),
        },
        theme,
    );
    column![
        column![
            primitives::heading(title, HeadingLevel::Large, theme),
            primitives::body_secondary(subtitle, theme),
        ]
        .spacing(theme.spacing().xxs),
        grid,
    ]
    .spacing(theme.spacing().md)
    .into()
}

/// A domain card: its icon, its name (and a « non vérifiée » badge for an unverified
/// publisher), one line of description, its page count (and who publishes it).
fn domain_card<'a>(domain: &Domain, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let badge = match domain.kind {
        Kind::ThirdParty {
            verified: false, ..
        } => Some(components::badge(
            "non vérifiée",
            SemanticColor::Warning,
            theme,
        )),
        _ => None,
    };
    let meta = match domain.kind {
        Kind::Base => format!("{} pages", domain.pages),
        Kind::HyprnuxApp => format!("{} pages · app Hyprnux", domain.pages),
        Kind::ThirdParty { publisher, .. } => format!("{} pages · {publisher}", domain.pages),
    };
    components::category_card(
        art(domain, theme),
        domain.name,
        Some(domain.description),
        &meta,
        components::CategoryCardOptions {
            badge,
            ..components::CategoryCardOptions::default()
        },
        Message::NavigateTo(Page::SettingsDomainsInside),
        theme,
    )
}

// -- Inside a domain ----------------------------------------------------------------------

fn inside_window<'a>(
    qa: Qa<'a>,
    controls_overlay: Option<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let composition = theme.shell_layout().1;
    let content = components::page_with("Fond d’écran", page_body(theme), page_options(), theme);
    let sidebar = components::sidebar_draggable_with_header(
        "Réglages",
        None,
        column![domain_title(&HYPRNUX[0], theme), search(theme)].spacing(theme.spacing().xs),
        domain_sections(theme),
        footer(theme),
        None,
        on_drag(),
        theme,
    );
    let slab = components::sidebar_with_rail(
        domain_rail(qa, theme),
        sidebar,
        slab_background(composition),
        theme,
    );
    components::app_shell_composed(composition, slab, content, controls_overlay, theme)
}

/// The domain's own sidebar entries: its sections and pages, « Fond d’écran » open.
fn domain_sections<'a>(theme: &HyprnuxTheme) -> Vec<Element<'a, Message>> {
    let page =
        |icon, label: &str, active| components::nav_item(icon, label, active, Message::Noop, theme);
    let group = |icon, label: &str| {
        components::nav_group_header(Some(icon), label, false, Message::Noop, theme)
    };
    vec![
        components::nav_section("Apparence", theme),
        page(IconName::Palette, "Apparence", false),
        page(IconName::Drop, "Thème", false),
        page(IconName::TextAa, "Polices", false),
        page(IconName::Image, "Fond d’écran", true),
        components::nav_section("Bureau", theme),
        page(IconName::Minus, "Barre", false),
        page(IconName::Layout, "Disposition", false),
        page(IconName::SquaresFour, "Coins et bords", false),
        group(IconName::Sliders, "Panneaux"),
        group(IconName::Monitor, "Espaces de travail"),
    ]
}

fn search(theme: &HyprnuxTheme) -> Element<'static, Message> {
    primitives::search_field(
        "Rechercher un réglage…",
        "",
        |_| Message::Noop,
        Message::Noop,
        theme,
    )
}

fn footer(theme: &HyprnuxTheme) -> Vec<Element<'static, Message>> {
    let labels = primitives::ThemeToggleLabels::new("Clair", "Sombre", "Thème du système");
    vec![
        primitives::toggle("Réglages avancés", None, false, |_| Message::Noop, theme),
        primitives::theme_toggle_with_labels(theme.is_dark(), Message::ToggleTheme, &labels, theme),
    ]
}

// -- The rail -----------------------------------------------------------------------------

/// What Settings turns on for a rail entry: the label cut on one line, the open entry
/// accented, the entry as wide as the rail.
const SETTINGS_RAIL_ENTRY: NavRailOptions = NavRailOptions {
    badge: None,
    tooltip: None,
    highlighted: false,
    cut_label: true,
    accent_active: true,
    fill: true,
};

/// The rail of every domain at the far left: the grid first, then the Hyprnux domains,
/// then the publishers', each group after a divider. 80 px: the shell's rail and one step
/// more, so a short name fits under its icon.
fn domain_rail<'a>(qa: Qa<'a>, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let divider = || {
        container(primitives::divider(theme))
            .width(Length::Fill)
            .into()
    };
    let hovered = |index: usize| qa.hover_rail == Some(index);

    let mut entries: Vec<Element<'a, Message>> = vec![
        components::nav_item_rail_with(
            ItemIcon::Glyph(IconName::SquaresFour),
            "Domaines",
            false,
            NavRailOptions {
                tooltip: Some(RichTooltip::new("Tous les domaines")),
                highlighted: hovered(0),
                ..SETTINGS_RAIL_ENTRY
            },
            Message::NavigateTo(Page::SettingsDomains),
            theme,
        ),
        divider(),
    ];
    let mut index = 1;
    for (position, domain) in HYPRNUX.iter().enumerate() {
        entries.push(domain_rail_item(
            domain,
            position == 0,
            hovered(index),
            theme,
        ));
        index += 1;
    }
    entries.push(divider());
    for domain in &APPLICATIONS {
        entries.push(domain_rail_item(domain, false, hovered(index), theme));
        index += 1;
    }

    components::sidebar_rail_with(
        None,
        entries,
        Vec::new(),
        None,
        on_drag(),
        components::SidebarRailOptions {
            wide: true,
            fill: true,
            keys: true,
        },
        theme,
    )
}

/// A domain's rail item: its art, its short name, its tooltip (the full name, and for a
/// publisher who it is and whether it is verified), a dot when it is not.
fn domain_rail_item<'a>(
    domain: &Domain,
    active: bool,
    highlighted: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let mut tooltip = RichTooltip::new(domain.name);
    let mut badge = None;
    if let Kind::ThirdParty {
        publisher,
        verified,
    } = domain.kind
    {
        tooltip = tooltip.detail(if verified {
            format!("Éditeur : {publisher}")
        } else {
            badge = Some(NavBadge::Dot(SemanticColor::Warning));
            format!("Éditeur : {publisher} · non vérifiée")
        });
    }
    components::nav_item_rail_with(
        art(domain, theme),
        domain.rail_label,
        active,
        NavRailOptions {
            badge,
            tooltip: Some(tooltip),
            highlighted,
            ..SETTINGS_RAIL_ENTRY
        },
        Message::Noop,
        theme,
    )
}

/// The open domain's name at the top of its sidebar (the rail switches).
fn domain_title<'a>(domain: &Domain, theme: &HyprnuxTheme) -> Element<'a, Message> {
    container(
        row![
            components::item_icon(&art(domain, theme), theme.sizing().icon_medium, theme),
            primitives::heading(domain.name, HeadingLevel::Small, theme),
        ]
        .spacing(theme.spacing().xs)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([theme.spacing().xxs, theme.spacing().xs])
    .into()
}

/// The open page's body: where it lives, then a few of its settings (static).
fn page_body<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    const FITS: [&str; 3] = ["Remplir", "Ajuster", "Centrer"];
    const SOURCES: [&str; 2] = ["Image", "Couleur unie"];
    let rows = vec![
        components::list_row(
            IconName::Image,
            "Source",
            Some("Montagnes au lever du jour"),
            natural(
                primitives::pick_list(&SOURCES[..], Some(&SOURCES[0]), |_| Message::Noop, theme),
                primitives::pick_list_natural_width(&SOURCES[..], theme),
            ),
            theme,
        ),
        components::list_row(
            IconName::FrameCorners,
            "Ajustement",
            None,
            natural(
                primitives::pick_list(&FITS[..], Some(&FITS[0]), |_| Message::Noop, theme),
                primitives::pick_list_natural_width(&FITS[..], theme),
            ),
            theme,
        ),
        components::list_row(
            IconName::ClockCounterClockwise,
            "Changer chaque jour",
            Some("Une nouvelle image de la collection chaque matin"),
            primitives::switch(true, Some(|_| Message::Noop), theme),
            theme,
        ),
    ];
    column![
        primitives::caption_secondary("Personnalisation › Apparence › Fond d’écran", theme),
        components::grouped_list(rows, theme),
        primitives::caption("Maquette : le contenu de la page ne change pas.", theme),
    ]
    .spacing(theme.spacing().md)
    .into()
}

/// A select at its options' own width, not the row's.
fn natural<'a>(select: Element<'a, Message>, width: f32) -> Element<'a, Message> {
    container(select).width(Length::Fixed(width)).into()
}
