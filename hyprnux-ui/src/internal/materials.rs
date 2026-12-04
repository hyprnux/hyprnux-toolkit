use iced::widget::container;
use iced::{Background, Border, Color, Theme};

use crate::tokens::elevation::{Elevation, Shadows};
pub use crate::tokens::glass::GlassIntensity;
use hyprnux_appearance::surface::SurfaceTier;

/// Material tier. Controls the glass tint alpha, border treatment and
/// (via `HyprnuxTheme::radii_for`) the corner radius of a surface. Distinct
/// from `Elevation`, which controls shadow/light: separation between
/// surfaces is done by material tier where it's about density/opacity, and
/// by elevation where it's about depth.
///
/// Every tier renders as translucent glass by default (see
/// [`SurfaceLevel::glass_alpha`]) — including `Base`, the full-window slab.
/// [`SurfaceLevel::opaque_floor`] is the fallback table, used only in
/// `theme::MaterialMode::Opaque` (see that type's doc for exactly when).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceLevel {
    /// The flat page/window background. Opaque only in `MaterialMode::Opaque`
    /// — in glass mode it's the same one translucent slab as every other
    /// tier, letting the compositor's blur read through the whole window.
    Base,
    /// Subtle tint — window chrome, sidebar. The thinnest glass tier; text
    /// on it is icon + short label only.
    Thin,
    /// Standard — content cards, sections.
    Regular,
    /// Strong — dialogs, overlays, text-heavy panels. Densest of the glass
    /// tiers, but still translucent (see `text_backplate` for an always-
    /// opaque legibility escape hatch).
    Thick,
}

impl SurfaceLevel {
    /// The same tier in `hyprnux_appearance`'s surface model, which owns
    /// the alpha tables.
    pub(crate) fn tier(self) -> SurfaceTier {
        match self {
            SurfaceLevel::Base => SurfaceTier::Base,
            SurfaceLevel::Thin => SurfaceTier::Thin,
            SurfaceLevel::Regular => SurfaceTier::Regular,
            SurfaceLevel::Thick => SurfaceTier::Thick,
        }
    }

    /// [`Self::tier`]'s inverse: the level for one of `hyprnux_appearance`'s
    /// tiers.
    pub(crate) fn from_tier(tier: SurfaceTier) -> Self {
        match tier {
            SurfaceTier::Base => SurfaceLevel::Base,
            SurfaceTier::Thin => SurfaceLevel::Thin,
            SurfaceTier::Regular => SurfaceLevel::Regular,
            SurfaceTier::Thick => SurfaceLevel::Thick,
        }
    }

    /// The glass tint alpha for this tier at the given intensity/mode —
    /// `theme::MaterialMode::Glass`'s value. A starting point tuned from
    /// screenshots against the real hyprglass plugin, not an AA floor: see
    /// `tokens::glass`'s module doc and `contrast::audit_glass`.
    pub fn glass_alpha(self, dark_mode: bool, intensity: GlassIntensity) -> f32 {
        self.tier().glass_alpha(intensity.into(), dark_mode)
    }

    /// Fixed opaque-fallback alpha for this tier — `theme::MaterialMode::Opaque`'s
    /// value. This is the AA-verified guarantee: used with no compositor
    /// glass and no shader glass, with `reduce_transparency`, or with
    /// `increase_contrast` (which additionally boosts it — see
    /// `HyprnuxTheme::resolve_tier_alpha`). Independent of blur capability
    /// otherwise — once in this mode, every tier is fully opaque-grade.
    pub(crate) fn opaque_floor(self, dark_mode: bool) -> f32 {
        self.tier().opaque_floor(dark_mode)
    }
}

/// A tier's fill: its `tint` at the already-resolved `alpha` — the
/// background [`surface_style`] draws, for a control that needs the color
/// itself (`components::app_card`'s hover over it).
pub(crate) fn surface_fill(tint: Color, alpha: f32) -> Color {
    Color { a: alpha, ..tint }
}

/// Returns a container style closure for the given surface level + elevation.
///
/// `alpha` is the already-resolved tint alpha — see
/// `HyprnuxTheme::resolve_tier_alpha`, which picks it from either
/// [`SurfaceLevel::glass_alpha`] or [`SurfaceLevel::opaque_floor`] (plus the
/// `increase_contrast` boost) depending on `theme::MaterialMode`. This
/// function only composites that alpha onto the tint/border/shadow — it has
/// no opinion on which mode produced it.
pub(crate) fn surface_style(
    level: SurfaceLevel,
    elevation: Elevation,
    dark_mode: bool,
    tint: Color,
    alpha: f32,
    radius: f32,
) -> impl Fn(&Theme) -> container::Style {
    let r = tint.r;
    let g = tint.g;
    let b = tint.b;

    let (border_color, border_width) = match level {
        SurfaceLevel::Base | SurfaceLevel::Thin => (Color::TRANSPARENT, 0.0),
        SurfaceLevel::Regular => (
            if dark_mode {
                Color::from_rgba(1.0, 1.0, 1.0, 0.12)
            } else {
                Color::from_rgba(0.0, 0.0, 0.0, 0.08)
            },
            1.0,
        ),
        SurfaceLevel::Thick => (
            if dark_mode {
                Color::from_rgba(1.0, 1.0, 1.0, 0.18)
            } else {
                Color::from_rgba(0.0, 0.0, 0.0, 0.12)
            },
            1.0,
        ),
    };

    let shadow = Shadows::for_elevation(elevation, dark_mode);

    move |_theme: &Theme| container::Style {
        background: Some(Background::Color(surface_fill(
            Color::from_rgb(r, g, b),
            alpha,
        ))),
        border: Border {
            color: border_color,
            width: border_width,
            radius: radius.into(),
        },
        shadow,
        ..Default::default()
    }
}
