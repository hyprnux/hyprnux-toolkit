//! "Color Scheme" page (Material You palette consumption) — shows
//! the loaded palette's swatches (or a built-in sample when none is
//! loaded), a live demo row using the theme as `HyprnuxTheme::
//! resolve_colors` actually applied it, and a caption explaining
//! `colorScheme.source`/`.variant` plus where the palette file comes from.
//!
//! This page only *reads*
//! `theme.palette()`/`theme.color_scheme_source()` — it never computes a
//! palette itself (that's the separate `hyprnux-palette` binary's job).
//! `--palette-file <PATH>` (see `cli::CliArgs::palette_file`)
//! points the loader at one of this directory's sibling `fixtures/
//! palette-{orange,teal}.json` files and forces `colorScheme.source` to
//! `wallpaper` for the run, so this page can be screenshotted
//! deterministically without touching any real config/state file.

use std::collections::HashMap;
use std::path::Path;

use iced::widget::{column, container, row, Space};
use iced::{Alignment, Background, Border, Color, Element, Length};

use hyprnux_ui::appearance::palette::PalettePreviews;
use hyprnux_ui::appearance::{
    parse_hex_color, ColorSchemeSource, ColorSchemeVariant, PreviewSource,
};
use hyprnux_ui::appearance::{Palette, PaletteSource, SchemeRoles};
use hyprnux_ui::components;
use hyprnux_ui::components::VariantLabels;
use hyprnux_ui::primitives;
use hyprnux_ui::theme::{ButtonVariant, HyprnuxTheme};

use crate::Message;

/// A plausible, always-available seed — used whenever neither a
/// `--palette-file` fixture nor `--palette-wallpaper` was given.
const FALLBACK_SEED: &str = "#4d8feb";

/// Resolves [`PreviewSource`] when no `--palette-file` fixture was given:
/// `--palette-wallpaper <PATH>` if passed (QA, a real image to derive every
/// variant from), else [`FALLBACK_SEED`]. No machine-specific default path,
/// so the page behaves the same on every checkout.
pub fn default_preview_source(wallpaper: Option<&Path>) -> PreviewSource {
    match wallpaper {
        Some(path) => PreviewSource::Wallpaper(path.to_path_buf()),
        None => PreviewSource::Seed(
            parse_hex_color(FALLBACK_SEED).expect("FALLBACK_SEED is a valid literal"),
        ),
    }
}

/// Page-local state for the "Variant preview" section —
/// `components::palette_variant_grid`'s own data plus which tile is
/// currently selected. Selecting a tile only ever updates this struct (see
/// `Message::PaletteVariantSelected`) — it never writes
/// `colorScheme.variant`, matching that component's own doc.
#[derive(Debug, Clone)]
pub struct ColorSchemeState {
    /// `None` until `Message::PalettePreviewsLoaded` first arrives (or
    /// whenever it carries `None` itself — the `hyprnux-palette` binary
    /// wasn't found/didn't run/its output didn't parse). [`Self::loading`]
    /// is what distinguishes "still waiting" from "tried and failed" while
    /// this stays `None` either way.
    pub previews: Option<PalettePreviews>,
    /// `true` until the very first `Message::PalettePreviewsLoaded`
    /// arrives, regardless of whether it carried `Some`/`None` — see
    /// [`Self::previews`]'s doc.
    pub loading: bool,
    /// `--palette-variant <name>`'s starting value, else
    /// [`ColorSchemeVariant::default`] (`TonalSpot`) — updated by
    /// `Message::PaletteVariantSelected` whenever a tile is picked.
    pub selected: ColorSchemeVariant,
}

impl ColorSchemeState {
    pub fn new(selected: ColorSchemeVariant) -> Self {
        Self {
            previews: None,
            loading: true,
            selected,
        }
    }
}

/// The six roles this page's swatch grid shows, per mode.
/// `primary`/`onPrimary`/`primaryContainer`/`onPrimaryContainer` are
/// [`SchemeRoles`]'s typed fields; `surface`/`outline` come from
/// [`SchemeRoles::other`] (present on every real `hyprnux-palette` output;
/// this page's own sample/fixtures carry them too, see [`sample_palette`]),
/// falling back to a neutral placeholder swatch when absent rather than
/// panicking or skipping the row.
const GRID_ROLES: [&str; 6] = [
    "primary",
    "onPrimary",
    "primaryContainer",
    "onPrimaryContainer",
    "surface",
    "outline",
];

pub fn view<'a>(theme: &'a HyprnuxTheme, state: &ColorSchemeState) -> Element<'a, Message> {
    let loaded = theme.palette();
    let is_sample = loaded.is_none();
    let sample; // owned storage for the `None` branch, kept alive for `palette`'s borrow below
    let palette: &Palette = match loaded {
        Some(p) => p,
        None => {
            sample = sample_palette();
            &sample
        }
    };

    column![
        caption_section(theme, palette, is_sample),
        swatches_section(theme, palette),
        demo_section(theme),
        variant_grid_section(theme, state),
    ]
    .spacing(theme.spacing().lg)
    .into()
}

