use iced::widget::{column, container, row, scrollable, text, Space, Stack};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding};

use hyprnux_ui::components;
use hyprnux_ui::components::SurfaceLevel;
use hyprnux_ui::primitives;
use hyprnux_ui::theme::HyprnuxTheme;

use crate::Message;

/// Shared between this page's scrollable and `main.rs`'s `--scroll-offset`
/// startup `Task` — see `backdrop_glass_section`.
pub fn backdrop_scroll_id() -> iced::widget::Id {
    iced::widget::Id::new("liquid-glass-backdrop-scroll")
}

pub fn view<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    column![
        glass_looks_board(theme),
        backdrop_glass_section(theme),
        app_glass_panel_section(theme),
        glass_surfaces_section(theme),
        glass_bubbles_section(theme),
        presets_section(theme),
        interactive_section(theme),
    ]
    .spacing(theme.spacing().lg)
    .into()
}

// ============================================================================
// Glass looks board — three presets side by side
// over an identical backdrop, fully visible at 1055x828 with no scrolling
// (it's the first section on the page). Rows: the two faithful hyprglass
// ports (shown as-is, warts and all, for honest comparison) and a new
// "Clear" preset designed to look Apple-like. See
// `GlassPreset::clear`'s doc for that preset's goals.
// ============================================================================

const GLASS_LOOKS_BAND_HEIGHT: f32 = 118.0;

fn glass_looks_board<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let dark = theme.is_dark();

    let rows = column![
        glass_look_row(
            theme,
            "1. hyprglass window (faithful port)",
            hyprnux_ui::GlassPreset::hyprglass_window(dark),
            "look-window-toolbar",
            "look-window-save",
            "look-window-share",
        ),
        glass_look_row(
            theme,
            "2. hyprglass ui (faithful port)",
            hyprnux_ui::GlassPreset::hyprglass_ui(),
            "look-ui-toolbar",
            "look-ui-save",
            "look-ui-share",
        ),
        glass_look_row(
            theme,
            "3. Clear (Apple-like, new)",
            hyprnux_ui::GlassPreset::clear(dark),
            "look-clear-toolbar",
            "look-clear-save",
            "look-clear-share",
        ),
    ]
    .spacing(theme.spacing().sm);

    components::section(
        "Glass looks — preset comparison",
        column![
            primitives::body(
                "Identical backdrop (stripes + thin-line grid + text card) under three \
                 glass presets. Labels use the theme's primary text colour, so each \
                 row shows how readable that colour stays through its preset.",
                theme,
            ),
            rows,
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn glass_look_row<'a>(
    theme: &HyprnuxTheme,
    title: &'static str,
    preset: hyprnux_ui::GlassPreset,
    toolbar_key: &'static str,
    save_key: &'static str,
    share_key: &'static str,
) -> Element<'a, Message> {
    let toolbar = primitives::glass_pill(
        text("Glass Toolbar")
            .font(theme.fonts().text)
            .size(13.0)
            .style(theme.text_style(theme.colors().text_primary)),
        170.0,
        40.0,
        preset,
        toolbar_key,
    );
    let button_a = primitives::glass_pill(
        text("Save")
            .font(theme.fonts().text)
            .size(13.0)
            .style(theme.text_style(theme.colors().text_primary)),
        84.0,
        36.0,
        preset,
        save_key,
    );
    let button_b = primitives::glass_pill(
        text("Share")
            .font(theme.fonts().text)
            .size(13.0)
            .style(theme.text_style(theme.colors().text_primary)),
        84.0,
        36.0,
        preset,
        share_key,
    );

    let overlay = container(row![toolbar, button_a, button_b].spacing(theme.spacing().sm))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center);

    let banded: Element<'a, Message> = Stack::new()
        .push(glass_look_backdrop(theme))
        .push(overlay)
        .width(Length::Fill)
        .height(Length::Fixed(GLASS_LOOKS_BAND_HEIGHT))
        .into();

    column![primitives::caption(title, theme), banded]
        .spacing(theme.spacing().xxs)
        .into()
}

