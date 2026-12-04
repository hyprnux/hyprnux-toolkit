//! The registry's pure steps, with no `Item` or Wayland in them: where an
//! item sits and what of it shows, whether an overlay hides it, and which
//! items a new paint order restacks.

use iced::Rectangle;

use super::item::{ItemCrop, ItemGeometry};
use super::item_id::ItemId;

/// Pure ordering step behind `Registry::restack`: given this frame's paint
/// order and the compositor's last-applied stack order, returns the
/// adjacent `(below, above)` id pairs that need a fresh `place_above`
/// reissue, or `None` when `frame_order` matches `stack_order` exactly —
/// the no-op case `restack` itself relies on to skip Wayland requests on a
/// stable frame. Split out from `restack` so this ordering logic (no
/// `Item`/Wayland dependency at all) is unit-testable on its own, the same
/// way `item_crop` below is.
pub(super) fn restack_pairs<'a>(
    frame_order: &'a [ItemId],
    stack_order: &[ItemId],
) -> Option<Vec<(&'a ItemId, &'a ItemId)>> {
    if frame_order == stack_order {
        return None;
    }
    Some(
        frame_order
            .windows(2)
            .map(|pair| (&pair[0], &pair[1]))
            .collect(),
    )
}

/// Builds an [`ItemGeometry`] from a widget's laid-out `bounds`, which are
/// already in the parent's logical-pixel coordinate space — exactly what
/// `ItemGeometry::x/y/width/height` document themselves as holding (see
/// `item.rs`). **Do not scale these fields by `scale` here**: they feed
/// `wl_subsurface.set_position`/`wp_viewport.set_destination` directly
/// (`Item::create`), which take parent-surface-local logical coordinates,
/// and `ItemGeometry::physical_size()` is the one place `scale` is applied,
/// to size the backing wgpu texture. Scaling both here and there
/// mispositions and oversizes every item by the output's scale factor and
/// doubles that factor again for the texture.
pub(super) fn item_geometry(bounds: Rectangle, scale: f32) -> ItemGeometry {
    ItemGeometry {
        x: bounds.x.round() as i32,
        y: bounds.y.round() as i32,
        width: bounds.width.round().max(1.0) as u32,
        height: bounds.height.round().max(1.0) as u32,
        scale: scale as f64,
    }
}

/// Resolves `bounds`/`visible` (both in the same parent-logical coordinate
/// space `item_geometry` reads — see its doc) into an [`ItemCrop`], or
/// `None` when `visible` covers all of `bounds` (nothing to crop — the
/// common, non-clipped case). `buffer_size` is the item's own physical
/// texture size for this same `bounds`/`scale` (`ItemGeometry::physical_size()`),
/// used solely to clamp the source rect.
///
/// **Never skip this clamp**: `wp_viewport.set_source`'s buffer-space
/// source rect is `fixed` (physical pixels) per
/// `/usr/share/wayland-protocols/stable/viewporter/viewporter.xml`, and a
/// source rect even one pixel outside the buffer's real physical extent
/// raises the protocol's `out_of_buffer` error — which is **connection-fatal**
/// (kills every item's Wayland connection, not just this one), never just a
/// per-item failure. `.min(buf_w - src_x)`/`.max(1.0)` below keep the
/// computed source rect inside `[0, buf_w] × [0, buf_h]` unconditionally,
/// even under rounding — this is the one place that clamp happens; every
/// downstream call site (`Item::create`, `Item::set_crop`) trusts it and
/// sends the resulting rect as-is.
pub(super) fn item_crop(
    bounds: Rectangle,
    visible: Rectangle,
    scale: f32,
    buffer_size: (u32, u32),
) -> Option<ItemCrop> {
    let fully_visible = visible.x <= bounds.x
        && visible.y <= bounds.y
        && visible.x + visible.width >= bounds.x + bounds.width
        && visible.y + visible.height >= bounds.y + bounds.height;
    if fully_visible {
        return None;
    }

    let offset_x = (visible.x - bounds.x).max(0.0);
    let offset_y = (visible.y - bounds.y).max(0.0);
    let (buf_w, buf_h) = (buffer_size.0 as f64, buffer_size.1 as f64);

    let src_x = (offset_x as f64 * scale as f64).clamp(0.0, buf_w);
    let src_y = (offset_y as f64 * scale as f64).clamp(0.0, buf_h);
    let src_width = (visible.width as f64 * scale as f64)
        .min(buf_w - src_x)
        .max(1.0);
    let src_height = (visible.height as f64 * scale as f64)
        .min(buf_h - src_y)
        .max(1.0);

    Some(ItemCrop {
        offset_x: offset_x.round() as i32,
        offset_y: offset_y.round() as i32,
        width: visible.width.round().max(1.0) as u32,
        height: visible.height.round().max(1.0) as u32,
        src_x,
        src_y,
        src_width,
        src_height,
    })
}

