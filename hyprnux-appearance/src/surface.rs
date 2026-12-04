//! The surface material model: the tint and alpha each surface tier
//! renders at. `hyprnux-ui`'s `HyprnuxTheme` reads it for every window, card
//! and dialog; `hyprnux-desktop-sync` writes the same surfaces into the
//! third-party GTK/Qt values file. One table, so apps and third-party themes
//! can't drift apart.
//!
//! **Glass is the primary material**: every tier, the full-window `Base`
//! slab included, is a translucent tint over the compositor's blur. The
//! opaque floors are the fallback, used when nothing blurs behind the window
//! or an accessibility setting asks for solid surfaces (see
//! [`Material::resolve`]).
//!
//! The glass alphas are **starting values** tuned from screenshots against
//! the real hyprglass plugin, not derived from a contrast requirement the
//! way the opaque floors are (see `hyprnux-ui`'s `contrast::audit_glass`).
//! They live in one data table, [`GlassAlphaTable`], per theme, per
//! transparency level and per tier; [`GlassAlphaTable::SHIPPED`] is the one
//! the product renders. Light and dark have their own values: at the same
//! level and tier the light tint is clearer than the dark one.
//!
//! The levels, from most to least see-through: `Transparent` (untinted at
//! every tier, in both themes), `Clear`, `Regular`, `Frosted`. `Regular`
//! ("Standard" in Settings) is the default level in both themes.

use crate::appearance::{solid_color_scheme, BackgroundMode, LiquidPresetName};
use crate::color::Rgba;

/// A surface's material tier: how dense its tint is. Separation between
/// surfaces comes from this density, not from opaque fills.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceTier {
    /// The window background slab.
    Base,
    /// The thinnest tier: window chrome, sidebar.
    Thin,
    /// Content cards and sections.
    Regular,
    /// Dialogs, overlays, text-heavy panels. Still translucent.
    Thick,
}

impl SurfaceTier {
    pub const ALL: [SurfaceTier; 4] = [
        SurfaceTier::Base,
        SurfaceTier::Thin,
        SurfaceTier::Regular,
        SurfaceTier::Thick,
    ];

    /// The glass tint alpha for this tier at `intensity`, from
    /// [`GlassAlphaTable::SHIPPED`]. `Transparent` is untinted at every
    /// tier.
    pub fn glass_alpha(self, intensity: LiquidPresetName, dark: bool) -> f32 {
        GlassAlphaTable::SHIPPED.alpha(self, intensity, dark)
    }

    /// The opaque-fallback alpha for this tier: the AA-verified floor used
    /// by [`Material::Opaque`].
    pub fn opaque_floor(self, dark: bool) -> f32 {
        match (self, dark) {
            (SurfaceTier::Base, _) => 1.00,
            (SurfaceTier::Thin, true) => 0.72,
            (SurfaceTier::Thin, false) => 0.82,
            (SurfaceTier::Regular, true) => 0.86,
            (SurfaceTier::Regular, false) => 0.90,
            (SurfaceTier::Thick, true) => 0.94,
            (SurfaceTier::Thick, false) => 0.95,
        }
    }

    /// How far a "Solid color" background steps toward white (dark) or
    /// black (light) at this tier — see [`tier_tint`].
    fn solid_step(self) -> f32 {
        match self {
            SurfaceTier::Base => 0.0,
            SurfaceTier::Thin => 0.03,
            SurfaceTier::Regular => 0.06,
            SurfaceTier::Thick => 0.09,
        }
    }
}

/// The four tier alphas of one theme at one transparency level.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TierAlphas {
    pub thin: f32,
    pub base: f32,
    pub regular: f32,
    pub thick: f32,
}

impl TierAlphas {
    pub const fn new(thin: f32, base: f32, regular: f32, thick: f32) -> Self {
        Self {
            thin,
            base,
            regular,
            thick,
        }
    }

    /// The alpha for `tier`.
    pub const fn get(&self, tier: SurfaceTier) -> f32 {
        match tier {
            SurfaceTier::Thin => self.thin,
            SurfaceTier::Base => self.base,
            SurfaceTier::Regular => self.regular,
            SurfaceTier::Thick => self.thick,
        }
    }
}

/// The tier alphas of one theme at every tinted level. `Transparent` is
/// always `0.0` and is not stored.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemeAlphas {
    pub clear: TierAlphas,
    pub regular: TierAlphas,
    pub frosted: TierAlphas,
}