/// Same backdrop for every row: colour stripes (left), a thin-line grid
/// (middle — straight lines make edge refraction/lensing obvious), and a
/// text card (right — legibility reference, independent of the glass
/// elements' own labels).
fn glass_look_backdrop<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let stripe_colors: [(u8, u8, u8); 6] = [
        (255, 64, 64),
        (255, 170, 40),
        (240, 220, 40),
        (60, 200, 110),
        (50, 140, 255),
        (170, 80, 255),
    ];
    let mut stripes = row![];
    for (r, g, b) in stripe_colors {
        let color = Color::from_rgb8(r, g, b);
        stripes = stripes.push(
            container(text("").font(theme.fonts().text))
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_: &iced::Theme| container::Style {
                    background: Some(Background::Color(color)),
                    ..Default::default()
                }),
        );
    }

    let text_card = container(
        column![
            text("Aa Bb Cc")
                .font(theme.fonts().text)
                .size(18.0)
                .color(Color::WHITE),
            text("Refraction & blur test card")
                .font(theme.fonts().text)
                .size(12.0)
                .color(Color::from_rgba(1.0, 1.0, 1.0, 0.85)),
        ]
        .spacing(4.0),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .padding(12.0)
    .align_y(Alignment::Center)
    .style(|_: &iced::Theme| container::Style {
        background: Some(Background::Color(Color::from_rgb8(38, 46, 74))),
        ..Default::default()
    });

    row![
        container(stripes)
            .width(Length::FillPortion(2))
            .height(Length::Fill),
        container(thin_line_grid(theme))
            .width(Length::FillPortion(2))
            .height(Length::Fill),
        container(text_card)
            .width(Length::FillPortion(2))
            .height(Length::Fill),
    ]
    .into()
}

/// A grid of thin lines over a mid-tone background — straight edges bend
/// visibly under real lensing/refraction, unlike a flat tint.
fn thin_line_grid<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let bg = Color::from_rgb8(88, 98, 128);
    let line = Color::from_rgba(1.0, 1.0, 1.0, 0.55);

    let mut v_lines = row![];
    for i in 0..8 {
        if i > 0 {
            v_lines = v_lines.push(Space::new().width(Length::Fixed(20.0)));
        }
        v_lines = v_lines.push(
            container(text("").font(theme.fonts().text))
                .width(Length::Fixed(1.5))
                .height(Length::Fill)
                .style(move |_: &iced::Theme| container::Style {
                    background: Some(Background::Color(line)),
                    ..Default::default()
                }),
        );
    }

    let mut h_lines = column![];
    for i in 0..4 {
        if i > 0 {
            h_lines = h_lines.push(Space::new().height(Length::Fixed(24.0)));
        }
        h_lines = h_lines.push(
            container(text("").font(theme.fonts().text))
                .width(Length::Fill)
                .height(Length::Fixed(1.5))
                .style(move |_: &iced::Theme| container::Style {
                    background: Some(Background::Color(line)),
                    ..Default::default()
                }),
        );
    }

    Stack::new()
        .push(
            container(text("").font(theme.fonts().text))
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_: &iced::Theme| container::Style {
                    background: Some(Background::Color(bg)),
                    ..Default::default()
                }),
        )
        .push(
            container(v_lines.height(Length::Fill))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center),
        )
        .push(
            container(h_lines.width(Length::Fill))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_y(Alignment::Center),
        )
        .into()
}

