//! "Glass presets" page — renders, for the resolved looks (`theme.glass(role)`), a menu panel, a
//! dialog panel, an item pill and a scrim band over the same busy, colorful
//! backdrop `pages::liquid_glass` uses for exactly this reason (straight
//! edges/text make refraction, blur and legibility obvious), plus a list of
//! every built-in look's label and description
//! (`hyprnux_ui::glass::builtin_look_names`/`builtin_look`).
//!
//! The swatches do not all go through
//! `primitives::glass_panel`/`components::glass_item`: whenever a
//! compositor host is connected, that upgrades to a `wl_subsurface`
//! hyprglass itself draws, ignoring `GlassPreset` entirely (hyprglass's own
//! global `subsurfaces:preset`, always a capsule at `radius -1`), so every
//! role would render as the same capsule instead of its real material. The
//! real UI never lets menu/dialog/scrim take
//! that path (`components::menu_button::menu_panel_surface`,
//! `components::feedback::dialog_panel_glass`/`modal_overlay` all draw
//! `BackdropGlassProgram` directly — see their own docs), so this page
//! matches: `menu`/`dialog`/`scrim` swatches draw through
//! `primitives::app_glass_panel` (the public primitive factored out of that
//! same construction), shaped like the real thing (a 3-row menu panel, a
//! titled dialog with one message line and two buttons, a full-width veil
//! band) — only `item` goes through `glass_panel`, labeled "item
//! (compositor when available)" since that role is the one real thing in
//! this crate that *does* take the compositor upgrade.
//!
//! `--glass-preset-all` (see `cli::CliArgs`) swaps the first section for a
//! bench sheet: the same four swatches, once per built-in look in the
//! `small` slot, resolved directly (`hyprnux_ui::glass::resolve_look`,
//! `menu_material` and `veil_material`, then `GlassPreset::from_material`)
//! rather than through `theme.glass` — a bench compares the *built-in*
//! looks themselves, not whatever per-app/custom-background overrides
//! this session's `theme` happens to carry. Each look's row is sized to
//! stay legible (menu/dialog panels tall enough to read their rows/copy);
//! the full bench sheet targets a 1280x1080 window but, like every other
//! page, scrolls past that.

use iced::widget::{button as iced_button, column, container, row, text, Space, Stack};
use iced::{Alignment, Background, Border, Color, Element, Length};

use hyprnux_ui::components;
use hyprnux_ui::glass::{self, LooksConfig, Slot};
use hyprnux_ui::primitives;
use hyprnux_ui::theme::{HyprnuxTheme, Role, SurfaceLevel};
use hyprnux_ui::GlassPreset;

use crate::Message;

pub fn view<'a>(theme: &HyprnuxTheme, show_all: bool) -> Element<'a, Message> {
    let first_section = if show_all {
        bench_all_builtins_section(theme)
    } else {
        resolved_preset_section(theme)
    };

    column![first_section, builtin_looks_list_section(theme)]
        .spacing(theme.spacing().lg)
        .into()
}

// ============================================================================
// Resolved preset — the four roles this batch wires (`theme.glass(role)`)
// over one shared busy backdrop.
// ============================================================================

