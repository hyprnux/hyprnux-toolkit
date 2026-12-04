//! Surfaces: materials and tier alphas, tints, shadows, text inks and the iced theme.

use super::*;

impl HyprnuxTheme {
    /// The window slab's style: `surface_style(Base, Flat)`, or a fill-less
    /// container of the same shape while [`Self::set_window_glass_only`] is
    /// on and the compositor glass is active.
    pub(crate) fn window_surface_style(&self) -> impl Fn(&Theme) -> container::Style {
        let base = self.surface_style(SurfaceLevel::Base, Elevation::Flat);
        let glass_only = self.window_glass_only
            && self.has_blur
            && matches!(self.material_mode(), MaterialMode::Glass(_));
        move |theme: &Theme| {
            let mut style = base(theme);
            if glass_only {
                style.background = None;
            }
            style
        }
    }

    /// Resolves which material this theme currently renders as. `Opaque`
    /// whenever there's nothing to blur behind the window (no compositor
    /// blur *and* no shader glass) or an accessibility override
    /// (`reduce_transparency`/`increase_contrast`) asks for solid surfaces;
    /// `Glass(glass_intensity())` otherwise. See [`MaterialMode`]'s doc.
    pub fn material_mode(&self) -> MaterialMode {
        match Material::resolve(
            self.has_blur || self.has_glass,
            self.reduce_transparency,
            self.increase_contrast,
            self.glass_intensity.into(),
        ) {
            Material::Glass(_) => MaterialMode::Glass(self.glass_intensity),
            Material::Opaque => MaterialMode::Opaque,
        }
    }

    /// The "Solid color" background in the terms of `hyprnux_appearance`'s
    /// surface model; `None` for a preset.
    fn solid_background(&self) -> Option<SolidBackground> {
        match self.background_override {
            Some(BackgroundResolved::Custom(solid)) => Some(solid),
            _ => None,
        }
    }

    /// Resolves the tint alpha a `level` surface actually renders at, per
    /// `material_mode()`: [`SurfaceLevel::glass_alpha`] in `Glass` mode,
    /// [`SurfaceLevel::opaque_floor`] (+ the `increase_contrast` boost) in
    /// `Opaque` mode. The one place that decision is made — every
    /// `container::Style`/`button::Style`/etc. closure in this crate reads
    /// its fill alpha through this, never the two tier fns directly.
    ///
    /// A "Solid color" background (`BackgroundMode::Custom`) applies its one
    /// alpha to every tier in `Glass` mode, and never lets a tier drop below
    /// its opaque floor in `Opaque` mode — the same rule as the shell's
    /// `Appearance.glassAlpha`, so apps and shell surfaces match. The rule
    /// itself is `hyprnux_appearance::surface::tier_alpha`, shared
    /// with the third-party GTK/Qt themes.
    pub(crate) fn resolve_tier_alpha(&self, level: SurfaceLevel) -> f32 {
        let material = match self.material_mode() {
            MaterialMode::Glass(intensity) => Material::Glass(intensity.into()),
            MaterialMode::Opaque => Material::Opaque,
        };
        let alpha = surface::tier_alpha(
            level.tier(),
            material,
            self.dark_mode,
            self.increase_contrast,
            self.solid_background().as_ref(),
        );
        match self.light_glass_floor {
            Some(floor)
                if !self.dark_mode
                    && level == SurfaceLevel::Base
                    && matches!(material, Material::Glass(_)) =>
            {
                alpha.max(floor)
            }
            _ => alpha,
        }
    }

    /// Off by default (showcase `--variant floor=N`): in light mode, the
    /// window's own glass fill (`SurfaceLevel::Base`) never drops below
    /// `floor` alpha, so dark ink keeps a light ground over a dark
    /// wallpaper. `None`, the default, is the shipped look.
    pub fn set_light_glass_floor(&mut self, floor: Option<f32>) {
        self.light_glass_floor = floor;
    }

    /// The color a tier's material surface is tinted with — the shell's
    /// `Appearance.glassTint` counterpart. `SurfaceLevel::Base` (the window
    /// glass) gets the "Solid color" background's color
    /// (`BackgroundMode::Custom`, already resolved to the theme tint when it
    /// was empty or unparsable — see [`Self::set_background`]), else the
    /// theme's own glass tint. With the theme's glass tint
    /// every tier shares one color: their different glass alphas over the
    /// translucent window glass keep them apart. A "Solid color" background
    /// applies ONE alpha to every tier (the shell's rule, see
    /// [`Self::resolve_tier_alpha`]), and stacking one color at one alpha
    /// over itself yields that same color — cards would vanish into the
    /// page, and do entirely at the default alpha of 1.0. So each tier above
    /// the window glass steps the custom color slightly toward white (dark
    /// theme) or black (light theme), the way the stacked glass tiers read
    /// (`hyprnux_appearance::surface::tier_tint`).
    pub(crate) fn surface_tint_for(&self, level: SurfaceLevel) -> Color {
        crate::appearance::from_rgba(surface::tier_tint(
            level.tier(),
            self.dark_mode,
            self.solid_background().as_ref(),
        ))
    }