/// Deterministic demo for the backdrop-sampling glass:
/// colourful, high-detail scroll content (stripes + cards + text) behind a
/// floating glass toolbar and two glass buttons, so a screenshot at
/// `--scroll-offset 0` vs `--scroll-offset 300` shows the refraction
/// tracking scrolled content frame-perfectly (no screencopy blink).
fn backdrop_glass_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let scroll = scrollable(colorful_scroll_content(theme))
        .id(backdrop_scroll_id())
        .width(Length::Fill)
        .height(Length::Fixed(460.0));

    let preset = hyprnux_ui::GlassPreset::hyprglass_window(theme.is_dark());
    // Labels drawn ON the glass use the theme's primary text colour, not
    // `caption`/`body`'s muted secondary/tertiary — those read as "dim
    // grey" against glass.

    let toolbar = primitives::glass_pill(
        row![text("Glass Toolbar")
            .font(theme.fonts().text)
            .size(14.0)
            .style(theme.text_style(theme.colors().text_primary))]
        .spacing(theme.spacing().sm)
        .align_y(Alignment::Center),
        220.0,
        56.0,
        preset,
        "scroll-demo-toolbar",
    );
    let button_a = primitives::glass_pill(
        text("Save")
            .font(theme.fonts().text)
            .size(14.0)
            .style(theme.text_style(theme.colors().text_primary)),
        100.0,
        48.0,
        preset,
        "scroll-demo-save",
    );
    let button_b = primitives::glass_pill(
        text("Share")
            .font(theme.fonts().text)
            .size(14.0)
            .style(theme.text_style(theme.colors().text_primary)),
        100.0,
        48.0,
        preset,
        "scroll-demo-share",
    );

    let floating = container(
        column![
            toolbar,
            row![button_a, button_b].spacing(theme.spacing().sm),
        ]
        .spacing(theme.spacing().sm)
        .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .align_x(Alignment::Center)
    .padding(Padding {
        top: 24.0,
        ..Padding::ZERO
    });

    let stacked: Element<'a, Message> = Stack::new()
        .push(scroll)
        .push(floating)
        .width(Length::Fill)
        .height(Length::Fixed(460.0))
        .into();

    components::section(
        "Backdrop Glass — real refraction",
        column![
            primitives::body(
                "Real backdrop-filter glass: the toolbar/buttons sample the app's own \
                 already-drawn frame content (this scrollable), not a screen capture — \
                 frame-perfect during scroll, no blink. Compare against the screencopy-based \
                 glass below, which only samples the desktop behind the whole window.",
                theme,
            ),
            stacked,
            primitives::caption(
                "hyprglass 'window' preset ported to WGSL: edge refraction/lensing, \
                 chromatic aberration, real 2-pass frosted blur, fresnel, specular, bevel. \
                 Launch with --scroll-offset N for deterministic QA capture.",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn colorful_scroll_content<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let palette: [(u8, u8, u8); 12] = [
        (255, 92, 92),
        (255, 159, 67),
        (255, 214, 79),
        (146, 219, 84),
        (72, 201, 176),
        (84, 160, 255),
        (127, 106, 255),
        (214, 92, 255),
        (255, 92, 200),
        (92, 227, 227),
        (227, 227, 92),
        (150, 150, 255),
    ];

    let mut col = column![stripes_card(theme)]
        .spacing(theme.spacing().md)
        .padding(theme.spacing().md);

    for (i, (r, g, b)) in palette.iter().enumerate() {
        let color = Color::from_rgb8(*r, *g, *b);
        let card = container(
            column![
                text(format!("Card {:02}", i + 1))
                    .font(theme.fonts().text)
                    .size(20.0)
                    .color(Color::WHITE),
                text(
                    "High-detail scroll content for glass refraction QA — sharp edges \
                     make blur/lensing obvious under the glass elements above."
                )
                .font(theme.fonts().text)
                .size(13.0)
                .color(Color::from_rgba(1.0, 1.0, 1.0, 0.85)),
            ]
            .spacing(6.0),
        )
        .width(Length::Fill)
        .height(Length::Fixed(120.0))
        .padding(16.0)
        .style(move |_: &iced::Theme| container::Style {
            background: Some(Background::Color(color)),
            border: Border {
                radius: 12.0.into(),
                ..Border::default()
            },
            ..Default::default()
        });
        col = col.push(card);
    }

    col.into()
}

/// A row of saturated color bars — sharp, high-frequency edges make the
/// glass's blur/refraction trivially easy to see (or spot as missing) in a
/// screenshot crop.
fn stripes_card<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let stripe_colors: [(u8, u8, u8); 8] = [
        (255, 0, 0),
        (255, 128, 0),
        (255, 255, 0),
        (0, 200, 0),
        (0, 180, 255),
        (0, 0, 255),
        (160, 0, 255),
        (255, 0, 160),
    ];

    let mut bars = row![].height(Length::Fixed(120.0));
    for (r, g, b) in stripe_colors {
        let color = Color::from_rgb8(r, g, b);
        bars = bars.push(
            container(text("").font(theme.fonts().text))
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_: &iced::Theme| container::Style {
                    background: Some(Background::Color(color)),
                    ..Default::default()
                }),
        );
    }

    container(bars)
        .width(Length::Fill)
        .height(Length::Fixed(120.0))
        .style(|_: &iced::Theme| container::Style {
            border: Border {
                radius: 12.0.into(),
                ..Border::default()
            },
            ..Default::default()
        })
        .into()
}

// ============================================================================
// `primitives::app_glass_panel` — the "always in-app, never compositor"
// building block real menus/dialogs/veils use under the hood
// (`components::menu_button::menu_panel_surface`, `components::feedback::
// dialog_panel_glass`/`modal_overlay`'s scrim) — demoed here as a plain
// floating card rather than a menu/dialog itself (those already have their
// own dedicated showcase demos elsewhere): the point on *this* page is the
// shader path in isolation, the same reason `backdrop_glass_section` above
// exists.
// ============================================================================

fn app_glass_panel_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let preset =
        hyprnux_ui::GlassPreset::clear(theme.is_dark()).with_corner_radius(theme.radii().medium);

    let card = primitives::app_glass_panel(
        column![
            text("App-only glass")
                .font(theme.fonts().text)
                .size(14.0)
                .style(theme.text_style(theme.colors().text_primary)),
            text("Always this shader — never glass_panel's compositor upgrade.")
                .font(theme.fonts().text)
                .size(12.0)
                .style(theme.text_style(theme.colors().text_secondary)),
        ]
        .spacing(4.0)
        .padding(theme.spacing().sm),
        Length::Fixed(260.0),
        Length::Fixed(84.0),
        preset,
        "app-glass-panel-demo",
    );

    let overlay = container(card)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center);

    let banded: Element<'a, Message> = Stack::new()
        .push(stripes_card(theme))
        .push(overlay)
        .width(Length::Fill)
        .height(Length::Fixed(120.0))
        .into();

    components::section(
        "App Glass Panel — always in-app, never compositor",
        column![
            primitives::body(
                "primitives::app_glass_panel draws this exact backdrop-sampling shader \
                 behind its content unconditionally — unlike glass_panel/glass_pill, it never \
                 upgrades to a compositor subsurface. Use it for a surface that must blur the \
                 app's own already-drawn content specifically (menus, dialogs, sheets, veils), \
                 because hyprglass's compositor items are capsule-shaped with one global \
                 material for now.",
                theme,
            ),
            banded,
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn glass_surfaces_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Glass Surfaces",
        column![
            primitives::body(
                "These surfaces use the liquid glass shader when Glass is ON.",
                theme
            ),
            row![
                components::surface(
                    iced::widget::container(
                        column![
                            primitives::body("Thin", theme),
                            primitives::caption("Sidebar / chrome level", theme),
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
                            primitives::body("Regular", theme),
                            primitives::caption("Cards / sections", theme),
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
                            primitives::body("Thick", theme),
                            primitives::caption("Dialogs / inputs", theme),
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
                "Toggle Glass ON/OFF in sidebar to compare shader vs flat rendering",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn glass_bubbles_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    // Exact user hyprglass config:
    // tint_color = 0x021d3c20 → rgb [0.008, 0.114, 0.235], alpha = 0x20/0xFF = 0.125
    let glass_config = hyprnux_ui::LiquidGlassConfig {
        corner_radius: 24.0,
        edge_thickness: 0.06,
        rounding_power: 1.0,
        refraction_strength: 0.6,
        chromatic_aberration: 0.05,
        lens_distortion: 2.0,
        fresnel_strength: 0.3,
        specular_strength: 0.8,
        brightness: 1.0,
        contrast: 1.0,
        saturation: 1.0,
        tint_color: [0.008, 0.114, 0.235],
        tint_alpha: 0.1,
        glass_opacity: 1.0,
        vibrancy: 0.0,
        vibrancy_darkness: 0.0,
        adaptive_dim: 0.0,
        adaptive_boost: 0.0,
        cursor_reactive: false,
    };

    // Stack: button at bottom, glass bubble on top
    let button: Element<'a, Message> = iced::widget::container(primitives::button(
        "Toto",
        primitives::ButtonVariant::Primary,
        Message::Noop,
        theme,
    ))
    // `center_x`/`center_y` set width/height to their argument, which
    // would clobber the fixed 200x48 sizing above and stretch the button
    // to the full stack height instead of centering it inside it.
    .width(Length::Fixed(200.0))
    .height(Length::Fixed(48.0))
    .align_x(iced::Alignment::Center)
    .align_y(iced::Alignment::Center)
    .into();

    let glass_overlay: Element<'a, Message> = primitives::glass_bubble(
        glass_config,
        Length::Fixed(200.0),
        Length::Fixed(64.0),
        theme,
    );

    let stacked: Element<'a, Message> = Stack::new()
        .push(button)
        .push(glass_overlay)
        .width(Length::Fixed(200.0))
        .height(Length::Fixed(64.0))
        .into();

    components::section(
        "Glass Bubble over Button",
        column![
            primitives::body("Glass bubble overlaid on \"Toto\" button.", theme),
            stacked,
            primitives::caption(
                "glass_opacity=1, tint=0x021d3c20, fresnel=0.3, specular=0.8, corner_radius=24",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn presets_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Preset Comparison",
        column![
            primitives::body(
                "Each preset adapts to dark/light mode automatically.",
                theme,
            ),
            row![
                primitives::glass_surface(
                    column![
                        primitives::body("Subtle", theme),
                        primitives::caption("Low refraction, soft glow", theme),
                    ]
                    .spacing(theme.spacing().xxs),
                    hyprnux_ui::LiquidGlassConfig::subtle(theme.is_dark()),
                    theme,
                ),
                primitives::glass_surface(
                    column![
                        primitives::body("Standard", theme),
                        primitives::caption("Balanced glass effect", theme),
                    ]
                    .spacing(theme.spacing().xxs),
                    hyprnux_ui::LiquidGlassConfig::standard(theme.is_dark()),
                    theme,
                ),
                primitives::glass_surface(
                    column![
                        primitives::body("Punchy", theme),
                        primitives::caption("High contrast, vivid", theme),
                    ]
                    .spacing(theme.spacing().xxs),
                    hyprnux_ui::LiquidGlassConfig::punchy(theme.is_dark()),
                    theme,
                ),
            ]
            .spacing(theme.spacing().md),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn interactive_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Interactive States",
        column![
            primitives::body(
                "Buttons with glass hover/active — Secondary and Ghost variants get glass treatment when Glass is ON.",
                theme,
            ),
            row![
                primitives::button(
                    "Secondary",
                    primitives::ButtonVariant::Secondary,
                    Message::Noop,
                    theme,
                ),
                primitives::button(
                    "Ghost",
                    primitives::ButtonVariant::Ghost,
                    Message::Noop,
                    theme,
                ),
                primitives::button(
                    "Primary (no glass)",
                    primitives::ButtonVariant::Primary,
                    Message::Noop,
                    theme,
                ),
            ]
            .spacing(theme.spacing().sm),
            row![
                primitives::button_with_icon(
                    hyprnux_ui::icons::IconName::Star,
                    "Glass Icon+Label",
                    primitives::ButtonVariant::Secondary,
                    Message::Noop,
                    theme,
                ),
                primitives::icon_button(
                    hyprnux_ui::icons::IconName::Gear,
                    Message::Noop,
                    theme,
                ),
                primitives::icon_button(
                    hyprnux_ui::icons::IconName::MagnifyingGlass,
                    Message::Noop,
                    theme,
                ),
            ]
            .spacing(theme.spacing().sm),
            primitives::caption(
                "Glass effect animates on hover (100ms) and active (200ms) with ease-out cubic",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}