fn resolved_preset_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let looks = theme.glass_looks();
    let app_id = (!theme.app_id().is_empty()).then_some(theme.app_id());
    let small = glass::resolve_look_name(looks, glass::Slot::Small, None, None);
    let subtitle = match app_id {
        Some(app_id) => format!(
            "Looks: window \"{}\" (app id \"{app_id}\"), small \"{small}\"",
            glass::resolve_look_name(looks, glass::Slot::Apps, Some(app_id), None),
        ),
        None => format!(
            "Looks: window \"{}\", small \"{small}\"",
            glass::resolve_look_name(looks, glass::Slot::Apps, None, None),
        ),
    };

    let band = swatch_band(
        theme,
        [
            theme.glass(Role::Item),
            theme.glass(Role::Menu),
            theme.glass(Role::Dialog),
            theme.glass(Role::Scrim),
        ],
        [
            "glass-presets-resolved-item",
            "glass-presets-resolved-menu",
            "glass-presets-resolved-dialog",
            "glass-presets-resolved-scrim",
        ],
    );

    components::section(
        "Glass presets — resolved",
        column![
            primitives::body(
                "theme.glass(role) for the four roles this batch wires up, each shaped like \
                 the real UI element it stands in for: an item pill (still real compositor \
                 glass when available), a 3-row menu panel, a titled dialog with two buttons, \
                 and a full-width scrim band — all over identical busy content. Item, dialog \
                 and scrim draw the small slot's look, the menu its fixed material. Pass \
                 --glass-preset <look> to put another look in every slot.",
                theme,
            ),
            primitives::caption(&subtitle, theme),
            band,
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

// ============================================================================
// `--glass-preset-all` bench sheet — every built-in look in the `small` slot,
// resolved directly (bypassing `theme`'s own app-id/custom-background
// overrides — see this module's doc), stacked one row per look.
// ============================================================================

/// Static `label`s for the bench sheet's swatches — `glass_panel`/
/// `app_glass_panel` take a `&'static str` label (it names the surface in
/// logs; each widget instance keys its own textures), and `builtin_look_names()` only gives back
/// the look *names*, not one key per swatch slot — four slots per look, positionally
/// matched below. Sized with headroom past the ten built-in looks; a look past the last row
/// would simply stop appearing on the bench sheet until this grows, not panic or alias keys.
const BENCH_SWATCH_KEYS: [[&str; 4]; 12] = [
    [
        "gp-bench-0-item",
        "gp-bench-0-menu",
        "gp-bench-0-dialog",
        "gp-bench-0-scrim",
    ],
    [
        "gp-bench-1-item",
        "gp-bench-1-menu",
        "gp-bench-1-dialog",
        "gp-bench-1-scrim",
    ],
    [
        "gp-bench-2-item",
        "gp-bench-2-menu",
        "gp-bench-2-dialog",
        "gp-bench-2-scrim",
    ],
    [
        "gp-bench-3-item",
        "gp-bench-3-menu",
        "gp-bench-3-dialog",
        "gp-bench-3-scrim",
    ],
    [
        "gp-bench-4-item",
        "gp-bench-4-menu",
        "gp-bench-4-dialog",
        "gp-bench-4-scrim",
    ],
    [
        "gp-bench-5-item",
        "gp-bench-5-menu",
        "gp-bench-5-dialog",
        "gp-bench-5-scrim",
    ],
    [
        "gp-bench-6-item",
        "gp-bench-6-menu",
        "gp-bench-6-dialog",
        "gp-bench-6-scrim",
    ],
    [
        "gp-bench-7-item",
        "gp-bench-7-menu",
        "gp-bench-7-dialog",
        "gp-bench-7-scrim",
    ],
    [
        "gp-bench-8-item",
        "gp-bench-8-menu",
        "gp-bench-8-dialog",
        "gp-bench-8-scrim",
    ],
    [
        "gp-bench-9-item",
        "gp-bench-9-menu",
        "gp-bench-9-dialog",
        "gp-bench-9-scrim",
    ],
    [
        "gp-bench-10-item",
        "gp-bench-10-menu",
        "gp-bench-10-dialog",
        "gp-bench-10-scrim",
    ],
    [
        "gp-bench-11-item",
        "gp-bench-11-menu",
        "gp-bench-11-dialog",
        "gp-bench-11-scrim",
    ],
];

fn bench_all_builtins_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let dark = theme.is_dark();
    let mut rows = column![].spacing(theme.spacing().md);

    for (i, name) in glass::builtin_look_names().into_iter().enumerate() {
        let Some(keys) = BENCH_SWATCH_KEYS.get(i) else {
            break;
        };
        let looks = LooksConfig {
            slots: [(Slot::Small, name.to_string())].into_iter().collect(),
            ..LooksConfig::default()
        };
        let small = glass::resolve_look(&looks, Slot::Small, None, None, dark);
        let presets = [
            GlassPreset::from_material(&small),
            GlassPreset::from_material(&glass::menu_material(dark)),
            GlassPreset::from_material(&small),
            GlassPreset::from_material(&glass::veil_material(small)),
        ];

        rows = rows.push(
            column![
                primitives::caption(&format!("\"{name}\""), theme),
                swatch_band(theme, presets, *keys),
            ]
            .spacing(theme.spacing().xxs),
        );
    }

    components::section(
        "Built-in looks — bench sheet (--glass-preset-all)",
        column![
            primitives::body(
                "Every built-in look in the small slot, resolved directly (not through this \
                 session's own app-id/custom-background overrides), for a side-by-side A/B \
                 capture. Item and dialog draw the look, the menu its fixed material, the \
                 scrim the look's veil. Targets a 1280x1080 window; scrolls past that if \
                 needed.",
                theme,
            ),
            rows,
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

// ============================================================================
// Shared swatch band — a small panel row (item pill / menu panel / dialog
// panel, all over one busy backdrop) plus a full-width scrim band beneath
// it, each shaped like the real UI element it stands in for.
// ============================================================================

/// Panel row height — tall enough for the tallest panel (the dialog, see
/// `DIALOG_SIZE`) plus its caption, centered with breathing room on both
/// sides.
const PANEL_ROW_HEIGHT: f32 = 190.0;
/// Scrim band height — a thin veil strip, not a full mock window (the real
/// `modal_overlay` scrim is `Length::Fill`; this page only needs to show its
/// material, not reproduce a whole modal).
const SCRIM_ROW_HEIGHT: f32 = 64.0;

const ITEM_SIZE: (f32, f32) = (84.0, 36.0);
const MENU_SIZE: (f32, f32) = (170.0, 108.0);
const DIALOG_SIZE: (f32, f32) = (220.0, 132.0);

/// `presets`/`labels` are positional: `[item, menu, dialog, scrim]`.
fn swatch_band<'a>(
    theme: &HyprnuxTheme,
    presets: [GlassPreset; 4],
    labels: [&'static str; 4],
) -> Element<'a, Message> {
    let [item_preset, menu_preset, dialog_preset, scrim_preset] = presets;
    let [item_key, menu_key, dialog_key, scrim_key] = labels;

    let panels = row![
        item_swatch(theme, item_preset, item_key),
        menu_swatch(theme, menu_preset, menu_key),
        dialog_swatch(theme, dialog_preset, dialog_key),
    ]
    .spacing(theme.spacing().lg)
    .align_y(Alignment::Start);

    let panels_centered = container(panels)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center);

    let panel_row: Element<'a, Message> = Stack::new()
        .push(busy_backdrop(theme))
        .push(panels_centered)
        .width(Length::Fill)
        .height(Length::Fixed(PANEL_ROW_HEIGHT))
        .into();

    column![panel_row, scrim_swatch(theme, scrim_preset, scrim_key)]
        .spacing(theme.spacing().sm)
        .into()
}

/// A short caption under a swatch, matching this bench's row-label
/// convention (`primitives::caption`, centered under the element it names).
fn captioned<'a>(
    swatch: Element<'a, Message>,
    caption: &str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    column![swatch, primitives::caption(caption, theme)]
        .spacing(theme.spacing().xxs)
        .align_x(Alignment::Center)
        .into()
}

fn label<'a>(content: &str, color: Color, theme: &HyprnuxTheme) -> Element<'a, Message> {
    text(content.to_string())
        .font(theme.fonts().text)
        .size(12.0)
        .style(theme.text_style(color))
        .into()
}

/// A theme-bordered outline stacked on top of a glass shader — the same
/// "border as a later `Stack` layer, never a `container` style wrapping the
/// shader" idiom `components::menu_button::menu_panel_surface`/
/// `components::feedback::dialog_panel_glass` use (see
/// `primitives::app_glass_panel`'s doc): a border painted *before* the
/// shader's own edge antialiasing would mostly be erased by it. Built from
/// plain `iced`/theme public APIs rather than reusing those two functions'
/// own border helper directly — that helper is crate-private, and this page
/// (an external example crate) only has this crate's public surface to work
/// with, exactly the gap `app_glass_panel` itself was added to close for
/// the *shader* half of the same construction.
fn glass_edge<'a>(
    theme: &HyprnuxTheme,
    width: Length,
    height: Length,
    radius: f32,
) -> Element<'a, Message> {
    let border_color = theme.colors().border_subtle;
    container(Space::new().width(Length::Fill).height(Length::Fill))
        .width(width)
        .height(height)
        .style(move |_theme: &iced::Theme| container::Style {
            border: Border {
                color: border_color,
                width: 1.0,
                radius: radius.into(),
            },
            ..Default::default()
        })
        .into()
}

