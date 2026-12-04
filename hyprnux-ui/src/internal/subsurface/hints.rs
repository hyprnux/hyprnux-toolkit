//! Per-item `hyprglass_item_v1` hints — the pure data half of the
//! mechanism `item.rs`'s `Item::sync_hints` sends over the wire, and
//! `host.rs`/`state.rs` bind/track the manager global for. See `mod.rs`'s
//! "Per-item glass hints" section for the full picture; everything in this
//! module is pure, unit-tested data/logic — no Wayland object, no I/O.

/// One item's requested rounded-clip-shape hint — mirrors
/// `hyprglass_item_v1`'s three shape requests (`set_shape`/
/// `set_inherit_shape`/`unset_shape`) one-for-one.
///
/// [`Self::Rounded`]'s `radii` are logical px, top-left/top-right/
/// bottom-right/bottom-left (the wire order) — **not** a caller-supplied
/// position/size: the item's own full, uncropped geometry always supplies
/// those (see [`shape_rect_for_crop`]), since a `hyprglass_item_v1` object
/// is inherently scoped to one surface, and that surface's own extents
/// (crop aside) are exactly what the shape is a clip *of*.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HintShape {
    /// `unset_shape` — no explicit shape hint: the compositor falls back
    /// to its blur region's own extents with its configured default
    /// corners.
    Unset,
    /// `set_shape` — an explicit rounded rect at the item's own full
    /// extents (see [`shape_rect_for_crop`]), these four corner radii.
    Rounded { radii: [f32; 4] },
    /// `set_inherit_shape` — the parent window's own rounded box
    /// (geometry, corner rounding, rounding power).
    InheritWindow,
}

impl Default for HintShape {
    /// `Unset` — the "no shape hint at all" value, matching
    /// `hyprglass_item_v1`'s own fallback when neither `set_shape` nor
    /// `set_inherit_shape` has ever been called.
    fn default() -> Self {
        HintShape::Unset
    }
}

impl HintShape {
    /// A [`HintShape::Rounded`] with the same radius on all four corners —
    /// the common case for a rectangular overlay panel (a menu, a dialog),
    /// which has one caller-computed corner radius, not four independent
    /// ones.
    pub fn uniform_rounded(radius: f32) -> Self {
        HintShape::Rounded {
            radii: [radius, radius, radius, radius],
        }
    }
}

/// One item's full set of `hyprglass_item_v1` hints.
///
/// `preset: None` means "no preset hint" (sent as `unset_preset`) —
/// `set_preset`'s own doc already treats an empty/unrecognized name
/// identically to `unset_preset`, so this crate never needs to distinguish
/// "no hint" from "a hint the compositor chose to ignore".
///
/// `Default` (`preset: None`, `shape: HintShape::Unset`) is a legitimate,
/// inert value — a caller that wants "hints, but currently nothing to
/// hint" can use it — but it is never what makes hints stop being sent
/// altogether: that's `Option<&ItemHints>` being `None` one level up (see
/// `item::Item::sync_hints`'s doc), which is what
/// `components::glass_item::glass_item` (no hints at all) passes,
/// skipping the whole mechanism rather than sending this default value.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ItemHints {
    pub preset: Option<String>,
    pub shape: HintShape,
}

/// Resolves [`HintShape::Rounded`]'s implicit position/size — the item's
/// own full, *uncropped* extents (`full_width`×`full_height`, logical px)
/// — against an optional active crop (`crop_offset`, an
/// [`super::item::ItemCrop`]'s own `(offset_x, offset_y)`) into the literal
/// `(x, y, width, height)` argument tuple `hyprglass_item_v1.set_shape`
/// needs.
///
/// See the protocol XML's `set_shape` doc: a cropped item's `wl_subsurface`
/// only covers its *visible* sub-rect (`Item::set_crop` already narrows its
/// position/`wp_viewport` to that), but the shape hint still describes the
/// item's *full* box — the compositor's own blur-region clip (sized to the
/// same crop) is what actually keeps a scrolled-off capsule from
/// re-appearing outside its visible sub-rect, per that doc's own "so a
/// scrolled-off capsule keeps its full shape and the region clips it
/// flat". Since the subsurface's own local origin has shifted by
/// `crop_offset` away from the full box's origin, the full box's own
/// position *relative to that now-narrower subsurface* is `-crop_offset` —
/// hence the negation below, and why a top/left crop (a positive
/// `offset_x`/`offset_y`) yields a *negative* `x`/`y` here (the full box's
/// origin now sits above/left of the visible subsurface).
///
/// `crop_offset: None` (the common, uncropped case) resolves to `(0, 0,
/// full_width, full_height)` — the item's full box at its own origin,
/// unchanged.
#[cfg(any(test, target_os = "linux"))]
pub(super) fn shape_rect_for_crop(
    full_width: u32,
    full_height: u32,
    crop_offset: Option<(i32, i32)>,
) -> (f64, f64, f64, f64) {
    let (offset_x, offset_y) = crop_offset.unwrap_or((0, 0));
    (
        -f64::from(offset_x),
        -f64::from(offset_y),
        f64::from(full_width),
        f64::from(full_height),
    )
}

