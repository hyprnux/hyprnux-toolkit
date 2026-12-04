//! Kitchen Sink — a realistic composed "Settings > Appearance"-style page
//! built entirely from `hyprnux-ui` components. This is the design
//! system's visual QA gate going forward: if a token/tier/text-role change
//! breaks legibility or spacing anywhere, it should show up here first,
//! before it ships in `hyprnux-settings` or `hyprnux-droplet-gui`.
//!
//! Row-density A/B (`--variant N`, default 1): `1` = the shipped default
//! `list_row` (44px min height / 12px padding); `2` = the roomier A/B
//! (52px min height / 16px padding) — a
//! deliberate, documented showcase-only duplicate of `list_row`'s layout
//! (not a knob on the production component — see `roomy_list_row` below).
//! This is the only style axis on this page.

use iced::widget::{button as iced_button, column, container, row, text, Space};
use iced::{Border, Color, Element, Length};

use hyprnux_ui::components;
use hyprnux_ui::contrast;
use hyprnux_ui::icons::{icon_text, IconName};
use hyprnux_ui::primitives;
use hyprnux_ui::theme::{ButtonVariant, HeadingLevel, HyprnuxTheme, SurfaceLevel};

use crate::Message;

/// Interactive demo state for the Kitchen Sink page — same pattern as
/// `form_controls::FormControlsState` / `navigation::NavigationState`.
pub struct KitchenSinkState {
    pub notifications_enabled: bool,
    pub font_options: Vec<String>,
    pub font_selected: String,
    pub roundness: f32,
    pub color_presets: Vec<String>,
    pub color_index: usize,
}

impl Default for KitchenSinkState {
    fn default() -> Self {
        Self {
            notifications_enabled: true,
            font_options: vec![
                "DM Sans".to_string(),
                "Inter".to_string(),
                "Noto Sans".to_string(),
            ],
            font_selected: "DM Sans".to_string(),
            roundness: 1.0,
            color_presets: vec![
                "#4D8FEB".to_string(),
                "#4DD68C".to_string(),
                "#E6A03C".to_string(),
                "#E65C5C".to_string(),
            ],
            color_index: 0,
        }
    }
}

/// Minimal hex-to-`Color` parser for the demo color chip. Not a shared
/// utility — `forms::color_picker` (which callers with real color-editing
/// UI should use instead) has its own private copy for the same reason.
fn parse_hex(hex: &str) -> Color {
    let hex = hex.trim_start_matches('#');
    if hex.len() != 6 {
        return Color::WHITE;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).unwrap_or(255);
    let g = u8::from_str_radix(&hex[2..4], 16).unwrap_or(255);
    let b = u8::from_str_radix(&hex[4..6], 16).unwrap_or(255);
    Color::from_rgb8(r, g, b)
}

pub fn view<'a>(
    state: &'a KitchenSinkState,
    variant: u8,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    column![
        primitives::heading("Appearance", HeadingLevel::Display, theme),
        primitives::body_secondary(
            "A realistic composed settings page — the design system's visual QA gate.",
            theme,
        ),
        row_density_label(variant, theme),
        nav_preview_section(theme),
        stats_row(theme),
        settings_groups(state, variant, theme),
        key_value_block(theme),
        components::alert(
            IconName::Info,
            "Changes are saved automatically.",
            components::AlertVariant::Info,
            None::<Message>,
            theme,
        ),
        action_bar(theme),
        contrast_footer(theme),
    ]
    .spacing(theme.spacing().lg)
    .into()
}

/// Names the active row-density A/B — this page's own legend line.
fn row_density_label<'a>(variant: u8, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let label = match variant {
        2 => "Active --variant: 2 — roomy list rows (52px / 16px padding)",
        _ => "Active --variant: 1 — shipped default list rows (44px / 12px padding)",
    };
    primitives::caption(label, theme)
}

