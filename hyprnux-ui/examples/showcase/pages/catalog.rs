//! The store's browsing components: install buttons first; app
//! cards, badges, skeletons and the reflowing grid join this page as they
//! land.

use iced::widget::{column, container, row};
use iced::{Element, Length};

use hyprnux_ui::components::{
    self, app_card, app_card_skeleton, app_card_skeleton_captioned, install_button, AppCardContent,
    AppCardOptions, CardLayout, InstallButtonOptions, InstallButtonSize, InstallState,
};
use hyprnux_ui::primitives;
use hyprnux_ui::theme::HyprnuxTheme;

use crate::Message;

pub fn view<'a>(
    remembered_scroll: Option<f32>,
    spinner_angle: f32,
    skeleton_phase: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    column![
        tinted_band_section(theme),
        tint_section(theme),
        feature_poster_section(theme),
        scroll_memory_section(remembered_scroll, theme),
        reflow_grid_section(skeleton_phase, theme),
        shelf_section(theme),
        app_card_section(CardLayout::Tile, skeleton_phase, theme),
        app_card_section(CardLayout::Row, skeleton_phase, theme),
        source_badge_section(theme),
        provenance_section(theme),
        skeleton_section(skeleton_phase, theme),
        install_states_section(InstallButtonSize::Full, spinner_angle, theme),
        install_states_section(InstallButtonSize::Compact, spinner_angle, theme),
        install_progress_section(spinner_angle, theme),
        install_phase_section(spinner_angle, theme),
    ]
    .spacing(theme.spacing().lg)
    .into()
}

fn working(progress: Option<f32>, phase: Option<&str>) -> InstallState {
    InstallState::Working {
        progress,
        phase: phase.map(str::to_string),
    }
}

