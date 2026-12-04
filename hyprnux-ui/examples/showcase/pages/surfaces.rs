use iced::widget::{column, container, row};
use iced::{Element, Length};

use hyprnux_ui::components;
use hyprnux_ui::components::{Elevation, RecessStyle, SurfaceLevel};
use hyprnux_ui::icons::IconName;
use hyprnux_ui::primitives;
use hyprnux_ui::theme::HyprnuxTheme;

use crate::Message;

pub fn view<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    column![
        card_section(theme),
        section_section(theme),
        surface_levels_section(theme),
        recessed_raised_section(theme),
    ]
    .spacing(theme.spacing().lg)
    .into()
}

fn card_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Card",
        column![
            row![
                components::card(
                    column![
                        primitives::body("Untitled card with default padding", theme),
                        primitives::caption("Uses SurfaceLevel::Regular", theme),
                    ]
                    .spacing(theme.spacing().xs),
                    theme,
                ),
                components::card(
                    primitives::body("Another card — same glass surface", theme),
                    theme,
                ),
            ]
            .spacing(theme.spacing().md),
            primitives::caption("card(content, theme)", theme),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn section_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Section (Titled Card)",
        column![
            components::section(
                "Example Section",
                column![
                    primitives::body(
                        "Section has a heading + content inside a glass surface.",
                        theme
                    ),
                    primitives::body_secondary(
                        "The heading uses HeadingLevel::Large internally.",
                        theme
                    ),
                ]
                .spacing(theme.spacing().xs),
                theme,
            ),
            primitives::caption("section(title, content, theme)", theme),
            components::section_disabled(
                "Inactive Section",
                column![
                    primitives::toggle_disabled("A setting that doesn't apply", None, true, theme),
                    primitives::slider_disabled(0.0, 100.0, 40.0, theme),
                ]
                .spacing(theme.spacing().xs),
                theme,
            ),
            primitives::caption(
                "section_disabled(title, content, theme) — the same card and footprint, title dimmed (heading_disabled); its controls come dimmed from the caller.",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn surface_levels_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Surface Levels",
        column![
            row![
                components::surface(
                    iced::widget::container(
                        column![
                            primitives::body("Thin (level 0)", theme),
                            primitives::caption("Lightest glass", theme),
                        ]
                        .spacing(theme.spacing().xxs),
                    )
                    .padding(theme.spacing().md),
                    SurfaceLevel::Thin,
                    theme,
                ),
                components::surface(
                    iced::widget::container(
                        column![
                            primitives::body("Regular (level 1)", theme),
                            primitives::caption("Default glass", theme),
                        ]
                        .spacing(theme.spacing().xxs),
                    )
                    .padding(theme.spacing().md),
                    SurfaceLevel::Regular,
                    theme,
                ),
                components::surface(
                    iced::widget::container(
                        column![
                            primitives::body("Thick (level 2)", theme),
                            primitives::caption("Heaviest glass — dialogs", theme),
                        ]
                        .spacing(theme.spacing().xxs),
                    )
                    .padding(theme.spacing().md),
                    SurfaceLevel::Thick,
                    theme,
                ),
            ]
            .spacing(theme.spacing().md),
            primitives::caption(
                "surface(content, SurfaceLevel::Thin|Regular|Thick, theme)",
                theme
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn recessed_raised_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let recessed_demo = components::recessed(
        column![
            primitives::caption("Sidebar / nav well", theme),
            components::nav_item(IconName::House, "Dashboard", true, Message::Noop, theme),
            components::nav_item(IconName::Gear, "Settings", false, Message::Noop, theme),
        ]
        .spacing(theme.spacing().xs)
        .padding(theme.spacing().sm),
        theme,
    );

    // `recessed()` renders `RecessStyle::Tint` (the shipped default) — its
    // own darkening layer carries the separation, so the content box beside
    // it (styled like `components::layout::content_pane`: Thick top-left
    // radius) needs no shadow of its own, exactly as it looks beside real
    // content.
    let content_style = {
        let base_style = theme.surface_style(SurfaceLevel::Base, Elevation::Flat);
        let radius = iced::border::top_left(theme.radii_for(SurfaceLevel::Thick));
        let shadow = RecessStyle::Tint.shadow(theme).unwrap_or_default();
        move |t: &iced::Theme| {
            let mut resolved = base_style(t);
            resolved.border.radius = radius;
            resolved.shadow = shadow;
            resolved
        }
    };
    let content_demo = container(primitives::caption("Content", theme))
        .padding(theme.spacing().sm)
        .width(Length::Fixed(140.0))
        .height(Length::Fixed(160.0))
        .style(content_style);

    let raised_demo = components::raised(
        row![
            primitives::icon_button(IconName::Plus, Message::Noop, theme),
            primitives::icon_button(IconName::ArrowsClockwise, Message::Noop, theme),
        ]
        .spacing(theme.spacing().xs),
        theme.radii().pill,
        theme,
    );

    components::section(
        "Recessed / Raised",
        column![
            row![
                container(recessed_demo)
                    .width(Length::Fixed(160.0))
                    .height(Length::Fixed(160.0)),
                content_demo,
                container(raised_demo)
                    .width(Length::Fixed(160.0))
                    .height(Length::Fixed(160.0))
                    .center_y(Length::Fixed(160.0)),
            ]
            .spacing(theme.spacing().lg),
            primitives::caption(
                "recessed(content, theme) — Thin glass + RecessStyle::Tint's own darkening layer, no shadow at all (RecessStyle::shadow resolves None for it).",
                theme,
            ),
            primitives::caption(
                "raised(content, radius, theme) — Thin + Raised shadow + top highlight; radius overrides Thin's flush 0 (e.g. theme.radii().pill for a floating pill).",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}
