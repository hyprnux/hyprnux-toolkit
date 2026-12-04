//! Glass: the menu material and overlay axes, the heading etch, the app id and the glass each
//! role draws, read from the glass looks, and the fixed dialog material with its veil.

use super::*;
use crate::glass::Slot;

impl HyprnuxTheme {
    /// Which [`MenuMaterial`] a dropdown/menu panel renders at — see that
    /// type's doc and [`Self::set_menu_material`].
    pub fn menu_material(&self) -> MenuMaterial {
        self.menu_material
    }

    /// Sets [`Self::menu_material`]. Not driven by [`Self::apply_appearance`]:
    /// the only caller is the showcase's `--menu-material` QA flag.
    pub fn set_menu_material(&mut self, material: MenuMaterial) {
        self.menu_material = material;
        self.recompute_glass_cache();
    }

    /// **Experimental** — see [`OverlayGlass`]'s doc. Which construction the
    /// menu panel, dialog panel and modal scrim currently render through.
    pub fn overlay_glass(&self) -> OverlayGlass {
        self.overlay_glass
    }

    /// Sets [`Self::overlay_glass`]. Not driven by [`Self::apply_appearance`],
    /// like [`Self::set_menu_material`]: the only caller is the showcase's
    /// `--menu-glass` QA flag.
    pub fn set_overlay_glass(&mut self, overlay_glass: OverlayGlass) {
        self.overlay_glass = overlay_glass;
    }

    /// How headings are drawn — see [`HeadingEtch`].
    pub fn heading_etch(&self) -> HeadingEtch {
        self.heading_etch
    }

    /// Sets [`Self::heading_etch`]. Not driven by [`Self::apply_appearance`]:
    /// the only caller is the showcase's `--variant etch=N` QA flag.
    pub fn set_heading_etch(&mut self, etch: HeadingEtch) {
        self.heading_etch = etch;
    }

    /// Sizes the window controls from a `dot` diameter (px), the other
    /// chrome sizes following it ([`Sizing::chrome_dot`]). Not driven by
    /// [`Self::apply_appearance`]: the default (16) is the shipped size,
    /// and the showcase's `--variant dot=N` QA flag is the only caller.
    pub fn set_chrome_dot(&mut self, dot: f32) {
        self.sizing = self.sizing.with_chrome_dot(dot);
    }

    /// This app's identity for [`Self::glass`]'s per-app look (`glass.apps.<app_id>`, which
    /// picks the look of this app's window) and for its window's compositor tag. Every
    /// `hyprnux-ui` consumer calls this once at startup (the showcase uses its own app id, see
    /// `examples/showcase/cli.rs`'s `--app-id`); not part of the `Appearance` cascade (an app's
    /// identity isn't a user preference), so [`Self::apply_appearance`] never touches it.
    pub fn set_app_id(&mut self, app_id: &str) {
        self.app_id = app_id.to_string();
        self.recompute_glass_cache();
    }

    /// This app's identity, as last set by [`Self::set_app_id`] (`""` if
    /// never called).
    pub fn app_id(&self) -> &str {
        &self.app_id
    }

    /// Puts the look `look` in all three slots (`glass.slots`), on top of whatever
    /// [`Self::apply_appearance`] last read from the `Appearance` cascade: the showcase's
    /// `--glass-preset <name>` QA flag (CLI > cascade, same precedence as `--accent`). A name
    /// that is no look (built-in or the user's own), such as `hyprnux`, empties `glass.slots`
    /// instead, every slot on its default look, the way an old `glass.preset` of that name
    /// migrates.
    pub fn set_glass_look(&mut self, look: &str) {
        let known =
            crate::glass::builtin_look(look).is_some() || self.glass_looks.looks.contains_key(look);
        self.glass_looks.slots = if known {
            Slot::ALL
                .into_iter()
                .map(|slot| (slot, look.to_string()))
                .collect()
        } else {
            HashMap::new()
        };
        self.recompute_glass_cache();
    }

    /// The glass looks [`Self::glass`] resolves against and the compositor tags
    /// (`crate::hyprland`'s `hx_*` names) are named from: the `glass` section of
    /// appearance.json ([`Appearance::glass_looks`]), plus [`Self::set_glass_look`].
    pub fn glass_looks(&self) -> &LooksConfig {
        &self.glass_looks
    }

    /// The fully-built [`crate::GlassPreset`] of what `role` draws in this app, from the glass
    /// looks (see `crate::glass::looks`' module doc):
    ///
    /// - [`Role::Window`]: the `apps` slot's look for this app ([`Self::set_app_id`]).
    /// - [`Role::Panel`], [`Role::Notification`]: the `shell` slot's look.
    /// - [`Role::Item`], [`Role::Dialog`]: the `small` slot's look (glass buttons and dialog
    ///   panels).
    /// - [`Role::Scrim`]: the `small` slot's look too, as [`crate::glass::veil_material`] makes
    ///   it: its blur and tint, without refraction, lens, colour split or rim (stretched over a
    ///   window they would warp the page behind a dialog).
    /// - [`Role::Menu`]: the fixed menu material, which no setting changes. With
    ///   [`MenuMaterial::Thick`] (a showcase QA axis), the built-in thick menu material
    ///   instead.
    ///
    /// [`Role::Menu`] and [`Role::Dialog`] additionally recolor their `tint_color` to a "Solid
    /// color" background's own color when one is set (`BackgroundMode::Custom`, keeping their
    /// resolved `tint_alpha`), the rule [`Self::surface_tint_for`] applies to every
    /// opaque-tier surface. [`Role::Scrim`] keeps its own tint: a scrim dims toward
    /// black/white whatever color the surfaces it dims use.
    ///
    /// A plain cache lookup ([`Self::recompute_glass_cache`] keeps it fresh on every setter
    /// that can change the answer), so it is cheap enough to call from `view()`.
    pub fn glass(&self, role: Role) -> crate::GlassPreset {
        self.glass_cache
            .get(&(role, self.dark_mode))
            .copied()
            .unwrap_or_else(|| self.compute_glass_preset(role, self.dark_mode))
    }

