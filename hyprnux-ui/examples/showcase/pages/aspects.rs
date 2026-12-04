//! "Aspects" page: the glass looks model (`hyprnux_ui::glass::looks`). Over one busy backdrop,
//! one sample per slot, each drawn with the in-app glass shader from the look its slot resolves
//! to (`glass::resolve_look` then `GlassPreset::from_material`):
//!
//! - slot `apps`: a window-like panel;
//! - slot `shell`: a bar strip and a notification card;
//! - slot `small`: a dialog card with two glass buttons;
//!
//! plus a menu drawn with the fixed menu material (`glass::menu_material`), which no slot
//! changes.
//!
//! `--variant N` picks the look set `LOOK_SETS[N]`, a `"glass"` section in the looks shape read
//! with `LooksConfig::from_json`. Variant 0 is the built-in looks; a number with no entry shows
//! variant 0. Candidate look sets for later variants go in `LOOK_SETS`.

use iced::widget::{column, container, row, text, Space, Stack};
use iced::{Alignment, Background, Border, Color, Element, Length};

use hyprnux_ui::components;
use hyprnux_ui::glass::{self, FlatMaterial, LooksConfig, Slot};
use hyprnux_ui::primitives;
use hyprnux_ui::theme::HyprnuxTheme;
use hyprnux_ui::GlassPreset;

use crate::Message;

/// One candidate set of looks for this page.
struct LookSet {
    /// Named in the page's caption.
    name: &'static str,
    /// A `"glass"` section in the looks shape (`slots`, `apps`, `layers`, `looks`).
    glass: &'static str,
}

/// Candidate look sets, indexed by `--variant`. Variant 0 is the built-in looks; candidates
/// for an A/B go after it, each a `"glass"` section such as
/// `{"slots": {"shell": "x"}, "looks": {"x": {"inherits": "hyprnux-shell", ...}}}`.
const LOOK_SETS: &[LookSet] = &[LookSet {
    name: "built-in looks",
    glass: "{}",
}];

const BAND_HEIGHT: f32 = 230.0;
const WINDOW_SIZE: (f32, f32) = (220.0, 170.0);
const BAR_SIZE: (f32, f32) = (220.0, 30.0);
const NOTIFICATION_SIZE: (f32, f32) = (220.0, 74.0);
const DIALOG_SIZE: (f32, f32) = (210.0, 130.0);
const BUTTON_SIZE: (f32, f32) = (78.0, 28.0);
const MENU_SIZE: (f32, f32) = (150.0, 104.0);