impl ThemeAlphas {
    /// The alphas for `intensity`; `None` for `Transparent`.
    pub const fn level(&self, intensity: LiquidPresetName) -> Option<&TierAlphas> {
        match intensity {
            LiquidPresetName::Transparent => None,
            LiquidPresetName::Clear => Some(&self.clear),
            LiquidPresetName::Regular => Some(&self.regular),
            LiquidPresetName::Frosted => Some(&self.frosted),
        }
    }
}

/// Glass tint alphas per theme, per transparency level, per tier.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlassAlphaTable {
    pub light: ThemeAlphas,
    pub dark: ThemeAlphas,
}

impl GlassAlphaTable {
    /// The table the product renders.
    pub const SHIPPED: GlassAlphaTable = GlassAlphaTable {
        light: ThemeAlphas {
            clear: TierAlphas::new(0.08, 0.12, 0.20, 0.42),
            regular: TierAlphas::new(0.15, 0.20, 0.30, 0.55),
            frosted: TierAlphas::new(0.25, 0.32, 0.42, 0.68),
        },
        dark: ThemeAlphas {
            clear: TierAlphas::new(0.15, 0.22, 0.32, 0.58),
            regular: TierAlphas::new(0.28, 0.38, 0.48, 0.70),
            frosted: TierAlphas::new(0.38, 0.50, 0.60, 0.78),
        },
    };

    /// The alpha for `tier` at `intensity` in the dark or light theme.
    /// `Transparent` is `0.0` at every tier.
    pub const fn alpha(&self, tier: SurfaceTier, intensity: LiquidPresetName, dark: bool) -> f32 {
        let theme = if dark { &self.dark } else { &self.light };
        match theme.level(intensity) {
            Some(level) => level.get(tier),
            None => 0.0,
        }
    }
}

impl Default for GlassAlphaTable {
    fn default() -> Self {
        Self::SHIPPED
    }
}

/// Which material every tier renders as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Material {
    /// Translucent tints at the given intensity.
    Glass(LiquidPresetName),
    /// The opaque floors ([`SurfaceTier::opaque_floor`]).
    Opaque,
}

impl Material {
    /// `Opaque` when nothing blurs behind the window (`glass_capable`
    /// false) or an accessibility setting asks for solid surfaces
    /// (`reduce_transparency`, `increase_contrast`); `Glass(intensity)`
    /// otherwise.
    pub fn resolve(
        glass_capable: bool,
        reduce_transparency: bool,
        increase_contrast: bool,
        intensity: LiquidPresetName,
    ) -> Self {
        if !glass_capable || reduce_transparency || increase_contrast {
            Material::Opaque
        } else {
            Material::Glass(intensity)
        }
    }
}

/// A "Solid color" background (`BackgroundMode::Custom`), resolved.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SolidBackground {
    /// `None` when `appearance.json` has no usable color: the scheme's own
    /// glass tint ([`glass_tint`]), resolved where it's used so it follows a
    /// scheme change.
    pub color: Option<Rgba>,
    /// Clamped to `0.0..=1.0`.
    pub alpha: f32,
}

impl SolidBackground {
    /// `Some` for a `Custom` background, `None` for a preset.
    pub fn from_mode(mode: &BackgroundMode) -> Option<Self> {
        match mode {
            BackgroundMode::LiquidPreset { .. } => None,
            BackgroundMode::Custom { color, alpha } => Some(Self::from_custom(color, *alpha)),
        }
    }

    /// A `Custom` background's `color` (`"#rrggbb"`; anything unparsable is
    /// no color) and `alpha` (clamped to `0.0..=1.0`).
    pub fn from_custom(color: &str, alpha: f32) -> Self {
        Self {
            color: Rgba::parse_hex(color),
            alpha: alpha.clamp(0.0, 1.0),
        }
    }

    /// The scheme (`true` = dark) this background renders in when the theme
    /// asks for `requested_dark` ([`solid_color_scheme`]; without a color,
    /// the request stands).
    pub fn scheme(&self, requested_dark: bool) -> bool {
        self.color.map_or(requested_dark, |color| {
            solid_color_scheme(requested_dark, color, self.alpha)
        })
    }
}

/// The dark scheme's glass tint, a deep blue-gray.
pub const GLASS_TINT_DARK: Rgba = Rgba::from_rgb(0.08, 0.08, 0.14);
/// The light scheme's glass tint, a cool blue-gray.
pub const GLASS_TINT_LIGHT: Rgba = Rgba::from_rgb(0.92, 0.94, 0.98);