    pub fn label_weight(&self) -> LabelWeight {
        self.label_weight
    }

    pub fn set_label_weight(&mut self, weight: LabelWeight) {
        self.label_weight = weight;
    }

    /// Resolves [`LabelWeight`] to the resolved *small* family (KDE "Small"
    /// — labels render at `typography().label`, a caption-sized role) at
    /// that weight, via [`Self::font_at_weight`] — the single place
    /// `nav_item`/`label_text` should read it from, rather than each
    /// hand-picking a `typography().weights` field or the body text family.
    pub fn label_font(&self) -> iced::Font {
        let weight = match self.label_weight {
            LabelWeight::Medium => self.typography.weights.medium,
            LabelWeight::Regular => self.typography.weights.regular,
        };
        self.font_at_weight(FontRole::Small, weight)
    }

    /// Resolves the corner radius for a material tier, honoring `roundness`.
    /// `Base`/`Thin` are flush (`none`); `Regular` is `medium`; `Thick` is
    /// `large`. This is the single place a component should read a tier's
    /// radius — never a literal.
    pub fn radii_for(&self, level: SurfaceLevel) -> f32 {
        match level {
            SurfaceLevel::Base | SurfaceLevel::Thin => self.radii.none,
            SurfaceLevel::Regular => self.radii.medium,
            SurfaceLevel::Thick => self.radii.large,
        }
    }

    /// Resolves the drop-shadow spec for an elevation in the current theme
    /// mode. `Recessed`/`Flat` resolve to no shadow at all.
    pub fn shadow(&self, elevation: Elevation) -> Shadow {
        Shadows::for_elevation(elevation, self.dark_mode)
    }

    /// Resolves the real recess-seam shadow at the given strength, in the
    /// current theme mode. Apply it to the *content* plane's shadow, not
    /// the recessed surface — see `components::surfaces::RecessStyle`.
    pub fn recess_shadow(&self, strength: RecessStrength) -> Shadow {
        Shadows::recess_shadow(strength, self.dark_mode)
    }

    /// Resolves the shipped recess-seam tint color (`RecessStyle::Tint`)
    /// in the current theme mode. Apply it as a full-size background fill
    /// composited between the recessed surface's glass and its content —
    /// never a shadow — see `components::surfaces::RecessStyle`.
    pub fn recess_tint(&self) -> Color {
        Shadows::recess_tint(self.dark_mode)
    }

    // -- Text role getters --
    // Convenience accessors mirroring `colors()`'s text roles, so contrast
    // auditing and components can read "the role" without reaching into
    // `colors()` for one field.

    pub fn text_primary(&self) -> Color {
        self.colors.text_primary
    }

    pub fn text_secondary(&self) -> Color {
        self.colors.text_secondary
    }

    /// The window's tint, fully opaque: the ground a small opaque pill
    /// (a count badge, the compact install pill) is mixed over, so it reads
    /// the same on any glass.
    pub(crate) fn opaque_base(&self) -> Color {
        use hyprnux_appearance::surface::{tier_tint, SurfaceTier};
        crate::appearance::from_rgba(hyprnux_appearance::color::Rgba {
            a: 1.0,
            ..tier_tint(SurfaceTier::Base, self.dark_mode, None)
        })
    }

    /// The ground of an empty picture tile: a `remote_image` that
    /// failed or has nothing yet. `text_primary` at [`NEUTRAL_TILE_TINT`]
    /// over the opaque window tint, so a grid of tiles reads the same on
    /// any glass and its caption keeps full contrast. Not a badge's pill
    /// (`count_badge`), not `app_icon`'s faint empty slot.
    pub fn neutral_tile(&self) -> Color {
        crate::contrast::composite(
            Color {
                a: NEUTRAL_TILE_TINT,
                ..self.text_primary()
            },
            self.opaque_base(),
        )
    }

