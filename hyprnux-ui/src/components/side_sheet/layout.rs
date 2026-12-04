//! Where the panel sits in the area it covers.

use super::{SheetStyle, SheetWidth};
use iced::Size;

/// `clamp(area_w * fraction, min, max)`, never more than `area_w`; the
/// whole `area_w` below `full_below`.
pub(super) fn sheet_width(area_w: f32, width: SheetWidth, full_below: Option<f32>) -> f32 {
    if full_below.is_some_and(|below| area_w < below) {
        return area_w;
    }
    (area_w * width.fraction)
        .max(width.min)
        .min(width.max)
        .min(area_w)
}

/// The panel's rectangle inside an `area`: `(x, y, w, h)`. Flush/Drawer are
/// glued to the right edge at full height; floating styles keep `margin`
/// from the top, right and bottom edges (their width is the rule's width
/// minus the margin, or the area minus the margin on both sides when the
/// phone-like layout applies).
pub(super) fn panel_rect(
    area: Size,
    width: SheetWidth,
    full_below: Option<f32>,
    style: SheetStyle,
    margin: f32,
) -> (f32, f32, f32, f32) {
    let rule_w = sheet_width(area.width, width, full_below);
    if !style.floating() {
        return (area.width - rule_w, 0.0, rule_w, area.height);
    }
    let full = full_below.is_some_and(|below| area.width < below);
    let w = if full {
        area.width - 2.0 * margin
    } else {
        rule_w - margin
    }
    .max(0.0);
    let h = (area.height - 2.0 * margin).max(0.0);
    (area.width - margin - w, margin, w, h)
}