/// The scheme's glass tint (opaque RGB).
pub fn glass_tint(dark: bool) -> Rgba {
    if dark {
        GLASS_TINT_DARK
    } else {
        GLASS_TINT_LIGHT
    }
}

/// The alpha `tier` renders at, glass alphas from [`GlassAlphaTable::SHIPPED`].
///
/// A "Solid color" background applies its one alpha to every tier with
/// glass, and never lets a tier drop below its opaque floor without glass
/// (the shell's `Appearance.glassAlpha` rule). `increase_contrast` raises
/// the opaque floors by 0.10 (capped at 0.97).
pub fn tier_alpha(
    tier: SurfaceTier,
    material: Material,
    dark: bool,
    increase_contrast: bool,
    solid: Option<&SolidBackground>,
) -> f32 {
    tier_alpha_with(
        &GlassAlphaTable::SHIPPED,
        tier,
        material,
        dark,
        increase_contrast,
        solid,
    )
}

/// [`tier_alpha`] with the glass alphas read from `table` instead of the
/// shipped one.
pub fn tier_alpha_with(
    table: &GlassAlphaTable,
    tier: SurfaceTier,
    material: Material,
    dark: bool,
    increase_contrast: bool,
    solid: Option<&SolidBackground>,
) -> f32 {
    let solid_alpha = solid.map(|s| s.alpha);
    match material {
        Material::Glass(intensity) => {
            solid_alpha.unwrap_or_else(|| table.alpha(tier, intensity, dark))
        }
        Material::Opaque => {
            let floor = tier.opaque_floor(dark);
            let floor = if increase_contrast {
                (floor + 0.10).min(0.97)
            } else {
                floor
            };
            solid_alpha.map_or(floor, |alpha| alpha.max(floor))
        }
    }
}