/// A compact sidebar preview so the page's own nav rows show up too, not
/// just its `list_row`/card content — "one page shows a real settings
/// screen".
fn nav_preview_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let nav_mock = column![
        components::nav_item(IconName::Palette, "Appearance", true, Message::Noop, theme),
        components::nav_item(IconName::Bell, "Notifications", false, Message::Noop, theme),
    ]
    .spacing(theme.spacing().xxs)
    .padding(theme.spacing().sm);

    let preview = container(components::recessed(nav_mock, theme))
        .width(Length::Fixed(220.0))
        .height(Length::Fixed(112.0));

    components::section(
        "Sidebar Preview",
        column![
            preview,
            primitives::caption(
                "nav_item(.., theme) — the shipped tinted-pill style.",
                theme
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn stats_row<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Overview",
        row![
            components::stat_card_with_icon(
                IconName::Palette,
                "THEME",
                if theme.is_dark() { "Dark" } else { "Light" },
                "Follows system",
                theme,
            ),
            components::stat_card_with_icon(
                IconName::Sliders,
                "ROUNDNESS",
                &format!("{:.1}x", theme.roundness()),
                "Corner scale",
                theme,
            ),
            components::stat_card_with_icon(
                IconName::CheckCircle,
                "CONTRAST",
                if theme.increase_contrast() {
                    "High"
                } else {
                    "Normal"
                },
                "Accessibility",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn settings_groups<'a>(
    state: &'a KitchenSinkState,
    variant: u8,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let color_hex = &state.color_presets[state.color_index % state.color_presets.len()];
    let chip_color = parse_hex(color_hex);
    let chip_size = theme.sizing().icon_large;

    let color_chip: Element<'a, Message> =
        iced_button(Space::new().width(chip_size).height(chip_size))
            .padding(0)
            .style(move |_theme: &iced::Theme, _status| iced_button::Style {
                background: Some(chip_color.into()),
                text_color: Color::TRANSPARENT,
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: (chip_size / 4.0).into(),
                },
                shadow: iced::Shadow::default(),
                snap: false,
            })
            .on_press(Message::KitchenSinkCycleColor)
            .into();

    let roundness_row = row![
        primitives::slider(
            0.0,
            1.5,
            state.roundness as f64,
            0.1,
            |v| Message::KitchenSinkRoundness(v as f32),
            theme,
        ),
        text(format!("{:.1}", state.roundness))
            .font(theme.fonts().small)
            .size(theme.typography().caption)
            .style(theme.text_style(theme.colors().text_secondary))
            .width(32.0),
    ]
    .spacing(theme.spacing().sm)
    .align_y(iced::Alignment::Center)
    .width(220.0);

    let font_picker = container(primitives::pick_list(
        state.font_options.as_slice(),
        Some(&state.font_selected),
        Message::KitchenSinkFontSelected,
        theme,
    ))
    .width(160.0);

    // Row-density A/B (see module docs): `--variant 2` is the roomy rows.
    let roomy = variant == 2;

    let font_row: Element<'a, Message> = if roomy {
        roomy_list_row(
            Some(IconName::TextAa),
            "Font",
            Some("UI typeface"),
            font_picker,
            theme,
        )
    } else {
        components::list_row(
            Some(IconName::TextAa),
            "Font",
            Some("UI typeface"),
            font_picker,
            theme,
        )
    };
    let roundness_row_el: Element<'a, Message> = if roomy {
        roomy_list_row(
            Some(IconName::Sliders),
            "Corner Roundness",
            Some("0.0 = square, 1.5 = roundest"),
            roundness_row,
            theme,
        )
    } else {
        components::list_row(
            Some(IconName::Sliders),
            "Corner Roundness",
            Some("0.0 = square, 1.5 = roundest"),
            roundness_row,
            theme,
        )
    };
    let color_row: Element<'a, Message> = if roomy {
        roomy_list_row(
            Some(IconName::Palette),
            "Accent Color",
            Some(color_hex.as_str()),
            color_chip,
            theme,
        )
    } else {
        components::list_row(
            Some(IconName::Palette),
            "Accent Color",
            Some(color_hex.as_str()),
            color_chip,
            theme,
        )
    };

    let rows = vec![
        primitives::toggle(
            "Notifications",
            Some("Show desktop notifications"),
            state.notifications_enabled,
            Message::KitchenSinkToggle,
            theme,
        ),
        font_row,
        roundness_row_el,
        color_row,
    ];

    components::section(
        "General",
        column![
            components::group_header("Preferences", theme),
            components::grouped_list(rows, theme),
        ]
        .spacing(theme.spacing().xs),
        theme,
    )
}