pub fn view<'a>(theme: &HyprnuxTheme, variant: u8) -> Element<'a, Message> {
    let index = usize::from(variant);
    let (shown, set) = LOOK_SETS
        .get(index)
        .map_or((0, &LOOK_SETS[0]), |set| (index, set));
    let value = serde_json::from_str(set.glass).unwrap_or(serde_json::Value::Null);
    let config = LooksConfig::from_json(&value);
    let dark = theme.is_dark();

    let preset = |slot: Slot, radius: f32| {
        glass_preset(
            &glass::resolve_look(&config, slot, None, None, dark),
            radius,
        )
    };
    let radii = theme.radii();
    let samples = row![
        window_sample(theme, preset(Slot::Apps, radii.large)),
        shell_sample(
            theme,
            preset(Slot::Shell, radii.pill),
            preset(Slot::Shell, radii.medium)
        ),
        dialog_sample(
            theme,
            preset(Slot::Small, radii.large),
            preset(Slot::Small, radii.pill)
        ),
        menu_sample(
            theme,
            glass_preset(&glass::menu_material(dark), radii.medium)
        ),
    ]
    .spacing(theme.spacing().md)
    .align_y(Alignment::Center);

    let band: Element<'a, Message> = Stack::new()
        .push(busy_backdrop(theme))
        .push(
            container(samples)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .height(Length::Fixed(BAND_HEIGHT))
        .into();

    let mut legend = column![primitives::caption(
        &format!("Look set: variant {shown}, {}", set.name),
        theme
    )]
    .spacing(2.0);
    for slot in Slot::ALL {
        let name = glass::resolve_look_name(&config, slot, None, None);
        let label = config
            .looks
            .get(&name)
            .and_then(|look| look.label.clone())
            .or_else(|| glass::builtin_look(&name).and_then(|look| look.label.clone()))
            .unwrap_or_default();
        legend = legend.push(primitives::caption(
            &format!("{slot}: look \"{name}\" {label}"),
            theme,
        ));
    }
    legend = legend.push(primitives::caption("menu: the fixed menu material", theme));

    components::section(
        "Aspects",
        column![
            primitives::body(
                "One look per slot, drawn with the in-app glass shader: apps (a window), \
                 shell (a bar and a notification), small (a dialog and its glass buttons), \
                 and the fixed menu beside them. Each comes from \
                 glass::resolve_look(&config, slot, app_id, namespace, dark), then \
                 GlassPreset::from_material; the menu from glass::menu_material(dark).",
                theme,
            ),
            band,
            legend,
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn glass_preset(material: &FlatMaterial, radius: f32) -> GlassPreset {
    GlassPreset::from_material(material).with_corner_radius(radius)
}

fn label<'a>(content: &str, color: Color, size: f32, theme: &HyprnuxTheme) -> Element<'a, Message> {
    text(content.to_string())
        .font(theme.fonts().text)
        .size(size)
        .style(theme.text_style(color))
        .into()
}

/// A glass panel with a thin border stacked above it, as the toolkit's own menus and dialogs
/// draw theirs (a border under the shader would be erased by its edge antialiasing).
fn bordered_glass<'a>(
    theme: &HyprnuxTheme,
    content: impl Into<Element<'a, Message>>,
    (w, h): (f32, f32),
    preset: GlassPreset,
    key: &'static str,
) -> Element<'a, Message> {
    let (width, height) = (Length::Fixed(w), Length::Fixed(h));
    let radius = preset.corner_radius;
    let border_color = theme.colors().border_subtle;
    let border = container(Space::new().width(Length::Fill).height(Length::Fill))
        .width(width)
        .height(height)
        .style(move |_: &iced::Theme| container::Style {
            border: Border {
                color: border_color,
                width: 1.0,
                radius: radius.into(),
            },
            ..Default::default()
        });
    Stack::new()
        .push(primitives::app_glass_panel(
            content, width, height, preset, key,
        ))
        .push(border)
        .width(width)
        .height(height)
        .into()
}

/// Slot `apps`: a window with a title row and a few lines of content.
fn window_sample<'a>(theme: &HyprnuxTheme, preset: GlassPreset) -> Element<'a, Message> {
    let colors = theme.colors();
    let content = column![
        label("Window", colors.text_primary, 13.0, theme),
        label(
            "Slot apps: app windows.",
            colors.text_secondary,
            12.0,
            theme
        ),
        label(
            "Files, Settings, Terminal",
            colors.text_secondary,
            12.0,
            theme
        ),
    ]
    .spacing(theme.spacing().sm)
    .padding(theme.spacing().md)
    .width(Length::Fill)
    .height(Length::Fill);
    bordered_glass(theme, content, WINDOW_SIZE, preset, "aspects-apps-window")
}

/// Slot `shell`: a bar strip above a notification card.
fn shell_sample<'a>(
    theme: &HyprnuxTheme,
    bar: GlassPreset,
    card: GlassPreset,
) -> Element<'a, Message> {
    let colors = theme.colors();
    let bar_content = row![
        label("Bar", colors.text_primary, 12.0, theme),
        Space::new().width(Length::Fill),
        label("12:00", colors.text_primary, 12.0, theme),
    ]
    .padding([0.0, theme.spacing().sm])
    .align_y(Alignment::Center)
    .width(Length::Fill);
    let card_content = column![
        label("Notification", colors.text_primary, 13.0, theme),
        label(
            "Slot shell: bar, pop-outs, OSD.",
            colors.text_secondary,
            12.0,
            theme
        ),
    ]
    .spacing(theme.spacing().xs)
    .padding(theme.spacing().sm)
    .width(Length::Fill)
    .height(Length::Fill);
    column![
        bordered_glass(theme, bar_content, BAR_SIZE, bar, "aspects-shell-bar"),
        bordered_glass(
            theme,
            card_content,
            NOTIFICATION_SIZE,
            card,
            "aspects-shell-notification"
        ),
    ]
    .spacing(theme.spacing().md)
    .into()
}