/// Which in-app overlay a compositor glass item's hint is being built for —
/// the three `OverlayGlass::Compositor` call sites that add hints
/// (`components::menu_button::menu_panel_surface`,
/// `components::feedback::dialog_panel_glass`,
/// `components::feedback::modal_overlay`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OverlayKind {
    Menu,
    Dialog,
    Scrim,
}

/// Which [`HintShape`] `kind` should hint, given its own corner `radius` —
/// a rectangular panel (menu/dialog) hints its own corner radius on all
/// four corners; the full-window scrim hints the parent window's own
/// rounded box instead (its own "radius" isn't a single number — see
/// `set_inherit_shape`'s doc — so `radius` is simply ignored for
/// [`OverlayKind::Scrim`]). Factored out and unit-tested here so this
/// mapping is asserted once rather than trusted at three call sites by
/// inspection.
pub(crate) fn overlay_hint_shape(kind: OverlayKind, radius: f32) -> HintShape {
    match kind {
        OverlayKind::Menu | OverlayKind::Dialog => HintShape::uniform_rounded(radius),
        OverlayKind::Scrim => HintShape::InheritWindow,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // -- shape_rect_for_crop ----------------------------------------------

    #[test]
    fn shape_rect_full_when_uncropped() {
        assert_eq!(shape_rect_for_crop(200, 80, None), (0.0, 0.0, 200.0, 80.0));
    }

    #[test]
    fn shape_rect_negates_a_left_crop_offset() {
        // A crop that eats 8px off the left, nothing off the top — the
        // exact scenario `registry.rs`'s own `item_crop_left_edge_inset`
        // test exercises for `wp_viewport`'s own source rect.
        assert_eq!(
            shape_rect_for_crop(200, 80, Some((8, 0))),
            (-8.0, 0.0, 200.0, 80.0)
        );
    }

    #[test]
    fn shape_rect_negates_a_top_crop_offset() {
        assert_eq!(
            shape_rect_for_crop(200, 80, Some((0, 12))),
            (0.0, -12.0, 200.0, 80.0)
        );
    }

    #[test]
    fn shape_rect_negates_both_axes_together() {
        assert_eq!(
            shape_rect_for_crop(200, 80, Some((8, 12))),
            (-8.0, -12.0, 200.0, 80.0)
        );
    }

    // -- HintShape ----------------------------------------------------------

    #[test]
    fn uniform_rounded_repeats_the_radius_on_every_corner() {
        assert_eq!(
            HintShape::uniform_rounded(12.0),
            HintShape::Rounded {
                radii: [12.0, 12.0, 12.0, 12.0]
            }
        );
    }

    #[test]
    fn hint_shape_default_is_unset() {
        assert_eq!(HintShape::default(), HintShape::Unset);
    }

    // -- overlay_hint_shape -------------------------------------------------

    #[test]
    fn menu_and_dialog_hint_their_own_uniform_radius() {
        assert_eq!(
            overlay_hint_shape(OverlayKind::Menu, 10.0),
            HintShape::uniform_rounded(10.0)
        );
        assert_eq!(
            overlay_hint_shape(OverlayKind::Dialog, 16.0),
            HintShape::uniform_rounded(16.0)
        );
    }

    #[test]
    fn scrim_always_hints_inherit_window_regardless_of_radius() {
        assert_eq!(
            overlay_hint_shape(OverlayKind::Scrim, 999.0),
            HintShape::InheritWindow
        );
    }

    // -- ItemHints ------------------------------------------------------------

    #[test]
    fn item_hints_default_has_no_preset_and_an_unset_shape() {
        let hints = ItemHints::default();
        assert_eq!(hints.preset, None);
        assert_eq!(hints.shape, HintShape::Unset);
    }
}