// ============================================================================
// Variant preview grid — every Material You variant, side by side,
// so `colorScheme.variant` can be picked by eye. Purely page-local: selecting
// a tile only updates `ColorSchemeState::selected`, never `theme`/any config.
// ============================================================================

fn variant_grid_section<'a>(
    theme: &'a HyprnuxTheme,
    state: &ColorSchemeState,
) -> Element<'a, Message> {
    let labels = VariantLabels::english();

    let grid = match &state.previews {
        Some(previews) => components::palette_variant_grid(
            previews,
            state.selected,
            theme.is_dark(),
            &labels,
            Message::PaletteVariantSelected,
            theme,
        ),
        None => components::palette_variant_grid_placeholder(&labels, theme),
    };

    let caption_text = match (&state.previews, state.loading) {
        (Some(_), _) => format!("selected: {}", variant_name(state.selected)),
        (None, true) => "loading previews…".to_string(),
        (None, false) => {
            "previews unavailable — hyprnux-palette binary not found or failed to run".to_string()
        }
    };

    components::section(
        "Variant preview",
        column![
            primitives::body(
                "Pick a variant by eye. This only updates this page's own demo state — it \
                 never writes colorScheme.variant.",
                theme,
            ),
            grid,
            primitives::caption(&caption_text, theme),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

// ============================================================================
// Caption — source/variant/where-it-comes-from.
// ============================================================================

fn caption_section<'a>(
    theme: &HyprnuxTheme,
    palette: &Palette,
    is_sample: bool,
) -> Element<'a, Message> {
    let source_label = match theme.color_scheme_source() {
        ColorSchemeSource::Accent => "accent",
        ColorSchemeSource::Wallpaper => "wallpaper",
    };
    let variant_label = variant_name(palette.variant);
    let palette_origin = if is_sample {
        "no palette.json loaded — showing a built-in sample palette instead".to_string()
    } else {
        match palette.source {
            PaletteSource::Wallpaper => format!(
                "loaded palette.json, derived from {}",
                palette
                    .image
                    .as_deref()
                    .unwrap_or("(no image path recorded)")
            ),
            PaletteSource::Seed => {
                "loaded palette.json, derived from a picked seed color".to_string()
            }
        }
    };

    components::section(
        "Color Scheme",
        column![
            primitives::body(
                "`hyprnux-ui` never computes a Material You palette itself — a separate \
                 binary, `hyprnux-palette`, derives one from the wallpaper (or a picked seed \
                 color) and writes it to palette.json; this crate only reads it. \
                 `colorScheme.source` picks whether the theme follows it at all \
                 (`\"accent\"`, the default, ignores any loaded palette entirely).",
                theme,
            ),
            primitives::caption(
                &format!("colorScheme.source: \"{source_label}\" · variant: \"{variant_label}\""),
                theme,
            ),
            primitives::caption(&palette_origin, theme),
        ]
        .spacing(theme.spacing().xs),
        theme,
    )
}

fn variant_name(variant: ColorSchemeVariant) -> &'static str {
    match variant {
        ColorSchemeVariant::TonalSpot => "tonalSpot",
        ColorSchemeVariant::Vibrant => "vibrant",
        ColorSchemeVariant::Expressive => "expressive",
        ColorSchemeVariant::Fidelity => "fidelity",
        ColorSchemeVariant::Content => "content",
        ColorSchemeVariant::FruitSalad => "fruitSalad",
        ColorSchemeVariant::Rainbow => "rainbow",
        ColorSchemeVariant::Neutral => "neutral",
        ColorSchemeVariant::Monochrome => "monochrome",
    }
}

// ============================================================================
// Swatch grid — light/dark x the six `GRID_ROLES`.
// ============================================================================

fn swatches_section<'a>(theme: &HyprnuxTheme, palette: &Palette) -> Element<'a, Message> {
    let light_row = mode_row(theme, "Light", &palette.light);
    let dark_row = mode_row(theme, "Dark", &palette.dark);

    components::section(
        "Palette roles",
        column![light_row, dark_row].spacing(theme.spacing().md),
        theme,
    )
}

fn mode_row<'a>(
    theme: &HyprnuxTheme,
    mode_label: &str,
    roles: &SchemeRoles,
) -> Element<'a, Message> {
    let mut swatches = row![].spacing(theme.spacing().sm);
    for role in GRID_ROLES {
        let color = role_color(roles, role);
        swatches = swatches.push(role_swatch(theme, role, color));
    }

    column![primitives::caption(mode_label, theme), swatches]
        .spacing(theme.spacing().xxs)
        .into()
}

/// `role`'s color: the four typed [`SchemeRoles`] fields directly, anything
/// else looked up in [`SchemeRoles::other`] — `None` (the role is absent
/// from this file/fixture) renders as a neutral placeholder rather than
/// panicking or skipping the swatch, since a hand-edited or partial file
/// may not carry every role.
fn role_color(roles: &SchemeRoles, role: &str) -> Option<Color> {
    match role {
        "primary" => Some(roles.primary),
        "onPrimary" => Some(roles.on_primary),
        "primaryContainer" => Some(roles.primary_container),
        "onPrimaryContainer" => Some(roles.on_primary_container),
        other => roles.other.get(other).copied(),
    }
}