/// Slot `small`: a dialog card with two glass buttons, both from the same look.
fn dialog_sample<'a>(
    theme: &HyprnuxTheme,
    card: GlassPreset,
    button: GlassPreset,
) -> Element<'a, Message> {
    let colors = theme.colors();
    let glass_button = |text: &str, key: &'static str| {
        let (w, h) = BUTTON_SIZE;
        primitives::app_glass_panel(
            label(text, colors.text_primary, 12.0, theme),
            Length::Fixed(w),
            Length::Fixed(h),
            button,
            key,
        )
    };
    let content = column![
        label("Dialog", colors.text_primary, 13.0, theme),
        label(
            "Slot small: dialogs, buttons.",
            colors.text_secondary,
            12.0,
            theme
        ),
        row![
            glass_button("Cancel", "aspects-small-cancel"),
            glass_button("OK", "aspects-small-ok"),
        ]
        .spacing(theme.spacing().xs),
    ]
    .spacing(theme.spacing().sm)
    .padding(theme.spacing().sm)
    .width(Length::Fill)
    .height(Length::Fill);
    bordered_glass(theme, content, DIALOG_SIZE, card, "aspects-small-dialog")
}

/// The fixed menu: three rows.
fn menu_sample<'a>(theme: &HyprnuxTheme, preset: GlassPreset) -> Element<'a, Message> {
    let color = theme.colors().text_primary;
    let content = column![
        label("Open", color, 12.0, theme),
        label("Rename", color, 12.0, theme),
        label("Move to trash", color, 12.0, theme),
    ]
    .spacing(theme.spacing().sm)
    .padding(theme.spacing().sm)
    .width(Length::Fill)
    .height(Length::Fill);
    bordered_glass(theme, content, MENU_SIZE, preset, "aspects-menu")
}

/// Bright stripes under a dark text card: straight edges and text make blur, refraction and
/// legibility easy to judge.
fn busy_backdrop<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let stripe_colors: [(u8, u8, u8); 8] = [
        (255, 64, 64),
        (255, 170, 40),
        (240, 220, 40),
        (60, 200, 110),
        (40, 190, 200),
        (50, 140, 255),
        (170, 80, 255),
        (240, 90, 180),
    ];
    let mut stripes = row![];
    for (r, g, b) in stripe_colors {
        let color = Color::from_rgb8(r, g, b);
        stripes = stripes.push(
            container(Space::new().width(Length::Fill).height(Length::Fill)).style(
                move |_: &iced::Theme| container::Style {
                    background: Some(Background::Color(color)),
                    ..Default::default()
                },
            ),
        );
    }
    let lines = column![
        text("Aa Bb Cc Dd Ee Ff Gg")
            .font(theme.fonts().text)
            .size(22.0)
            .color(Color::WHITE),
        text("Blur, refraction and legibility test lines under every sample.")
            .font(theme.fonts().text)
            .size(13.0)
            .color(Color::from_rgba(1.0, 1.0, 1.0, 0.85)),
    ]
    .spacing(6.0);
    let card = container(lines)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(16.0)
        .align_y(Alignment::Center)
        .style(|_: &iced::Theme| container::Style {
            background: Some(Background::Color(Color::from_rgb8(38, 46, 74))),
            ..Default::default()
        });
    column![
        container(stripes)
            .width(Length::Fill)
            .height(Length::FillPortion(3)),
        container(card)
            .width(Length::Fill)
            .height(Length::FillPortion(2)),
    ]
    .into()
}