/// Showcase-only A/B duplicate of `list_row` with
/// "roomy" metrics (52px min height / 16px padding vs the default 44/12) —
/// variant 2 on this page. Intentionally not a parameter on the production
/// `list_row`: an alternative still being compared is demoed by
/// duplicating it in the showcase rather than by growing the
/// component's public surface before the roomier metric is actually chosen.
fn roomy_list_row<'a, Message: 'a>(
    leading: Option<IconName>,
    title: &str,
    description: Option<&str>,
    trailing: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let mut content = row![]
        .spacing(theme.spacing().md)
        .align_y(iced::Alignment::Center);

    if let Some(icon_name) = leading {
        content = content.push(
            icon_text(icon_name, theme.sizing().icon_medium)
                .style(theme.text_style(theme.colors().text_secondary)),
        );
    }

    let mut label_col = column![text(title.to_string())
        .font(theme.fonts().text)
        .size(theme.typography().body)
        .style(theme.text_style(theme.colors().text_primary))];
    if let Some(desc) = description {
        label_col = label_col.push(
            text(desc.to_string())
                .font(theme.fonts().small)
                .size(theme.typography().caption)
                .style(theme.text_style(theme.colors().text_tertiary)),
        );
    }

    content = content.push(label_col.spacing(theme.spacing().xxs).width(Length::Fill));
    content = content.push(trailing.into());

    container(content)
        .padding(theme.spacing().md)
        .width(Length::Fill)
        .into()
}

fn key_value_block<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Details",
        column![
            components::key_value_mono(
                "Config path",
                "~/.config/hyprnux-shell/config.json",
                theme,
            ),
            components::key_value("Last applied", "2 minutes ago", theme),
        ]
        .spacing(theme.spacing().xs),
        theme,
    )
}

fn action_bar<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let bar = components::surfaces::raised(
        row![
            primitives::button("Cancel", ButtonVariant::Ghost, Message::Noop, theme),
            primitives::button("Save Changes", ButtonVariant::Primary, Message::Noop, theme),
        ]
        .spacing(theme.spacing().sm),
        theme.radii_for(SurfaceLevel::Thin),
        theme,
    );

    row![Space::new().width(Length::Fill), bar].into()
}

/// Live contrast readout: the worst `audit_theme()` ratio per text role for
/// the current theme, PASS/FAIL colored — this page's ongoing visual QA
/// contract (see module docs).
fn contrast_footer<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let entries = contrast::audit_theme(theme);

    let mut worst: Vec<(&'static str, f32, bool)> = Vec::new();
    for entry in &entries {
        match worst.iter_mut().find(|(role, _, _)| *role == entry.role) {
            Some(existing) => {
                if entry.ratio < existing.1 {
                    existing.1 = entry.ratio;
                    existing.2 = entry.pass;
                } else if !entry.pass {
                    existing.2 = false;
                }
            }
            None => worst.push((entry.role, entry.ratio, entry.pass)),
        }
    }

    let mut footer_row = row![text("Contrast:")
        .font(theme.fonts().small)
        .size(theme.typography().label)
        .style(theme.text_style(theme.colors().text_tertiary))]
    .spacing(theme.spacing().md)
    .align_y(iced::Alignment::Center);

    for (role, ratio, pass) in &worst {
        let color = if *pass {
            theme.colors().success
        } else {
            theme.colors().danger
        };
        footer_row = footer_row.push(
            row![
                text(*role)
                    .font(theme.fonts().mono)
                    .size(theme.typography().label)
                    .style(theme.text_style(theme.colors().text_secondary)),
                text(format!("{ratio:.1}:1"))
                    .font(theme.fonts().small)
                    .size(theme.typography().label)
                    .style(theme.text_style(color)),
            ]
            .spacing(theme.spacing().xxs),
        );
    }

    container(footer_row).padding(theme.spacing().sm).into()
}
