//! Glass-first material tokens. See `internal::materials::SurfaceLevel` for
//! the tier axis (Thin/Base/Regular/Thick — "how much fill") this crosses
//! with [`GlassIntensity`] ("how much backdrop shows through the fill").
//!
//! **Glass is the primary material**, not a bonus effect layered on top of
//! an opaque design. Every tier — including `Base`, the full-window slab —
//! renders as translucent tint over the compositor's blur/refraction
//! (hyprglass) whenever that capability is present. The opaque floors
//! (`internal::materials::SurfaceLevel::opaque_floor`) are the
//! *fallback* table, used only when there is nothing to blur behind the
//! window, or accessibility settings ask for solid surfaces — see
//! `theme::MaterialMode`.

use hyprnux_appearance::appearance::LiquidPresetName;

/// How much of the compositor-rendered blur/refraction shows through a
/// glass surface. Orthogonal to `SurfaceLevel` (tier/fill amount) — this is
/// the "how much backdrop" dial. `Regular` ("Standard" in Settings) is the
/// default in both dark and light mode; `Clear` leans toward showing the
/// blur, at the cost of legibility; `Frosted` is the densest tint;
/// `Transparent` drops the tint entirely.
///
/// The alpha table (`hyprnux_appearance::surface::GlassAlphaTable`, one set
/// of values per theme) holds **starting values** — tuned to look right in a
/// screenshot, not derived from a contrast requirement the way the opaque
/// fallback's floors are. `contrast::audit_glass` reports (rather than
/// hard-asserts) most of the pairings against this table for exactly that
/// reason: the visual call is the distro author's, from screenshots against
/// the real hyprglass plugin, not this crate's.
///
/// `Clear` has a known trade-off: its sidebar is unreadable in dark mode
/// over a white window (see `CONTRIBUTING.md`, "Materials and
/// elevation") — not fixed here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GlassIntensity {
    /// No tint at all: alpha `0.0` at every tier, in both modes (`Clear`
    /// still tints, so only this reads as transparent in Settings). A
    /// surface shows exactly what the compositor draws behind the window; in this mode the shell's
    /// GlassSync also turns the compositor blur off. Legibility is left to
    /// the backdrop. "Reduce transparency" and "Increase contrast" still
    /// force the opaque material (`HyprnuxTheme::material_mode`).
    Transparent,
    /// Thinnest tint — the blur/refraction underneath reads strongest.
    /// Known trade-off: unreadable sidebar in dark mode over a white
    /// window — not fixed.
    Clear,
    /// Balances legibility with a visible backdrop. The default.
    #[default]
    Regular,
    /// Densest of the three glass tiers. Still translucent at every
    /// `SurfaceLevel` (including `Thick`) — this is not the opaque
    /// fallback, just the most conservative glass setting.
    Frosted,
}

impl GlassIntensity {
    /// Maps a `background.liquidPreset` manifest value (the
    /// hyprnux-settings Appearance page) to a `GlassIntensity`. Accepts
    /// the canonical user-facing names (`"transparent"` / `"clear"` /
    /// `"regular"` / `"frosted"`) as well as the legacy shader-preset names
    /// (`"subtle"` / `"standard"` / `"punchy"`) for backward
    /// compatibility with configs/manifests that predate the rename.
    /// Unknown names return `None` so the caller can fall back to
    /// `GlassIntensity::default()` rather than guess.
    pub fn from_preset_name(name: &str) -> Option<Self> {
        match name {
            "transparent" => Some(GlassIntensity::Transparent),
            "clear" | "subtle" => Some(GlassIntensity::Clear),
            "regular" | "standard" => Some(GlassIntensity::Regular),
            "frosted" | "punchy" => Some(GlassIntensity::Frosted),
            _ => None,
        }
    }

    /// The canonical user-facing preset name for this intensity —
    /// `"transparent"` / `"clear"` / `"regular"` / `"frosted"`. The inverse of
    /// [`Self::from_preset_name`] (modulo the legacy aliases it also
    /// accepts on the way in).
    pub fn as_preset_name(self) -> &'static str {
        match self {
            GlassIntensity::Transparent => "transparent",
            GlassIntensity::Clear => "clear",
            GlassIntensity::Regular => "regular",
            GlassIntensity::Frosted => "frosted",
        }
    }

    /// Back-compat mapping for the old continuous `vibrancy: 0.0..=1.0`
    /// scalar API (`HyprnuxTheme::set_vibrancy`), which this type replaces.
    /// `>=0.66` (closest to the old "thinnest glass" end) maps to `Clear`,
    /// `>=0.33` to `Regular`, anything lower to `Frosted`.
    pub(crate) fn from_vibrancy(vibrancy: f32) -> Self {
        if vibrancy >= 0.66 {
            GlassIntensity::Clear
        } else if vibrancy >= 0.33 {
            GlassIntensity::Regular
        } else {
            GlassIntensity::Frosted
        }
    }
}