/// One size in its four states, disabled, and with a long label.
fn install_states_section<'a>(
    size: InstallButtonSize,
    spinner_angle: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let options = InstallButtonOptions {
        size,
        spinner_angle,
        ..Default::default()
    };
    let button = |label: &str, state| install_button(label, state, options, Message::NoOp, theme);
    let disabled = InstallButtonOptions {
        disabled: true,
        ..options
    };
    let (title, caption) = match size {
        InstallButtonSize::Full => (
            "Install Button — Full",
            "install_button(label, InstallState::{Idle, Working, Done, Failed}, InstallButtonOptions { size: Full, .. }, on_press, theme) — the page's accent button; the caller picks the label",
        ),
        InstallButtonSize::Compact => (
            "Install Button — Compact",
            "size: Compact — the card pill; the ring alone while working (tooltip from InstallButtonLabels); tab_stop: false inside a tile card",
        ),
    };
    components::section(
        title,
        column![
            row![
                button("Install", InstallState::Idle),
                button("Install", working(None, Some("Downloading"))),
                button("Install", working(Some(0.4), Some("Installing"))),
                button("Open", InstallState::Done),
                button("Retry", InstallState::Failed),
            ]
            .spacing(theme.spacing().sm)
            .align_y(iced::Alignment::Center),
            row![
                install_button(
                    "Install",
                    InstallState::Idle,
                    disabled,
                    Message::NoOp,
                    theme
                ),
                install_button(
                    "Install",
                    working(Some(0.4), None),
                    disabled,
                    Message::NoOp,
                    theme
                ),
                button("Update all applications", InstallState::Idle),
                button("Update all applications", working(None, None)),
            ]
            .spacing(theme.spacing().sm)
            .align_y(iced::Alignment::Center),
            primitives::caption(caption, theme),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// The ring at 0, 40 and 100 %, and spinning, in both sizes.
fn install_progress_section<'a>(spinner_angle: f32, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let at = |size, progress| {
        install_button(
            "Install",
            working(progress, None),
            InstallButtonOptions {
                size,
                spinner_angle,
                ..Default::default()
            },
            Message::NoOp,
            theme,
        )
    };
    let progress = [Some(0.0), Some(0.4), Some(1.0), None];
    let mut full = row![].spacing(theme.spacing().sm);
    let mut compact = row![].spacing(theme.spacing().sm);
    for value in progress {
        full = full.push(at(InstallButtonSize::Full, value));
        compact = compact.push(at(InstallButtonSize::Compact, value));
    }
    components::section(
        "Install Button — Progress",
        column![
            full,
            compact,
            primitives::caption(
                "Working { progress: Some(0.0 | 0.4 | 1.0) | None, .. } — None spins with the caller's spinner_ticks(); --reduce-motion shows the static glyph instead",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// `phase_envelope` gives the full button the longest phase's width
/// from the start, so a job's changing phase never moves it; a longer phase
/// is cut with an ellipsis.
fn install_phase_section<'a>(spinner_angle: f32, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let options = InstallButtonOptions {
        spinner_angle,
        phase_envelope: Some("Downloading 12 of 12"),
        ..Default::default()
    };
    let button = |state| install_button("Update", state, options, Message::NoOp, theme);
    components::section(
        "Install Button — Phase Envelope",
        column![
            row![
                button(InstallState::Idle),
                button(working(Some(0.25), Some("Downloading 3 of 12"))),
                button(working(Some(0.9), Some("Downloading 12 of 12"))),
                button(working(None, Some("Configuring a very long package name"))),
            ]
            .spacing(theme.spacing().sm),
            primitives::caption(
                "InstallButtonOptions { phase_envelope: Some(longest phase), .. } — one width for every state and phase; a longer phase ends in …",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// The three shapes, and a list row and a text block built from
/// them: one band sweeps across them all; `--reduce-motion` fixes the
/// fill.
fn skeleton_section<'a>(phase: f32, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let line = |width: f32| {
        primitives::skeleton_line(Length::Fixed(width), theme.typography().body, phase, theme)
    };
    let caption_line = |width: f32| {
        primitives::skeleton_line(
            Length::Fixed(width),
            theme.typography().caption,
            phase,
            theme,
        )
    };
    let list_row = row![
        primitives::skeleton_circle(theme.sizing().icon_large * 2.0, phase, theme),
        column![line(180.0), caption_line(260.0)].spacing(theme.spacing().xs),
    ]
    .spacing(theme.spacing().sm)
    .align_y(iced::Alignment::Center);
    components::section(
        "Skeleton",
        column![
            row![
                primitives::skeleton_block(
                    Length::Fixed(200.0),
                    Length::Fixed(120.0),
                    theme.radii_for(hyprnux_ui::theme::SurfaceLevel::Regular),
                    phase,
                    theme,
                ),
                column![line(320.0), line(280.0), line(300.0), caption_line(160.0)]
                    .spacing(theme.spacing().sm),
            ]
            .spacing(theme.spacing().md),
            list_row,
            primitives::caption(
                "skeleton_line(width, height, phase, theme) / skeleton_block(width, height, radius, ..) / skeleton_circle(diameter, ..) — phase = skeleton_phase(elapsed), redrawn by skeleton_ticks(theme)",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// The tint demo's stand-in icons, 32 px square: name, pixels, handle.
/// Built once, like [`demo_logo`].
fn tint_icons() -> &'static [(&'static str, Vec<u8>, iced::widget::image::Handle)] {
    static ICONS: std::sync::OnceLock<Vec<(&str, Vec<u8>, iced::widget::image::Handle)>> =
        std::sync::OnceLock::new();
    ICONS.get_or_init(|| {
        const SIDE: u32 = 32;
        // A white disc on `rgb`, transparent corners: an app icon's shape.
        let icon = |rgb: [u8; 3]| -> Vec<u8> {
            (0..SIDE * SIDE)
                .flat_map(|i| {
                    let (x, y) = ((i % SIDE) as f32 - 15.5, (i / SIDE) as f32 - 15.5);
                    let d = (x * x + y * y).sqrt();
                    if d > 15.5 {
                        [0, 0, 0, 0]
                    } else if d < 6.0 {
                        [255, 255, 255, 255]
                    } else {
                        [rgb[0], rgb[1], rgb[2], 255]
                    }
                })
                .collect()
        };
        [
            ("Yellow", icon([0xf5, 0xd9, 0x0a])),
            ("Blue", icon([0x1e, 0x5a, 0xdc])),
            ("Red", icon([0xd2, 0x28, 0x28])),
            ("Near white", icon([0xf2, 0xf2, 0xf2])),
            ("Near black", icon([0x10, 0x10, 0x12])),
        ]
        .into_iter()
        .map(|(name, pixels)| {
            let handle = iced::widget::image::Handle::from_rgba(SIDE, SIDE, pixels.clone());
            (name, pixels, handle)
        })
        .collect()
    })
}

/// The tint demo's icons as feature cards (two to a row) and
/// posters (a row of fixed-width ones), each on its own tint; the last
/// feature card without one, on the neutral plate.
fn feature_poster_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let card = |index: usize, poster: bool, tinted: bool| -> Element<'a, Message> {
        let (name, pixels, handle) = &tint_icons()[index];
        let pill = InstallButtonOptions {
            size: InstallButtonSize::Compact,
            tab_stop: false,
            ..Default::default()
        };
        let content = AppCardContent {
            icon: iced::widget::image(handle.clone())
                .width(64.0)
                .height(64.0)
                .into(),
            // A poster's band holds a short name and a category.
            title: if poster {
                (*name).into()
            } else {
                format!("{name} App")
            },
            // Posters show no caption.
            caption: Some(format!("{}-app", name.to_lowercase())),
            summary: Some(if poster {
                "Video".into()
            } else {
                "A stand-in app whose summary runs over two lines in a feature card, cut \
                 after the second"
                    .into()
            }),
            badges: vec![components::source_badge("Arch", None, theme)],
            trailing: Some(install_button(
                "Install",
                InstallState::Idle,
                pill,
                Message::Noop,
                theme,
            )),
        };
        let options = AppCardOptions {
            backdrop: tinted.then(|| hyprnux_ui::tint::tint_from_rgba(pixels, 32, 32, theme)),
            ..Default::default()
        };
        if poster {
            container(components::app_card_poster(
                content,
                options,
                Message::Noop,
                theme,
            ))
            .width(Length::Fixed(176.0))
            .into()
        } else {
            let meta = vec![iced::widget::text("GPL 2+")
                .font(theme.fonts().text)
                .size(theme.typography().caption)
                .style(theme.text_style(theme.text_secondary()))
                .into()];
            components::app_card_feature(content, meta, options, Message::Noop, theme)
        }
    };
    let features = column![
        row![card(0, false, true), card(1, false, true)].spacing(theme.spacing().sm),
        row![card(2, false, true), card(3, false, false)].spacing(theme.spacing().sm),
    ]
    .spacing(theme.spacing().sm);
    let posters = row![
        card(0, true, true),
        card(1, true, true),
        card(2, true, true),
        card(4, true, false)
    ]
    .spacing(theme.spacing().sm);

    components::section(
        "Feature and Poster Cards",
        column![
            features,
            posters,
            primitives::caption(
                "app_card_feature(content, meta, options, on_press, theme) — the icon on a plate \
                 of AppCardOptions::backdrop (a Tint), two lines of summary, a meta line; \
                 app_card_poster(content, options, on_press, theme) — the whole card in the \
                 tint, a band in its ink. One Tab stop each; no backdrop is the window's \
                 neutral tint (last of each).",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// An app page's header on a band of each stand-in icon's tint,
/// then one with no icon (the neutral tint): the name in the primary ink,
/// a meta line in the secondary one.
fn tinted_band_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let header = |name: &'static str, icon: Option<iced::widget::image::Handle>, tint| {
        let ink = components::band_ink(tint, theme);
        let icon: Element<'a, Message> = match icon {
            Some(handle) => iced::widget::image(handle).width(56.0).height(56.0).into(),
            None => iced::widget::Space::new().width(56.0).height(56.0).into(),
        };
        components::tinted_band(
            row![
                icon,
                column![
                    iced::widget::text(name)
                        .font(theme.text_at_weight(iced::font::Weight::Semibold))
                        .size(theme.typography().heading_small),
                    iced::widget::text("Hyprnux Labs · Utilities · 12 MB")
                        .font(theme.fonts().text)
                        .size(theme.typography().body)
                        .color(ink.secondary),
                ]
                .spacing(theme.spacing().xxs),
            ]
            .spacing(theme.spacing().md)
            .align_y(iced::Alignment::Center),
            tint,
            components::BandOptions::default(),
            theme,
        )
    };
    let bands = tint_icons()
        .iter()
        .map(|(name, pixels, handle)| {
            let tint = hyprnux_ui::tint::tint_from_rgba(pixels, 32, 32, theme);
            header(name, Some(handle.clone()), Some(tint))
        })
        .chain([header("No icon", None, None)]);

    components::section(
        "Tinted Band",
        column![
            iced::widget::Column::with_children(bands).spacing(theme.spacing().sm),
            primitives::caption(
                "tinted_band(content, tint, BandOptions { angle, height, padding, rounded }, theme) \
                 — a full-width band in a Tint's gradient, opaque with or without glass, text in \
                 the tint's ink (4.7:1 on the whole band); no tint → the window's neutral one. \
                 band_ink(tint, theme) → BandInk { primary, secondary }: the secondary starts at \
                 85 % and is raised until it holds 4.5:1 everywhere.",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// Each stand-in icon on a plate of its own tint, the name in the
/// tint's ink.
fn tint_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let radius = theme.radii().large;
    let plates = tint_icons().iter().map(|(name, pixels, handle)| {
        let tint = hyprnux_ui::tint::tint_from_rgba(pixels, 32, 32, theme);
        let background = tint.gradient(iced::Radians::PI);
        container(
            column![
                iced::widget::image(handle.clone()).width(48.0).height(48.0),
                iced::widget::text(*name)
                    .font(theme.fonts().text)
                    .size(theme.typography().body)
                    .color(tint.ink),
            ]
            .spacing(theme.spacing().xs)
            .align_x(iced::Alignment::Center),
        )
        .padding(theme.spacing().md)
        .width(Length::Fixed(132.0))
        .style(move |_theme: &iced::Theme| iced::widget::container::Style {
            background: Some(background.into()),
            border: iced::Border {
                radius: radius.into(),
                ..iced::Border::default()
            },
            ..iced::widget::container::Style::default()
        })
        .into()
    });

    components::section(
        "Tint from an Image",
        column![
            iced::widget::Row::with_children(plates)
                .spacing(theme.spacing().sm)
                .wrap(),
            primitives::caption(
                "tint::tint_from_rgba(rgba, width, height, theme) -> Tint { start, end, ink } — \
                 the icon's colour softened into the window's tint, fading toward it, and \
                 white or black ink at 4.7:1 on the whole gradient (Tint::gradient(angle)).",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// A stand-in source logo for the `BadgeIcon::Image` demo: a two-tone
/// square, as a decoded image handle the caller would pass. Built once: a
/// handle built in `view()` gets a new id and re-uploads every frame.
fn demo_logo() -> iced::widget::image::Handle {
    static LOGO: std::sync::OnceLock<iced::widget::image::Handle> = std::sync::OnceLock::new();
    LOGO.get_or_init(two_tone_square).clone()
}

fn two_tone_square() -> iced::widget::image::Handle {
    let side = 24u32;
    let pixels = (0..side * side)
        .flat_map(|i| {
            let (x, y) = (i % side, i / side);
            if (x < side / 2) == (y < side / 2) {
                [0x4a, 0x86, 0xcf, 0xff]
            } else {
                [0xf6, 0xb2, 0x1b, 0xff]
            }
        })
        .collect::<Vec<u8>>();
    iced::widget::image::Handle::from_rgba(side, side, pixels)
}

/// With and without an icon, glyph and image icons, a long label
/// cut with "…", and the badges on a list row and in a card.
/// Where something comes from: the three provenances as a badge and as a
/// footer line; Hyprnux alone takes the accent.
fn provenance_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    use hyprnux_ui::components::{provenance_badge, provenance_line, Provenance};
    let all = [
        (Provenance::User, "Added by you"),
        (Provenance::ThirdParty, "Third-party package"),
        (Provenance::Hyprnux, "From Hyprnux"),
    ];
    let badges = all
        .iter()
        .fold(row![].spacing(theme.spacing().xs), |row, &(p, label)| {
            row.push(provenance_badge(p, label, None, theme))
        });
    let lines = all.iter().fold(
        column![].spacing(theme.spacing().xs),
        |column, &(p, label)| {
            column.push(provenance_line(
                p,
                label,
                Some("Where this comes from"),
                theme,
            ))
        },
    );
    components::section(
        "Provenance",
        column![
            badges,
            lines,
            primitives::caption(
                "provenance_badge / provenance_line(Provenance::{User, ThirdParty, Hyprnux}, label, tip, theme): the app's words, the provenance's icon; display only.",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn source_badge_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    use hyprnux_ui::components::{source_badge, source_badge_with_tooltip, BadgeIcon};
    use hyprnux_ui::icons::IconName;
    let badges = || {
        row![
            source_badge("Flathub", Some(BadgeIcon::Image(demo_logo())), theme),
            source_badge("Arch", Some(BadgeIcon::Glyph(IconName::Package)), theme),
            source_badge("12 MB", None, theme),
            source_badge_with_tooltip(
                "Ships with Hyprnux",
                Some(BadgeIcon::Glyph(IconName::ShieldCheck)),
                "Installed and kept up to date with the system",
                theme,
            ),
        ]
        .spacing(theme.spacing().xs)
        .align_y(iced::Alignment::Center)
    };
    let on_row = components::list_row(
        IconName::Package,
        "Firefox",
        Some("Web browser"),
        badges(),
        theme,
    );
    let on_card = components::card(
        column![primitives::body("On a card", theme), badges(),].spacing(theme.spacing().sm),
        theme,
    );
    components::section(
        "Source Badge",
        column![
            badges(),
            row![
                source_badge("AUR, community packages, not reviewed by Hyprnux", None, theme),
                source_badge(
                    "Snap Store, a very long source name",
                    Some(BadgeIcon::Glyph(IconName::Package)),
                    theme
                ),
            ]
            .spacing(theme.spacing().xs),
            on_row,
            on_card,
            primitives::caption(
                "source_badge(label, Option<BadgeIcon::{Glyph, Image}>, theme) / source_badge_with_tooltip(.., tip, theme) — neutral, badge_height, cut with … past 160 px; not focusable",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// One demo card: `name`'s fallback icon, a summary, a source badge and a
/// compact install pill (no Tab stop on a tile).
fn demo_card<'a>(
    name: &str,
    summary: Option<&str>,
    layout: CardLayout,
    options: AppCardOptions,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    demo_card_with(name, None, summary, layout, options, theme)
}

/// [`demo_card`] with a caption line under the title (a package name).
fn demo_card_with<'a>(
    name: &str,
    caption: Option<&str>,
    summary: Option<&str>,
    layout: CardLayout,
    options: AppCardOptions,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    use hyprnux_ui::components::{app_icon_fallback, source_badge, BadgeIcon};
    let icon = match layout {
        CardLayout::Tile => theme.sizing().app_card_tile_icon,
        CardLayout::Row => theme.sizing().app_card_row_icon,
    };
    let pill = InstallButtonOptions {
        size: InstallButtonSize::Compact,
        tab_stop: layout == CardLayout::Row,
        disabled: options.dimmed,
        ..Default::default()
    };
    app_card(
        AppCardContent {
            icon: app_icon_fallback(name, icon, theme),
            title: name.to_string(),
            caption: caption.map(str::to_string),
            summary: summary.map(str::to_string),
            badges: vec![
                source_badge("Flathub", Some(BadgeIcon::Image(demo_logo())), theme),
                source_badge("12 MB", None, theme),
            ],
            trailing: Some(install_button(
                "Install",
                InstallState::Idle,
                pill,
                Message::NoOp,
                theme,
            )),
        },
        AppCardOptions { layout, ..options },
        Message::NoOp,
        theme,
    )
}

/// At rest, hovered (`highlighted`), dimmed, with a long title and
/// summary, without a summary, and the skeleton of the same size.
fn app_card_section<'a>(
    layout: CardLayout,
    phase: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let hovered = AppCardOptions {
        highlighted: true,
        ..Default::default()
    };
    let dimmed = AppCardOptions {
        dimmed: true,
        ..Default::default()
    };
    let cards = [
        demo_card(
            "Firefox",
            Some("Fast, private web browser"),
            layout,
            AppCardOptions::default(),
            theme,
        ),
        demo_card("GIMP", Some("Image editor"), layout, hovered, theme),
        demo_card(
            "Steam",
            Some("Not available on this machine"),
            layout,
            dimmed,
            theme,
        ),
        demo_card(
            "LibreOffice Writer Professional Edition",
            Some("A word processor with everything you need, and more than you will ever use"),
            layout,
            AppCardOptions::default(),
            theme,
        ),
        demo_card("Blender", None, layout, AppCardOptions::default(), theme),
        app_card_skeleton(layout, phase, theme),
    ];
    // Two apps of the same name told apart by their package, one package
    // too long for the card, cut in the middle, and the matching skeleton.
    let captioned = [
        ("Agenda", "gnome-agenda"),
        ("Agenda", "maui-agenda"),
        ("Notes", "org.example.notes.with-a-very-long-package-name"),
    ]
    .map(|(name, caption)| {
        demo_card_with(
            name,
            Some(caption),
            Some("Calendar and tasks"),
            layout,
            AppCardOptions::default(),
            theme,
        )
    })
    .into_iter()
    .chain(std::iter::once(app_card_skeleton_captioned(
        layout, phase, theme,
    )));
    let (title, body): (&str, Element<'a, Message>) = match layout {
        CardLayout::Tile => {
            let width = theme.sizing().app_card_tile_width;
            let mut tiles = row![].spacing(theme.spacing().sm);
            let mut more = row![].spacing(theme.spacing().sm);
            for (index, card) in cards.into_iter().enumerate() {
                let card = iced::widget::container(card).width(width);
                if index < 3 {
                    tiles = tiles.push(card);
                } else {
                    more = more.push(card);
                }
            }
            let captioned =
                row(captioned.map(|card| iced::widget::container(card).width(width).into()))
                    .spacing(theme.spacing().sm);
            (
                "App Card — Tile",
                column![tiles, more, captioned]
                    .spacing(theme.spacing().sm)
                    .into(),
            )
        }
        CardLayout::Row => (
            "App Card — Row",
            iced::widget::Column::with_children(cards.into_iter().chain(captioned))
                .spacing(theme.spacing().xs)
                .into(),
        ),
    };
    components::section(
        title,
        column![
            body,
            primitives::caption(
                "app_card(AppCardContent { icon, title, caption, summary, badges, trailing }, AppCardOptions { layout, dimmed, highlighted, id }, on_press, theme) / app_card_skeleton(layout, phase, theme) / app_card_skeleton_captioned(..) — a tile is one Tab stop, a row two; the trailing control sits above the press area. The last group: a caption under the title tells two apps of the same name apart (their package), cut in the middle, whole on hover; a grid captions every card or none.",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// Tile cards in as many columns as the width allows (try a
/// narrow and a wide `--size`), then the same grid while loading. Arrows
/// move the focus between cards once Tab has reached one, and the page
/// scrolls to keep the focused card on screen (`reflow_grid_with_focus`
/// and `scroll_into_view`).
fn reflow_grid_section<'a>(phase: f32, theme: &HyprnuxTheme) -> Element<'a, Message> {
    use hyprnux_ui::components::{reflow_grid, reflow_grid_with_focus, ReflowGridOptions};
    let options = ReflowGridOptions {
        min_item_width: theme.sizing().app_card_tile_width * 0.8,
        max_columns: 5,
        ..Default::default()
    };
    let names = [
        ("Firefox", "Fast, private web browser"),
        ("GIMP", "Image editor"),
        ("Blender", "3D creation suite"),
        ("Inkscape", "Vector graphics editor"),
        ("Kdenlive", "Video editor"),
        ("Krita", "Digital painting"),
        ("Thunderbird", "Mail and calendar"),
    ];
    let cards = names
        .iter()
        .map(|(name, summary)| {
            demo_card(
                name,
                Some(summary),
                CardLayout::Tile,
                AppCardOptions::default(),
                theme,
            )
        })
        .collect();
    let skeletons = (0..5)
        .map(|_| app_card_skeleton(CardLayout::Tile, phase, theme))
        .collect();
    components::section(
        "Reflow Grid",
        column![
            reflow_grid_with_focus(cards, options, Message::CatalogFocusMoved, theme),
            reflow_grid(skeletons, options, theme),
            primitives::caption(
                "reflow_grid(items, ReflowGridOptions { min_item_width, max_columns, spacing }, theme) — columns from the width on every layout; the last row stays left; arrows move between items; no Tab stop of its own; reflow_grid_with_focus + scroll_into_view keep the focused card on screen",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// The Shelf's last card, for `scroll_to_show`.
pub fn shelf_end_id() -> iced::widget::Id {
    iced::widget::Id::new("catalog-shelf-end")
}

/// A shelf of tile cards wider than the page. Once Tab has reached
/// a card, Left and Right move along the shelf, stop at its ends, and the
/// shelf scrolls to keep the focused card on screen.
fn shelf_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let names = [
        ("Firefox", "Fast, private web browser"),
        ("GIMP", "Image editor"),
        ("Blender", "3D creation suite"),
        ("Inkscape", "Vector graphics editor"),
        ("Kdenlive", "Video editor"),
        ("Krita", "Digital painting"),
        ("Thunderbird", "Mail and calendar"),
        ("Audacity", "Audio editor"),
        ("Darktable", "Photo workflow"),
    ];
    let width = theme.sizing().app_card_tile_width;
    let last = names.len() - 1;
    let cards = names.iter().enumerate().map(|(index, (name, summary))| {
        let card = iced::widget::container(demo_card(
            name,
            Some(summary),
            CardLayout::Tile,
            AppCardOptions::default(),
            theme,
        ))
        .width(width);
        if index == last {
            card.id(shelf_end_id()).into()
        } else {
            card.into()
        }
    });
    let band = components::themed_scrollable_horizontal(
        iced::widget::Row::with_children(cards)
            .spacing(theme.spacing().sm)
            .padding([theme.spacing().sm, 0.0]),
        theme,
    );
    components::section(
        "Shelf",
        column![
            components::shelf_keys(band, theme),
            primitives::caption(
                "shelf_keys(content, theme) — wrap the band's scrollable: Left and Right go where Shift+Tab and Tab would, never out of the band nor round it, and the band scrolls to show the focus; every card stays a Tab stop",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// The page's scroll read back and restored, as a store restores a
/// page's scroll when the user goes Back: scroll down, remember, scroll
/// elsewhere, restore.
fn scroll_memory_section<'a>(
    remembered: Option<f32>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    use hyprnux_ui::theme::ButtonVariant;
    let status = match remembered {
        Some(y) => format!("Remembered: {y:.0} px from the top"),
        None => "Nothing remembered yet".to_string(),
    };
    components::section(
        "Scroll Position",
        column![
            row![
                primitives::button(
                    "Remember this scroll",
                    ButtonVariant::Secondary,
                    Message::CatalogRememberScroll,
                    theme,
                ),
                primitives::button(
                    "Restore it",
                    ButtonVariant::Secondary,
                    Message::CatalogRestoreScroll,
                    theme,
                ),
                primitives::button(
                    "Show the Shelf's last card",
                    ButtonVariant::Secondary,
                    Message::CatalogShowShelfEnd,
                    theme,
                ),
            ]
            .spacing(theme.spacing().sm),
            primitives::caption(&status, theme),
            primitives::caption(
                "scroll_offset(id, |Option<AbsoluteOffset>| Message) reads a scrollable's offset (None for an unknown id); scroll_to(id, offset) puts it back; scroll_to_show(id, theme) scrolls the page and the Shelf to a card without moving the focus",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}