/// `item` role — still the one swatch that goes through `glass_panel`
/// (real compositor glass when a host is connected, this same shader as its
/// fallback), unlike `menu`/`dialog`/`scrim` below.
fn item_swatch<'a>(
    theme: &HyprnuxTheme,
    preset: GlassPreset,
    key: &'static str,
) -> Element<'a, Message> {
    let (width, height) = ITEM_SIZE;
    let pill = primitives::glass_pill(
        label("Item", theme.colors().text_primary, theme),
        width,
        height,
        preset,
        key,
    );
    captioned(pill, "item (compositor when available)", theme)
}

/// `menu` role — a small 3-row panel, the shape
/// `components::menu_button::menu_panel_surface` actually draws (a fixed-
/// width column of rows), through `app_glass_panel` — never `glass_panel`'s
/// compositor upgrade, matching the real component exactly.
fn menu_swatch<'a>(
    theme: &HyprnuxTheme,
    preset: GlassPreset,
    key: &'static str,
) -> Element<'a, Message> {
    let (w, h) = MENU_SIZE;
    let radius = theme.radii().medium;
    let width = Length::Fixed(w);
    let height = Length::Fixed(h);

    let rows = column![
        label("Row one", theme.colors().text_primary, theme),
        label("Row two", theme.colors().text_primary, theme),
        label("Row three", theme.colors().text_primary, theme),
    ]
    .spacing(theme.spacing().sm)
    .padding(theme.spacing().sm)
    .width(Length::Fill)
    .height(Length::Fill);

    let panel =
        primitives::app_glass_panel(rows, width, height, preset.with_corner_radius(radius), key);

    let stacked: Element<'a, Message> = Stack::new()
        .push(panel)
        .push(glass_edge(theme, width, height, radius))
        .width(width)
        .height(height)
        .into();

    captioned(stacked, "menu", theme)
}