    /// The accent as **text** (a link, a sub-page's back label): `accent`
    /// moved toward black (light mode) or white (dark) just far enough to
    /// reach WCAG 4.7:1 (4.5 plus the margin antialiased glyph edges eat,
    /// as `accent_strong`'s) against the opaque Base surface (no compositor
    /// glass); glass over a bright backdrop is not covered. Equal to
    /// `accent` whenever `accent` already clears it. Non-text accents
    /// (icons, fills, indicators) keep plain `accent`: 3:1 is enough for
    /// those.
    pub fn accent_text(&self) -> Color {
        use hyprnux_appearance::color::accent::with_contrast;
        use hyprnux_appearance::surface::{tier_tint, SurfaceTier};

        let surface = hyprnux_appearance::color::Rgba {
            a: 1.0,
            ..tier_tint(SurfaceTier::Base, self.dark_mode, None)
        };
        let accent = crate::appearance::to_rgba(self.colors.accent);
        crate::appearance::from_rgba(with_contrast(accent, surface, 4.7))
    }

    /// Metadata/timestamp text. AA-large only (>=3:1) — never use on `Thin`.
    pub fn text_tertiary(&self) -> Color {
        self.colors.text_tertiary
    }

    pub fn text_disabled(&self) -> Color {
        self.colors.text_disabled
    }

    // -- Convenience --

    pub fn text_color(&self) -> Color {
        self.colors.text_primary
    }

    /// Returns a text style closure for the given color.
    /// Use with `text("...").style(theme.text_style(color))`.
    pub fn text_style(&self, color: Color) -> impl Fn(&Theme) -> text::Style + 'static {
        move |_theme: &Theme| text::Style { color: Some(color) }
    }

    pub fn is_dark(&self) -> bool {
        self.dark_mode
    }

    /// The fill of a selected item: the sidebar's active nav item, a
    /// selected list row and a selected reorderable row —
    /// `accent` at 18% alpha, a fixed literal (not a token
    /// of its own). Public for a consumer drawing its own selected item.
    pub fn selection_fill(&self) -> Color {
        Color {
            a: 0.18,
            ..self.colors.accent
        }
    }

    pub fn has_blur(&self) -> bool {
        self.has_blur
    }

    pub fn has_glass(&self) -> bool {
        self.has_glass
    }

    pub fn set_glass(&mut self, enabled: bool) {
        self.has_glass = enabled;
    }

    /// Returns a liquid glass config appropriate for the given surface level.
    /// Thin surfaces use subtle presets, Regular uses standard, Thick uses punchy.
    ///
    /// Once [`Self::apply_appearance`]/[`Self::set_background`] has run,
    /// `Appearance::background` takes over entirely: `LiquidPreset`
    /// applies that one preset uniformly across every tier (a user who
    /// picks "punchy" gets punchy glass everywhere, not just on `Thick`),
    /// and `Custom` overrides the tint/opacity on top of the `standard`
    /// preset's other physical parameters. Before that first call
    /// (`background_override` is `None`), this keeps the original
    /// per-tier preset selection below, so a consumer that hasn't
    /// migrated onto the appearance system yet sees unchanged behavior.
    pub fn glass_config(&self, level: SurfaceLevel) -> LiquidGlassConfig {
        let base = match self.background_override {
            None => match level {
                SurfaceLevel::Base | SurfaceLevel::Thin => {
                    LiquidGlassConfig::subtle(self.dark_mode)
                }
                SurfaceLevel::Regular => LiquidGlassConfig::standard(self.dark_mode),
                SurfaceLevel::Thick => LiquidGlassConfig::punchy(self.dark_mode),
            },
            // User-facing preset names map onto the internal shader
            // presets by intensity: Clear (lightest tint) -> `subtle`,
            // Regular -> `standard`, Frosted (densest tint) -> `punchy`.
            // The shader preset names themselves are internal and
            // unrelated to this rename.
            Some(BackgroundResolved::Preset(name)) => match name {
                // No tint and no shader output: nothing of the glass
                // itself shows.
                LiquidPresetName::Transparent => {
                    let mut cfg = LiquidGlassConfig::subtle(self.dark_mode);
                    cfg.tint_alpha = 0.0;
                    cfg.glass_opacity = 0.0;
                    cfg
                }
                LiquidPresetName::Clear => LiquidGlassConfig::subtle(self.dark_mode),
                LiquidPresetName::Regular => LiquidGlassConfig::standard(self.dark_mode),
                LiquidPresetName::Frosted => LiquidGlassConfig::punchy(self.dark_mode),
            },
            Some(BackgroundResolved::Custom(solid)) => {
                let color = solid_tint(&solid, self.dark_mode);
                let mut cfg = LiquidGlassConfig::standard(self.dark_mode);
                cfg.tint_color = [color.r, color.g, color.b];
                cfg.tint_alpha = solid.alpha;
                cfg.glass_opacity = solid.alpha;
                cfg
            }
        };
        LiquidGlassConfig {
            corner_radius: self.radii_for(level),
            ..base
        }
    }
}