/// Pure decision behind `Handle::is_occluded` — split out so it's
/// unit-testable with no registry/`ItemId`/Wayland dependency at all, the
/// same reasoning [`restack_pairs`]/[`item_crop`]'s own doc gives for being
/// free functions.
///
/// `item_bounds`/`item_order` are the glass item's own laid-out bounds this
/// frame and its `frame_order` index as of the last frame it actually took
/// the compositor path (`Entry::draw_order_index`) — `None` when it never
/// has (brand new this frame, or every prior frame was off-screen), in which
/// case it's never considered occluded: there is nothing yet to compare
/// against, and a wrong guess here only costs one needlessly-taken
/// compositor frame, not a correctness bug. `occluders_prev` is last
/// frame's accumulated `(bounds, mark_order)` pairs — see
/// `Registry::occluders_current`'s doc for what `mark_order` counts.
///
/// An item is occluded when some occluder's bounds intersect its own bounds
/// **and** that occluder was marked strictly *after* this item last drew
/// (`mark_order > item_order`) — i.e. the item sat underneath the overlay,
/// not inside it. An occluder marked *before* the item drew means the item
/// is nested inside that overlay's own content (drawn after the mark, see
/// [`super::occluder`](mod@super::occluder)'s doc) and is never affected by it, regardless of
/// whether their bounds happen to intersect.
pub(super) fn occludes(
    item_bounds: Rectangle,
    item_order: Option<usize>,
    occluders_prev: &[(Rectangle, usize)],
) -> bool {
    let Some(item_order) = item_order else {
        return false;
    };
    occluders_prev
        .iter()
        .any(|&(rect, mark_order)| mark_order > item_order && rect.intersects(&item_bounds))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(key: &'static str) -> ItemId {
        ItemId::from(key)
    }

    // --- item_crop -----------------------------------------------------

    #[test]
    fn item_crop_none_when_fully_visible() {
        let bounds = Rectangle::new(iced::Point::new(10.0, 10.0), iced::Size::new(100.0, 50.0));
        // `visible` strictly contains `bounds` — nothing to crop.
        let visible = Rectangle::new(iced::Point::new(0.0, 0.0), iced::Size::new(200.0, 200.0));
        assert_eq!(item_crop(bounds, visible, 1.0, (100, 50)), None);
    }

    #[test]
    fn item_crop_none_when_visible_matches_bounds_exactly() {
        let bounds = Rectangle::new(iced::Point::new(10.0, 10.0), iced::Size::new(100.0, 50.0));
        assert_eq!(item_crop(bounds, bounds, 1.0, (100, 50)), None);
    }

    #[test]
    fn item_crop_left_edge_inset() {
        // Item at (100, 50), 80x40 logical, clipped 8px from the left —
        // exactly the scenario from the position/crop desync review finding.
        let bounds = Rectangle::new(iced::Point::new(100.0, 50.0), iced::Size::new(80.0, 40.0));
        let visible = Rectangle::new(iced::Point::new(108.0, 50.0), iced::Size::new(72.0, 40.0));
        let crop = item_crop(bounds, visible, 1.0, (80, 40)).expect("partially visible");
        assert_eq!(crop.offset_x, 8);
        assert_eq!(crop.offset_y, 0);
        assert_eq!(crop.width, 72);
        assert_eq!(crop.height, 40);
        assert_eq!(crop.src_x, 8.0);
        assert_eq!(crop.src_y, 0.0);
        assert_eq!(crop.src_width, 72.0);
        assert_eq!(crop.src_height, 40.0);
    }

    #[test]
    fn item_crop_scales_source_rect_by_scale_factor() {
        let bounds = Rectangle::new(iced::Point::new(0.0, 0.0), iced::Size::new(50.0, 50.0));
        let visible = Rectangle::new(iced::Point::new(10.0, 0.0), iced::Size::new(40.0, 50.0));
        let crop = item_crop(bounds, visible, 2.0, (100, 100)).expect("partially visible");
        // Logical offset/size are unscaled...
        assert_eq!(crop.offset_x, 10);
        assert_eq!(crop.width, 40);
        // ...but the physical source rect fed to `wp_viewport.set_source`
        // is scaled into buffer-local pixels.
        assert_eq!(crop.src_x, 20.0);
        assert_eq!(crop.src_width, 80.0);
    }

    #[test]
    fn item_crop_clamps_source_rect_inside_buffer_extent() {
        // A generous `visible` rect (e.g. from rounding upstream) must never
        // push the source rect outside the buffer's real physical size —
        // `out_of_buffer` is connection-fatal for every item, not just this
        // one (see `item_crop`'s doc).
        let bounds = Rectangle::new(iced::Point::new(0.0, 0.0), iced::Size::new(50.0, 50.0));
        let visible = Rectangle::new(iced::Point::new(45.0, 45.0), iced::Size::new(20.0, 20.0));
        let crop = item_crop(bounds, visible, 1.0, (50, 50)).expect("partially visible");
        assert!(crop.src_x <= 50.0);
        assert!(crop.src_y <= 50.0);
        assert!(crop.src_x + crop.src_width <= 50.0 + f64::EPSILON);
        assert!(crop.src_y + crop.src_height <= 50.0 + f64::EPSILON);
    }

    // --- restack_pairs ---------------------------------------------------

    #[test]
    fn restack_pairs_none_when_order_unchanged() {
        let order = vec![id("a"), id("b"), id("c")];
        assert_eq!(restack_pairs(&order, &order), None);
    }

    #[test]
    fn restack_pairs_none_when_both_empty() {
        let order: Vec<ItemId> = Vec::new();
        assert_eq!(restack_pairs(&order, &order), None);
    }

    #[test]
    fn restack_pairs_adjacent_pairs_bottom_to_top() {
        let frame_order = vec![id("a"), id("b"), id("c")];
        let stack_order = vec![id("c"), id("b"), id("a")];
        let pairs = restack_pairs(&frame_order, &stack_order).expect("order changed");
        assert_eq!(pairs, vec![(&id("a"), &id("b")), (&id("b"), &id("c"))]);
    }

    #[test]
    fn restack_pairs_some_on_first_call_with_empty_stack() {
        let frame_order = vec![id("a"), id("b")];
        let stack_order: Vec<ItemId> = Vec::new();
        let pairs = restack_pairs(&frame_order, &stack_order).expect("first-ever frame");
        assert_eq!(pairs, vec![(&id("a"), &id("b"))]);
    }

    #[test]
    fn restack_pairs_single_item_has_no_pairs_but_still_signals_change() {
        let frame_order = vec![id("a")];
        let stack_order = vec![id("b")];
        let pairs = restack_pairs(&frame_order, &stack_order).expect("order changed");
        assert!(pairs.is_empty());
    }

    // --- occludes -----------------------------------------------

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rectangle {
        Rectangle::new(iced::Point::new(x, y), iced::Size::new(w, h))
    }

    #[test]
    fn occludes_false_with_no_occluders() {
        let item = rect(0.0, 0.0, 50.0, 50.0);
        assert!(!occludes(item, Some(2), &[]));
    }

    #[test]
    fn occludes_false_when_item_has_never_drawn() {
        // No prior `draw_order_index` at all — nothing to compare against.
        let item = rect(0.0, 0.0, 50.0, 50.0);
        let occluders = vec![(rect(0.0, 0.0, 100.0, 100.0), 0)];
        assert!(!occludes(item, None, &occluders));
    }

    #[test]
    fn occludes_true_when_intersecting_and_drawn_after_the_item() {
        // The item drew 3rd (index 2) last frame; the overlay marked its
        // occlusion after 5 items had drawn (index 5) — the item is
        // underneath it.
        let item = rect(10.0, 10.0, 40.0, 40.0);
        let occluders = vec![(rect(0.0, 0.0, 100.0, 100.0), 5)];
        assert!(occludes(item, Some(2), &occluders));
    }

    #[test]
    fn occludes_false_when_bounds_do_not_intersect() {
        let item = rect(0.0, 0.0, 10.0, 10.0);
        let occluders = vec![(rect(500.0, 500.0, 100.0, 100.0), 5)];
        assert!(!occludes(item, Some(2), &occluders));
    }

    #[test]
    fn occludes_false_for_an_item_nested_inside_the_overlay() {
        // The occluder mark was recorded at index 1 (only 1 item had drawn
        // when the overlay's own content started); the item itself drew at
        // index 3 — *after* the mark, i.e. it's part of the overlay's own
        // content, not something underneath it, even though their bounds
        // overlap.
        let item = rect(10.0, 10.0, 40.0, 40.0);
        let occluders = vec![(rect(0.0, 0.0, 100.0, 100.0), 1)];
        assert!(!occludes(item, Some(3), &occluders));
    }

    #[test]
    fn occludes_false_at_equal_order() {
        // Defensive: an occluder marked at exactly the item's own index
        // (not expected to occur in practice — an item and an occluder mark
        // never share one `Handle::visible` call) must not read as
        // "occluded" — the rule is strictly-after, not after-or-equal.
        let item = rect(0.0, 0.0, 50.0, 50.0);
        let occluders = vec![(rect(0.0, 0.0, 100.0, 100.0), 2)];
        assert!(!occludes(item, Some(2), &occluders));
    }
}