/// Which frosted strength a dropdown/menu panel's material renders at
/// (`primitives::pick_list`'s popover menu, `components::menu_button`'s
/// panel) — see `internal::glass_backdrop::preset::GlassPreset::menu`'s doc
/// for why a menu needs its own tint axis distinct from [`GlassIntensity`]:
/// `GlassIntensity` is a decorative "how much backdrop shows through" dial
/// tuned by screenshot, but a menu panel has a hard legibility floor it must
/// clear over *arbitrary* busy page content sitting behind it, which
/// `GlassIntensity::Clear`/`Regular` were never asked to guarantee. `Regular`
/// ("regular frost", macOS-like) is the shipped default; `Thick` ("thick
/// frost", near-opaque) is the alternative, switchable via
/// [`crate::theme::HyprnuxTheme::set_menu_material`]/the showcase's
/// `--menu-material 1|2`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MenuMaterial {
    #[default]
    Regular,
    Thick,
}

/// **Experimental** (pending hyprglass per-surface radius/material
/// work): which construction the menu panel
/// (`components::menu_button::menu_panel_surface`), the dialog panel
/// (`components::feedback::dialog_panel_glass`) and the modal scrim
/// (`components::feedback::modal_overlay`) render through.
///
/// `InApp` (the default) is the in-app backdrop-sampling shader
/// (`internal::glass_backdrop::BackdropGlassProgram`) those three surfaces
/// use — see
/// `primitives::glass::app_glass_panel`'s doc for why they specifically
/// never take `components::glass_item`'s compositor-upgrade path: hyprglass
/// still renders every compositor glass item as a capsule at `min(w, h)/2`
/// of its own box (one global `subsurfaces:radius`), at one global material
/// (`subsurfaces:preset`), neither of which a menu/dialog/scrim's own
/// rounded-rect shape and per-role tint can express yet.
///
/// `Compositor` opts the same three surfaces into `components::glass_item`
/// instead, so the two can be compared on screen while that compositor-side
/// work is pending — the known capsule-shape/single-material limitation
/// above is expected and out of scope for this axis, not a bug. `InApp` is
/// the shipped default; switched via
/// [`crate::theme::HyprnuxTheme::set_overlay_glass`]/
/// [`crate::theme::HyprnuxTheme::overlay_glass`] — the showcase's
/// `--menu-glass inapp|compositor` QA flag is the only caller today.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OverlayGlass {
    #[default]
    InApp,
    Compositor,
}

impl From<GlassIntensity> for LiquidPresetName {
    /// The same four intensities, as `hyprnux_appearance`'s surface model
    /// names them ([`hyprnux_appearance::surface::SurfaceTier::glass_alpha`]).
    fn from(intensity: GlassIntensity) -> Self {
        match intensity {
            GlassIntensity::Transparent => LiquidPresetName::Transparent,
            GlassIntensity::Clear => LiquidPresetName::Clear,
            GlassIntensity::Regular => LiquidPresetName::Regular,
            GlassIntensity::Frosted => LiquidPresetName::Frosted,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_regular() {
        assert_eq!(GlassIntensity::default(), GlassIntensity::Regular);
    }

    #[test]
    fn overlay_glass_defaults_to_in_app() {
        assert_eq!(OverlayGlass::default(), OverlayGlass::InApp);
    }

    #[test]
    fn from_preset_name_accepts_canonical_names() {
        assert_eq!(
            GlassIntensity::from_preset_name("clear"),
            Some(GlassIntensity::Clear)
        );
        assert_eq!(
            GlassIntensity::from_preset_name("regular"),
            Some(GlassIntensity::Regular)
        );
        assert_eq!(
            GlassIntensity::from_preset_name("frosted"),
            Some(GlassIntensity::Frosted)
        );
    }

    #[test]
    fn from_preset_name_accepts_legacy_names() {
        assert_eq!(
            GlassIntensity::from_preset_name("subtle"),
            Some(GlassIntensity::Clear)
        );
        assert_eq!(
            GlassIntensity::from_preset_name("standard"),
            Some(GlassIntensity::Regular)
        );
        assert_eq!(
            GlassIntensity::from_preset_name("punchy"),
            Some(GlassIntensity::Frosted)
        );
    }

    #[test]
    fn from_preset_name_rejects_unknown() {
        assert_eq!(GlassIntensity::from_preset_name("neon"), None);
    }

    #[test]
    fn preset_names_round_trip() {
        for intensity in [
            GlassIntensity::Transparent,
            GlassIntensity::Clear,
            GlassIntensity::Regular,
            GlassIntensity::Frosted,
        ] {
            assert_eq!(
                GlassIntensity::from_preset_name(intensity.as_preset_name()),
                Some(intensity)
            );
        }
    }

    #[test]
    fn as_preset_name_round_trips() {
        for intensity in [
            GlassIntensity::Clear,
            GlassIntensity::Regular,
            GlassIntensity::Frosted,
        ] {
            let name = intensity.as_preset_name();
            assert_eq!(GlassIntensity::from_preset_name(name), Some(intensity));
        }
    }
}
