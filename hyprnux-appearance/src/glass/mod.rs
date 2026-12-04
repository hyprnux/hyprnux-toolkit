//! Glass: the data model of the `appearance.json` `"glass"` section and its pure resolution,
//! which apps draw from and the shell exports to the hyprglass compositor plugin.
//!
//! ## Vocabulary
//!
//! - **[`Material`]**: one complete set of glass physics (blur, refraction, fresnel, specular,
//!   bevel, tint/opacity, tone mapping, grain, x-ray, edge lens, focus light, frost: 38 fields,
//!   every one optional), with optional `dark`/`light` overrides and an optional `inherits`
//!   (another material, flattened). Field names and units are exactly the hyprglass plugin's
//!   own (`snake_case`, colors packed `0xRRGGBBAA`, angles `0..360`, blur in *plugin* units).
//! - **[`FlatMaterial`]**: a material with every field resolved, in one theme.
//! - **[`looks`]**: the model users see. A look is one material; three slots (`apps`, `shell`,
//!   `small`) each take a look, menus keep one fixed material, and dialogs that ask for it draw
//!   another (overridden by `glass.dialog`). A section still in the preset model (`preset`,
//!   `presets`, `materials`, per-role material names) is migrated on the fly. See its module
//!   doc.
//! - **[`Role`]**: what a glass surface *is*, not which app draws it: `window`, `panel`,
//!   `notification`, `item`, `menu`, `scrim`, `dialog`. Apps ask their theme for the glass of a
//!   role; each role draws a slot's look or a fixed material.
//! - **[`LayerDefaults`]**: the compositor-wide layer options of `glass.layerDefaults`.
//! - **[`GlassUsage`]**: where the compositor draws the glass, `glass.usage`.
//!
//! A JSON `null` anywhere inside the section, at any depth, means "this key is absent", not a
//! value to warn about.
//!
//! The built-in looks and the fixed menu and dialog materials ship in an embedded `looks.json`,
//! copied verbatim into `hyprnux-shell` when its design tokens are synced, like the preset model's
//! `builtins.json` the migration reads; see `hyprnux-ui`'s `CONTRIBUTING.md`.

mod flat;
mod layer_defaults;
pub mod looks;
mod material;
mod usage;

pub use flat::{normalize_angle, FlatMaterial};
pub use layer_defaults::LayerDefaults;
pub use looks::{
    builtin_look, builtin_look_names, default_look_name, default_role_material, dialog_material,
    dialog_override, menu_material, migrate_glass_json, resolve_look, resolve_look_name,
    veil_material, Look, LooksConfig, Slot,
};
pub use material::{GlassColor, Material, MaterialFields, Role};
pub use usage::GlassUsage;

/// The embedded preset model (`builtins.json`: its materials and presets), verbatim, for a
/// reader that needs the values exactly as written (hyprnux-glass prints them as JavaScript
/// did, in double precision, where [`Material`] keeps `f32`).
pub fn embedded_builtins_json() -> &'static str {
    looks::preset_model::EMBEDDED_BUILTINS
}

/// The embedded built-in looks and fixed materials (`looks.json`), verbatim; see
/// [`embedded_builtins_json`].
pub fn embedded_looks_json() -> &'static str {
    looks::EMBEDDED_LOOKS
}
