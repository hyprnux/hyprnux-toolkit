//! `palette_variant_grid` — a preview grid of the nine Material You
//! variants, so a settings page can let the user pick `colorScheme.variant`
//! by eye instead of from a bare dropdown of names. Reads
//! [`crate::appearance::palette::PalettePreviews`] (that module's own
//! `load_previews`, which shells out to `hyprnux-palette --all-variants`) —
//! this module has no opinion on how previews are computed or loaded, only
//! on drawing them.
//!
//! Three entry points, the `_disabled`/`_placeholder` sibling-function
//! convention this crate already uses elsewhere (`list_row`/
//! `list_row_disabled`, `RecessStyle`/`ChromeStyle`):
//! - [`palette_variant_grid`] — interactive: each tile is its own
//!   [`crate::components::focus::Focusable`] Tab stop, click or Enter/Space
//!   selects.
//! - [`palette_variant_grid_disabled`] — same layout and real preview
//!   colors, dimmed, no `Focusable` wrapper at all (so it's skipped by Tab
//!   traversal, like every other disabled control here).
//! - [`palette_variant_grid_placeholder`] — same geometry with neutral grey
//!   swatches instead of real preview colors, for while previews are still
//!   loading — so the layout doesn't jump once they arrive.
//!
//! **Layout.** A mapping onto [`tile_grid`], which owns the
//! reflow (3 columns at a reading-width page, fewer when narrower), the
//! tile frame, selection, hover and focus. This module only draws each
//! variant's swatch strip.

use iced::widget::{column, container, row, Space};
use iced::{Alignment, Background, Border, Color, Element, Length};

use crate::appearance::palette::PalettePreviews;
use crate::appearance::ColorSchemeVariant;
use crate::components::tile_grid::{tile_grid, tile_grid_disabled, GridTile, TileGridOptions};
use crate::theme::HyprnuxTheme;
use crate::tokens::palette_variant_grid as tokens;

/// Display names for the nine variants — caller-supplied so this crate never
/// hardcodes user-facing English (i18n is the caller's job, same convention
/// as `components::keycaps`' `KeyLabels`/`components::window_chrome`'s
/// `ChromeMenuLabels`).
#[derive(Debug, Clone)]
pub struct VariantLabels {
    pub tonal_spot: String,
    pub vibrant: String,
    pub expressive: String,
    pub fidelity: String,
    pub content: String,
    pub fruit_salad: String,
    pub rainbow: String,
    pub neutral: String,
    pub monochrome: String,
}

impl VariantLabels {
    /// English display names — the showcase's own labels; a real settings
    /// page supplies its own translated set instead.
    pub fn english() -> Self {
        Self {
            tonal_spot: "Tonal Spot".to_string(),
            vibrant: "Vibrant".to_string(),
            expressive: "Expressive".to_string(),
            fidelity: "Fidelity".to_string(),
            content: "Content".to_string(),
            fruit_salad: "Fruit Salad".to_string(),
            rainbow: "Rainbow".to_string(),
            neutral: "Neutral".to_string(),
            monochrome: "Monochrome".to_string(),
        }
    }

    fn get(&self, variant: ColorSchemeVariant) -> &str {
        match variant {
            ColorSchemeVariant::TonalSpot => &self.tonal_spot,
            ColorSchemeVariant::Vibrant => &self.vibrant,
            ColorSchemeVariant::Expressive => &self.expressive,
            ColorSchemeVariant::Fidelity => &self.fidelity,
            ColorSchemeVariant::Content => &self.content,
            ColorSchemeVariant::FruitSalad => &self.fruit_salad,
            ColorSchemeVariant::Rainbow => &self.rainbow,
            ColorSchemeVariant::Neutral => &self.neutral,
            ColorSchemeVariant::Monochrome => &self.monochrome,
        }
    }
}

/// The four swatch colors a tile shows for one variant/mode — primary (the
/// largest), secondary, tertiary, primaryContainer. `secondary`/`tertiary`
/// live in `SchemeRoles::other` (every real `hyprnux-palette` output
/// carries them; a hand-edited/partial fixture might not, hence the
/// fallbacks).
#[derive(Debug, Clone, Copy)]
struct TileColors {
    primary: Color,
    secondary: Color,
    tertiary: Color,
    primary_container: Color,
}

impl TileColors {
    fn from_roles(roles: &crate::appearance::palette::SchemeRoles) -> Self {
        Self {
            primary: roles.primary,
            secondary: roles
                .other
                .get("secondary")
                .copied()
                .unwrap_or(roles.primary),
            tertiary: roles
                .other
                .get("tertiary")
                .copied()
                .unwrap_or(roles.primary_container),
            primary_container: roles.primary_container,
        }
    }

    /// A flat neutral-grey placeholder — same tile geometry, no real
    /// preview data yet. Four visibly-distinct grey steps so the strip
    /// still reads as "primary (largest) + three smaller swatches" rather
    /// than a single flat block.
    fn placeholder() -> Self {
        Self {
            primary: tokens::PLACEHOLDER_PRIMARY,
            secondary: tokens::PLACEHOLDER_SECONDARY,
            tertiary: tokens::PLACEHOLDER_TERTIARY,
            primary_container: tokens::PLACEHOLDER_CONTAINER,
        }
    }