    /// The glass of a dialog panel drawn with its own material
    /// ([`crate::components::DialogMaterial::Named`]): the fixed dialog material
    /// ([`crate::glass::dialog_material`]) with appearance.json's `glass.dialog` laid over it,
    /// recoloured to a "Solid color" background like [`Role::Dialog`]. A cache lookup, refreshed
    /// on every [`Self::apply_appearance`].
    pub fn dialog_glass(&self) -> crate::GlassPreset {
        self.dialog_glass_cache[usize::from(self.dark_mode)].panel
    }

    /// The glass of the veil that blurs ([`crate::components::Veil::Blur`]): the small look's
    /// veil ([`Role::Scrim`]: its tint and tone, no optics) with the blur of
    /// [`Self::dialog_glass`]'s material, so the veil has no value of its own.
    pub fn dialog_veil_glass(&self) -> crate::GlassPreset {
        self.dialog_glass_cache[usize::from(self.dark_mode)].veil
    }

    /// [`Self::dialog_glass`] and [`Self::dialog_veil_glass`] in one theme.
    fn compute_dialog_glass(&self, dark: bool) -> DialogGlass {
        let app_id = (!self.app_id.is_empty()).then_some(self.app_id.as_str());
        let flat = crate::glass::dialog_material(self.glass_dialog.as_ref(), dark);
        let mut panel = crate::GlassPreset::from_material(&flat);
        if let Some(BackgroundResolved::Custom(solid)) = &self.background_override {
            let color = solid_tint(solid, dark);
            panel.tint_color = [color.r, color.g, color.b];
        }
        let small = crate::glass::resolve_look(&self.glass_looks, Slot::Small, app_id, None, dark);
        let veil = crate::GlassPreset::from_material(&crate::glass::FlatMaterial {
            blur_strength: flat.blur_strength,
            blur_iterations: flat.blur_iterations,
            ..crate::glass::veil_material(small)
        });
        DialogGlass { panel, veil }
    }

    /// Resolves one `(role, dark)` entry: the shared implementation behind both
    /// [`Self::recompute_glass_cache`] and [`Self::glass`]'s defensive cache-miss fallback.
    fn compute_glass_preset(&self, role: Role, dark: bool) -> crate::GlassPreset {
        let looks = &self.glass_looks;
        let app_id = (!self.app_id.is_empty()).then_some(self.app_id.as_str());
        let flat = match role {
            Role::Menu if self.menu_material == MenuMaterial::Thick => thick_menu_material(dark),
            Role::Menu => crate::glass::menu_material(dark),
            Role::Window => crate::glass::resolve_look(looks, Slot::Apps, app_id, None, dark),
            Role::Panel | Role::Notification => {
                crate::glass::resolve_look(looks, Slot::Shell, None, None, dark)
            }
            Role::Item | Role::Dialog => {
                crate::glass::resolve_look(looks, Slot::Small, app_id, None, dark)
            }
            Role::Scrim => crate::glass::veil_material(crate::glass::resolve_look(
                looks,
                Slot::Small,
                app_id,
                None,
                dark,
            )),
        };

        let mut preset = crate::GlassPreset::from_material(&flat);

        if matches!(role, Role::Menu | Role::Dialog) {
            if let Some(BackgroundResolved::Custom(solid)) = &self.background_override {
                let color = solid_tint(solid, dark);
                preset.tint_color = [color.r, color.g, color.b];
            }
        }

        preset
    }

    /// Refills [`Self::glass_cache`] (every [`Role`] at both themes) from the current
    /// `glass_looks`/`app_id`/`menu_material`/`background_override`: called by every setter
    /// that can change what [`Self::glass`] resolves to, so that method itself never has to.
    pub(super) fn recompute_glass_cache(&mut self) {
        let mut cache = HashMap::with_capacity(Role::ALL.len() * 2);
        for role in Role::ALL {
            for dark in [true, false] {
                cache.insert((role, dark), self.compute_glass_preset(role, dark));
            }
        }
        self.glass_cache = cache;
        self.dialog_glass_cache = [false, true].map(|dark| self.compute_dialog_glass(dark));
    }
}

/// One theme's [`HyprnuxTheme::dialog_glass`] and [`HyprnuxTheme::dialog_veil_glass`].
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct DialogGlass {
    panel: crate::GlassPreset,
    veil: crate::GlassPreset,
}

/// The thick menu material, for [`MenuMaterial::Thick`]: the fixed menu material with a
/// near-opaque tint of its own, `#141424F7` dark and `#EBF0FAF7` light. It never reads the
/// user's glass section.
pub(super) fn thick_menu_material(dark: bool) -> crate::glass::FlatMaterial {
    crate::glass::FlatMaterial {
        tint_color: if dark { 0x1414_24F7 } else { 0xEBF0_FAF7 },
        ..crate::glass::menu_material(dark)
    }
}