/// `dialog` role — a titled panel with one message line and two footer
/// buttons, the shape `components::feedback::dialog_panel_glass` actually
/// draws, through `app_glass_panel` — never `glass_panel`'s compositor
/// upgrade.
fn dialog_swatch<'a>(
    theme: &HyprnuxTheme,
    preset: GlassPreset,
    key: &'static str,
) -> Element<'a, Message> {
    let (w, h) = DIALOG_SIZE;
    let radius = theme.radii_for(SurfaceLevel::Thick);
    let width = Length::Fixed(w);
    let height = Length::Fixed(h);

    let dialog_button = |label_text: &'static str| {
        iced_button(
            text(label_text)
                .font(theme.fonts().text)
                .size(12.0)
                .style(theme.text_style(theme.colors().text_primary)),
        )
        .padding([theme.spacing().xxs, theme.spacing().sm])
        .style(theme.button_style(primitives::ButtonVariant::Secondary))
        .on_press(Message::Noop)
    };

    let content = column![
        label("Dialog title", theme.colors().text_primary, theme),
        label(
            "One line of message copy.",
            theme.colors().text_secondary,
            theme,
        ),
        row![dialog_button("Cancel"), dialog_button("OK")].spacing(theme.spacing().xs),
    ]
    .spacing(theme.spacing().sm)
    .padding(theme.spacing().sm)
    .width(Length::Fill)
    .height(Length::Fill);

    let panel = primitives::app_glass_panel(
        content,
        width,
        height,
        preset.with_corner_radius(radius),
        key,
    );

    let stacked: Element<'a, Message> = Stack::new()
        .push(panel)
        .push(glass_edge(theme, width, height, radius))
        .width(width)
        .height(height)
        .into();

    captioned(stacked, "dialog", theme)
}