    fn dimmed(self) -> Self {
        let dim = |c: Color| Color { a: c.a * 0.45, ..c };
        Self {
            primary: dim(self.primary),
            secondary: dim(self.secondary),
            tertiary: dim(self.tertiary),
            primary_container: dim(self.primary_container),
        }
    }
}

/// What a swatch strip needs from the theme, captured as `Copy` values so
/// the preview builder never borrows `theme`.
#[derive(Debug, Clone, Copy)]
struct SwatchTokens {
    radius: f32,
    spacing_xxs: f32,
    spacing_xs: f32,
}

impl SwatchTokens {
    fn capture(theme: &HyprnuxTheme) -> Self {
        Self {
            radius: theme.radii().small,
            spacing_xxs: theme.spacing().xxs,
            spacing_xs: theme.spacing().xs,
        }
    }
}

/// The swatch strip as a [`tile_grid`] preview: dimmed when the grid is.
fn preview<'a, Message: 'a>(
    tokens: SwatchTokens,
) -> impl Fn(&(ColorSchemeVariant, TileColors), bool) -> Element<'a, Message> {
    move |(_, colors), dimmed| swatch_strip(if dimmed { colors.dimmed() } else { *colors }, tokens)
}

/// One tile per variant in `previews`, the `dark` or light scheme's colors.
fn tiles(
    previews: &PalettePreviews,
    selected: Option<ColorSchemeVariant>,
    dark: bool,
    labels: &VariantLabels,
) -> Vec<GridTile<(ColorSchemeVariant, TileColors)>> {
    previews
        .variants
        .iter()
        .map(|(variant, light, dark_roles)| {
            let colors = TileColors::from_roles(if dark { dark_roles } else { light });
            GridTile::new(
                (*variant, colors),
                labels.get(*variant),
                selected == Some(*variant),
            )
        })
        .collect()
}

/// Builds one tile's swatch strip: `primary` (largest), then `secondary`/
/// `tertiary` stacked, then `primary_container` — all rounded.
fn swatch_strip<'a, Message: 'a>(colors: TileColors, tokens: SwatchTokens) -> Element<'a, Message> {
    let big = 40.0;
    let small = (big - tokens.spacing_xxs) / 2.0;

    row![
        swatch(colors.primary, big, tokens.radius),
        column![
            swatch(colors.secondary, small, tokens.radius),
            swatch(colors.tertiary, small, tokens.radius),
        ]
        .spacing(tokens.spacing_xxs),
        swatch(colors.primary_container, big, tokens.radius),
    ]
    .spacing(tokens.spacing_xs)
    .align_y(Alignment::Center)
    .into()
}

fn swatch<'a, Message: 'a>(color: Color, size: f32, radius: f32) -> Element<'a, Message> {
    container(Space::new().width(Length::Fill).height(Length::Fill))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |_theme: &iced::Theme| container::Style {
            background: Some(Background::Color(color)),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: radius.into(),
            },
            ..Default::default()
        })
        .into()
}

/// The interactive preview grid — see this module's doc.
///
/// `dark` picks which of each variant's two schemes (`previews.variants`'
/// `light`/`dark`) the swatch strip shows, matching the theme's *own*
/// current mode is the caller's job (`theme.is_dark()`), not inferred here.
pub fn palette_variant_grid<'a, Message: Clone + 'a>(
    previews: &PalettePreviews,
    selected: ColorSchemeVariant,
    dark: bool,
    labels: &VariantLabels,
    on_select: impl Fn(ColorSchemeVariant) -> Message + 'a,
    theme: &'a HyprnuxTheme,
) -> Element<'a, Message> {
    tile_grid(
        tiles(previews, Some(selected), dark, labels),
        TileGridOptions::default(),
        preview(SwatchTokens::capture(theme)),
        move |(variant, _)| on_select(*variant),
        theme,
    )
}

/// The dimmed, non-interactive grid — same real preview colors as
/// [`palette_variant_grid`], no `Focusable` wrapper, no click handling.
pub fn palette_variant_grid_disabled<'a, Message: Clone + 'a>(
    previews: &PalettePreviews,
    selected: ColorSchemeVariant,
    dark: bool,
    labels: &VariantLabels,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    tile_grid_disabled(
        tiles(previews, Some(selected), dark, labels),
        TileGridOptions::default(),
        preview(SwatchTokens::capture(theme)),
        theme,
    )
}

/// Same grid geometry as the other two, with neutral grey swatches instead
/// of real preview colors — for while previews are still loading, so the
/// layout doesn't jump once they arrive. No selection, no interaction;
/// dimmed like [`palette_variant_grid_disabled`].
pub fn palette_variant_grid_placeholder<'a, Message: 'a>(
    labels: &VariantLabels,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let tiles = ColorSchemeVariant::ALL
        .into_iter()
        .map(|variant| {
            GridTile::new(
                (variant, TileColors::placeholder()),
                labels.get(variant),
                false,
            )
        })
        .collect();
    tile_grid_disabled(
        tiles,
        TileGridOptions::default(),
        preview(SwatchTokens::capture(theme)),
        theme,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variant_labels_english_covers_every_variant() {
        let labels = VariantLabels::english();
        for variant in ColorSchemeVariant::ALL {
            assert!(!labels.get(variant).is_empty());
        }
    }
}