const SWATCH_SIZE: f32 = 72.0;

fn role_swatch<'a>(theme: &HyprnuxTheme, role: &str, color: Option<Color>) -> Element<'a, Message> {
    let (fill, hex_label) = match color {
        Some(c) => (c, hyprnux_ui::appearance::format_hex_color(c)),
        None => (theme.colors().surface_overlay, "n/a".to_string()),
    };
    let border_color = theme.colors().border_subtle;
    let radius = theme.radii_for(hyprnux_ui::theme::SurfaceLevel::Regular);

    let swatch = container(Space::new().width(Length::Fill).height(Length::Fill))
        .width(Length::Fixed(SWATCH_SIZE))
        .height(Length::Fixed(SWATCH_SIZE))
        .style(move |_theme: &iced::Theme| container::Style {
            background: Some(Background::Color(fill)),
            border: Border {
                color: border_color,
                width: 1.0,
                radius: radius.into(),
            },
            ..Default::default()
        });

    column![
        swatch,
        primitives::caption(role, theme),
        primitives::caption(&hex_label, theme),
    ]
    .spacing(2.0)
    .align_x(Alignment::Center)
    .into()
}

// ============================================================================
// Demo row — primary button, toggle, text field, all reading `theme` as
// `apply_appearance`/`resolve_colors` last resolved it. Non-interactive
// (like `pages::glass_presets`' own swatches): this row exists to show the
// resolved accent/focus colors, not to hold real form state.
// ============================================================================

fn demo_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let demo_row = row![
        primitives::button(
            "Primary action",
            ButtonVariant::Primary,
            Message::Noop,
            theme
        ),
        primitives::toggle("Enabled", None, true, |_| Message::Noop, theme),
        primitives::text_field("Type here…", "", |_| Message::Noop, theme),
    ]
    .spacing(theme.spacing().lg)
    .align_y(Alignment::Center);

    // A dedicated swatch of `accent`/`accent_container`/`border_focus` next
    // to the interactive row — the tokens the palette drives, named so a
    // screenshot doesn't need the source to confirm which is which.
    let accent_swatches = row![
        named_color_swatch(theme, "accent", theme.colors().accent),
        named_color_swatch(theme, "accent_container", theme.colors().accent_container),
        named_color_swatch(theme, "border_focus", theme.colors().border_focus),
    ]
    .spacing(theme.spacing().sm);

    components::section(
        "Live demo",
        column![
            primitives::body(
                "A primary button, a toggle and a text field, rendered through the theme \
                 exactly as `apply_appearance` resolved it — `--focus-index` (see \
                 `CliArgs::focus_index`'s doc; this page's text field is local stop 3, after \
                 the button and the toggle) focuses the text field for a deterministic \
                 focus-ring screenshot.",
                theme,
            ),
            demo_row,
            accent_swatches,
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn named_color_swatch<'a>(theme: &HyprnuxTheme, name: &str, color: Color) -> Element<'a, Message> {
    let border_color = theme.colors().border_subtle;
    let radius = theme.radii_for(hyprnux_ui::theme::SurfaceLevel::Regular);
    let swatch = container(Space::new().width(Length::Fill).height(Length::Fill))
        .width(Length::Fixed(48.0))
        .height(Length::Fixed(48.0))
        .style(move |_theme: &iced::Theme| container::Style {
            background: Some(Background::Color(color)),
            border: Border {
                color: border_color,
                width: 1.0,
                radius: radius.into(),
            },
            ..Default::default()
        });

    column![swatch, primitives::caption(name, theme)]
        .spacing(2.0)
        .align_x(Alignment::Center)
        .into()
}

// ============================================================================
// Built-in sample palette — used when `theme.palette()` is `None` (no
// `palette.json` loaded), so this page always has something to render.
// Plausible M3-shaped values, not derived from any real algorithm.
// ============================================================================

fn sample_palette() -> Palette {
    let hex = |s: &str| parse_hex_color(s).expect("sample_palette literals are valid hex");

    let mut light_other = HashMap::new();
    light_other.insert("surface".to_string(), hex("#FFF8F4"));
    light_other.insert("outline".to_string(), hex("#857363"));

    let mut dark_other = HashMap::new();
    dark_other.insert("surface".to_string(), hex("#1A1310"));
    dark_other.insert("outline".to_string(), hex("#A08D7C"));

    Palette {
        light: SchemeRoles {
            primary: hex("#8B5000"),
            on_primary: hex("#FFFFFF"),
            primary_container: hex("#FFDCBB"),
            on_primary_container: hex("#2C1600"),
            other: light_other,
        },
        dark: SchemeRoles {
            primary: hex("#FFB870"),
            on_primary: hex("#4A2800"),
            primary_container: hex("#693C00"),
            on_primary_container: hex("#FFDCBB"),
            other: dark_other,
        },
        seed: hex("#8B5000"),
        variant: ColorSchemeVariant::TonalSpot,
        source: PaletteSource::Seed,
        image: None,
    }
}