/// `scrim` role — a full-width veil band over the busy content, labeled,
/// the shape `components::feedback::modal_overlay`'s scrim actually draws
/// (`Length::Fill`, no border/edge — a scrim has no visible edge at all),
/// through `app_glass_panel` — never `glass_panel`'s compositor upgrade.
fn scrim_swatch<'a>(
    theme: &HyprnuxTheme,
    preset: GlassPreset,
    key: &'static str,
) -> Element<'a, Message> {
    let veil_label = container(label(
        "Scrim — full-width veil over busy content",
        Color::WHITE,
        theme,
    ))
    .width(Length::Fill)
    .height(Length::Fill)
    .align_x(Alignment::Center)
    .align_y(Alignment::Center);

    let veil = primitives::app_glass_panel(
        veil_label,
        Length::Fill,
        Length::Fixed(SCRIM_ROW_HEIGHT),
        preset,
        key,
    );

    let band: Element<'a, Message> = Stack::new()
        .push(busy_backdrop(theme))
        .push(veil)
        .width(Length::Fill)
        .height(Length::Fixed(SCRIM_ROW_HEIGHT))
        .into();

    column![primitives::caption("scrim", theme), band]
        .spacing(theme.spacing().xxs)
        .into()
}

/// Colour stripes (left) + a text card (right) — a smaller cousin of
/// `pages::liquid_glass`'s own backdrop (this page shows several swatches
/// per row rather than three, so it stays lower-detail to leave them room).
fn busy_backdrop<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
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
            container(Space::new().width(Length::Fill).height(Length::Fill)).style(
                move |_: &iced::Theme| container::Style {
                    background: Some(Background::Color(color)),
                    ..Default::default()
                },
            ),
        );
    }

    let text_card = container(
        column![
            text("Aa Bb Cc")
                .font(theme.fonts().text)
                .size(16.0)
                .color(Color::WHITE),
            text("Refraction & legibility test card")
                .font(theme.fonts().text)
                .size(11.0)
                .color(Color::from_rgba(1.0, 1.0, 1.0, 0.85)),
        ]
        .spacing(4.0),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .padding(10.0)
    .align_y(Alignment::Center)
    .style(|_: &iced::Theme| container::Style {
        background: Some(Background::Color(Color::from_rgb8(38, 46, 74))),
        ..Default::default()
    });

    row![
        container(stripes)
            .width(Length::FillPortion(1))
            .height(Length::Fill),
        container(text_card)
            .width(Length::FillPortion(1))
            .height(Length::Fill),
    ]
    .into()
}

// ============================================================================
// Built-in looks list — name, label and description.
// ============================================================================

fn builtin_looks_list_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let mut rows = column![].spacing(theme.spacing().md);

    for name in glass::builtin_look_names() {
        let Some(look) = glass::builtin_look(name) else {
            continue;
        };
        let title = look.label.as_deref().unwrap_or(name);
        let description = look.description.as_deref().unwrap_or_default();

        rows = rows.push(
            column![
                primitives::body(&format!("\"{name}\" — {title}"), theme),
                primitives::caption(description, theme),
            ]
            .spacing(4.0),
        );
    }

    components::section("Built-in looks", rows, theme)
}