/// The opaque color `tier` is tinted with: the scheme's glass tint, or a
/// "Solid color" background's color.
///
/// With the glass tint every tier shares one color, and their different
/// alphas keep them apart. A solid color applies one alpha to every tier,
/// and one color at one alpha stacked over itself is that same color, so
/// cards would vanish into the page. Each tier above `Base` therefore steps
/// the solid color slightly toward white (dark) or black (light), the way
/// the stacked glass tiers read.
pub fn tier_tint(tier: SurfaceTier, dark: bool, solid: Option<&SolidBackground>) -> Rgba {
    let Some(solid) = solid else {
        return glass_tint(dark);
    };
    let color = solid.color.unwrap_or_else(|| glass_tint(dark));
    let step = tier.solid_step();
    let toward = if dark { 1.0 } else { 0.0 };
    Rgba::from_rgb(
        color.r + (toward - color.r) * step,
        color.g + (toward - color.g) * step,
        color.b + (toward - color.b) * step,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const INTENSITIES: [LiquidPresetName; 4] = [
        LiquidPresetName::Transparent,
        LiquidPresetName::Clear,
        LiquidPresetName::Regular,
        LiquidPresetName::Frosted,
    ];

    #[test]
    fn transparent_has_no_tint_at_any_tier_or_mode() {
        for tier in SurfaceTier::ALL {
            for dark in [true, false] {
                assert_eq!(tier.glass_alpha(LiquidPresetName::Transparent, dark), 0.0);
            }
        }
    }

    #[test]
    fn glass_alpha_grows_with_intensity() {
        for tier in SurfaceTier::ALL {
            for dark in [true, false] {
                let alphas = INTENSITIES.map(|i| tier.glass_alpha(i, dark));
                assert!(alphas.windows(2).all(|w| w[0] < w[1]), "{tier:?} {dark}");
            }
        }
    }

    #[test]
    fn the_shipped_table_holds_the_agreed_values() {
        use SurfaceTier::{Base, Regular, Thick, Thin};
        let rows = [
            (false, LiquidPresetName::Clear, [0.08, 0.12, 0.20, 0.42]),
            (false, LiquidPresetName::Regular, [0.15, 0.20, 0.30, 0.55]),
            (false, LiquidPresetName::Frosted, [0.25, 0.32, 0.42, 0.68]),
            (true, LiquidPresetName::Clear, [0.15, 0.22, 0.32, 0.58]),
            (true, LiquidPresetName::Regular, [0.28, 0.38, 0.48, 0.70]),
            (true, LiquidPresetName::Frosted, [0.38, 0.50, 0.60, 0.78]),
        ];
        for (dark, intensity, expected) in rows {
            let got = [Thin, Base, Regular, Thick].map(|t| t.glass_alpha(intensity, dark));
            assert_eq!(got, expected, "{intensity:?} dark={dark}");
        }
    }

    #[test]
    fn a_custom_table_feeds_tier_alpha_with() {
        let mut table = GlassAlphaTable::SHIPPED;
        table.dark.regular.thick = 0.9;
        let glass = Material::Glass(LiquidPresetName::Regular);
        assert_eq!(
            tier_alpha_with(&table, SurfaceTier::Thick, glass, true, false, None),
            0.9
        );
        assert_eq!(
            tier_alpha(SurfaceTier::Thick, glass, true, false, None),
            0.70
        );
    }

    #[test]
    fn the_default_level_is_regular() {
        assert_eq!(LiquidPresetName::default(), LiquidPresetName::Regular);
    }

    #[test]
    fn opaque_floor_never_drops_below_any_glass_alpha() {
        for tier in SurfaceTier::ALL {
            for dark in [true, false] {
                assert!(
                    tier.opaque_floor(dark) >= tier.glass_alpha(LiquidPresetName::Frosted, dark)
                );
            }
        }
    }

    #[test]
    fn material_is_opaque_without_glass_or_with_an_accessibility_setting() {
        let frosted = LiquidPresetName::Frosted;
        assert_eq!(
            Material::resolve(true, false, false, frosted),
            Material::Glass(frosted)
        );
        assert_eq!(
            Material::resolve(false, false, false, frosted),
            Material::Opaque
        );
        assert_eq!(
            Material::resolve(true, true, false, frosted),
            Material::Opaque
        );
        assert_eq!(
            Material::resolve(true, false, true, frosted),
            Material::Opaque
        );
    }

    #[test]
    fn increase_contrast_raises_the_opaque_floor_up_to_0_97() {
        let thin = tier_alpha(SurfaceTier::Thin, Material::Opaque, true, true, None);
        assert!((thin - 0.82).abs() < 1e-6);
        let base = tier_alpha(SurfaceTier::Base, Material::Opaque, true, true, None);
        assert_eq!(base, 0.97);
    }

    #[test]
    fn a_solid_color_sets_every_glass_tier_to_its_alpha_but_not_below_an_opaque_floor() {
        let solid = SolidBackground {
            color: Some(Rgba::from_rgb(0.2, 0.3, 0.4)),
            alpha: 0.5,
        };
        let glass = Material::Glass(LiquidPresetName::Frosted);
        for tier in SurfaceTier::ALL {
            assert_eq!(tier_alpha(tier, glass, true, false, Some(&solid)), 0.5);
            assert_eq!(
                tier_alpha(tier, Material::Opaque, true, false, Some(&solid)),
                tier.opaque_floor(true)
            );
        }
    }

    #[test]
    fn a_solid_color_steps_toward_white_in_dark_and_black_in_light() {
        let solid = SolidBackground {
            color: Some(Rgba::from_rgb(0.5, 0.5, 0.5)),
            alpha: 1.0,
        };
        assert_eq!(tier_tint(SurfaceTier::Base, true, Some(&solid)).r, 0.5);
        assert!(tier_tint(SurfaceTier::Thick, true, Some(&solid)).r > 0.5);
        assert!(tier_tint(SurfaceTier::Thick, false, Some(&solid)).r < 0.5);
    }

    #[test]
    fn without_a_solid_color_every_tier_is_the_glass_tint() {
        for tier in SurfaceTier::ALL {
            assert_eq!(tier_tint(tier, true, None), GLASS_TINT_DARK);
            assert_eq!(tier_tint(tier, false, None), GLASS_TINT_LIGHT);
        }
    }

    #[test]
    fn solid_background_parses_color_and_clamps_alpha() {
        let solid = SolidBackground::from_mode(&BackgroundMode::Custom {
            color: "not a color".to_string(),
            alpha: 3.0,
        })
        .expect("custom background");
        assert_eq!(solid.color, None);
        assert_eq!(solid.alpha, 1.0);
        assert_eq!(
            SolidBackground::from_mode(&BackgroundMode::LiquidPreset {
                preset: LiquidPresetName::Frosted
            }),
            None
        );
    }
}
