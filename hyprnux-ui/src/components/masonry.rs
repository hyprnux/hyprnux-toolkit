//! Masonry layout: flows a page's cards into as many columns as fit.
//!
//! See [`masonry`]. The placement math lives in the pure [`place`] function
//! so it can be unit-tested without a renderer.

use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{layout, mouse, overlay, renderer, Clipboard, Layout, Shell, Widget};
use iced::{Element, Event, Length, Point, Rectangle, Size, Vector};

use crate::theme::HyprnuxTheme;

/// Flow `items` into several columns, like a masonry / Pinterest grid.
///
/// The column count is "as many columns of at least `min_column_width` as
/// fit, up to `max_columns`": `n = clamp(floor((W + g) / (min + g)), 1,
/// max_columns)` for an available width `W` and gap `g = spacing.lg` (also
/// used vertically between stacked items). Every item is laid out at the
/// column width, then placed greedily, in item order, into the currently
/// shortest column (ties go to the leftmost). Reading order is therefore
/// preserved as far as greedy placement allows.
///
/// The widget tree order (hence Tab order) is always item order, and the
/// per-item widget state survives a column-count change: the tree is the
/// same, only positions move. Below `2 * min_column_width + gap` there is a
/// single column, which renders exactly like a stacked `column!` with
/// `spacing.lg` — so a narrow window is unchanged.
pub fn masonry<'a, Message: 'a>(
    items: Vec<Element<'a, Message>>,
    min_column_width: f32,
    max_columns: usize,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    Element::new(Masonry {
        items,
        min_column_width,
        max_columns,
        gap: theme.spacing().lg,
    })
}

/// Result of [`place`]: column geometry plus one `(x, y)` per item.
#[derive(Debug, Clone, PartialEq)]
struct Placement {
    columns: usize,
    column_width: f32,
    positions: Vec<(f32, f32)>,
    height: f32,
}

/// Column count and column width for an available `width`.
fn columns_for(width: f32, min_column_width: f32, max_columns: usize, gap: f32) -> (usize, f32) {
    let fit = ((width + gap) / (min_column_width + gap)).floor();
    let n = (fit.max(1.0) as usize).clamp(1, max_columns.max(1));
    let column_width = (width - gap * (n - 1) as f32) / n as f32;
    (n, column_width)
}

/// Greedy masonry placement of items of the given `heights` (already laid
/// out at the column width), in item order, into the shortest column.
fn place(
    heights: &[f32],
    width: f32,
    min_column_width: f32,
    max_columns: usize,
    gap: f32,
) -> Placement {
    let (columns, column_width) = columns_for(width, min_column_width, max_columns, gap);
    // `None` = empty column (no gap before the first item).
    let mut bottoms: Vec<Option<f32>> = vec![None; columns];
    let mut positions = Vec::with_capacity(heights.len());

    for &h in heights {
        let shortest = bottoms
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                a.unwrap_or(0.0)
                    .partial_cmp(&b.unwrap_or(0.0))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|(i, _)| i)
            .unwrap_or(0);
        let y = bottoms[shortest].map_or(0.0, |b| b + gap);
        positions.push((shortest as f32 * (column_width + gap), y));
        bottoms[shortest] = Some(y + h);
    }

    let height = bottoms.iter().flatten().fold(0.0_f32, |m, b| m.max(*b));
    Placement {
        columns,
        column_width,
        positions,
        height,
    }
}

struct Masonry<'a, Message> {
    items: Vec<Element<'a, Message>>,
    min_column_width: f32,
    max_columns: usize,
    gap: f32,
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Masonry<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        self.items.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.items);
    }

    fn size(&self) -> Size<Length> {
        Size {
            width: Length::Fill,
            height: Length::Shrink,
        }
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        // Unbounded (inside a shrink-width row, say): one column at the
        // minimum width rather than infinitely wide columns.
        let width = match limits.max().width {
            w if w.is_finite() => w,
            _ => self.min_column_width,
        };
        let (_, column_width) =
            columns_for(width, self.min_column_width, self.max_columns, self.gap);
        let child_limits = layout::Limits::new(Size::ZERO, Size::new(column_width, f32::INFINITY));

        let nodes: Vec<layout::Node> = self
            .items
            .iter_mut()
            .zip(&mut tree.children)
            .map(|(item, state)| item.as_widget_mut().layout(state, renderer, &child_limits))
            .collect();

        let heights: Vec<f32> = nodes.iter().map(|n| n.size().height).collect();
        let placement = place(
            &heights,
            width,
            self.min_column_width,
            self.max_columns,
            self.gap,
        );

        let children = nodes
            .into_iter()
            .zip(&placement.positions)
            .map(|(node, &(x, y))| node.move_to(Point::new(x, y)))
            .collect();

        layout::Node::with_children(Size::new(width, placement.height), children)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            self.items
                .iter_mut()
                .zip(&mut tree.children)
                .zip(layout.children())
                .for_each(|((item, state), layout)| {
                    item.as_widget_mut()
                        .operate(state, layout, renderer, operation);
                });
        });
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        for ((item, state), layout) in self
            .items
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            item.as_widget_mut().update(
                state, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.items
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((item, state), layout)| {
                item.as_widget()
                    .mouse_interaction(state, layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        if let Some(viewport) = layout.bounds().intersection(viewport) {
            for ((item, state), layout) in self
                .items
                .iter()
                .zip(&tree.children)
                .zip(layout.children())
                .filter(|(_, layout)| layout.bounds().intersects(&viewport))
            {
                item.as_widget()
                    .draw(state, renderer, theme, style, layout, cursor, &viewport);
            }
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        overlay::from_children(
            &mut self.items,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: f32 = 360.0;
    const GAP: f32 = 24.0;

    fn p(heights: &[f32], width: f32, max: usize) -> Placement {
        place(heights, width, MIN, max, GAP)
    }

    #[test]
    fn one_column_below_two_columns_threshold() {
        let w = 2.0 * MIN + GAP - 1.0;
        let r = p(&[100.0, 50.0, 70.0], w, 3);
        assert_eq!(r.columns, 1);
        assert_eq!(r.column_width, w);
        assert_eq!(r.positions, vec![(0.0, 0.0), (0.0, 124.0), (0.0, 198.0)]);
        assert_eq!(r.height, 100.0 + 50.0 + 70.0 + 2.0 * GAP);
    }

    #[test]
    fn narrower_than_min_is_one_column() {
        let r = p(&[10.0], 200.0, 3);
        assert_eq!(r.columns, 1);
        assert_eq!(r.column_width, 200.0);
    }

    #[test]
    fn two_and_three_columns_at_threshold() {
        let w2 = 2.0 * MIN + GAP;
        let r = p(&[10.0, 10.0], w2, 3);
        assert_eq!(r.columns, 2);
        assert_eq!(r.column_width, MIN);
        assert_eq!(r.positions[1], (MIN + GAP, 0.0));

        let w3 = 3.0 * MIN + 2.0 * GAP;
        let r = p(&[10.0, 10.0, 10.0], w3, 3);
        assert_eq!(r.columns, 3);
        assert_eq!(r.column_width, MIN);
        assert_eq!(r.positions[2], (2.0 * (MIN + GAP), 0.0));
    }

    #[test]
    fn max_columns_caps_and_zero_means_one() {
        let w = 5.0 * MIN + 4.0 * GAP;
        assert_eq!(p(&[1.0], w, 3).columns, 3);
        assert_eq!(p(&[1.0], w, 0).columns, 1);
    }

    #[test]
    fn greedy_shortest_column_with_tall_first_item() {
        let r = p(&[300.0, 100.0, 100.0, 100.0], 2.0 * MIN + GAP, 2);
        let x1 = MIN + GAP;
        assert_eq!(r.positions[0], (0.0, 0.0));
        assert_eq!(r.positions[1], (x1, 0.0));
        assert_eq!(r.positions[2], (x1, 124.0));
        assert_eq!(r.positions[3], (x1, 248.0));
        assert_eq!(r.height, 348.0);
    }

    #[test]
    fn ties_go_left() {
        let r = p(&[100.0, 100.0, 50.0], 2.0 * MIN + GAP, 2);
        // After two equal items both columns end at 100: third goes left.
        assert_eq!(r.positions[2], (0.0, 124.0));
    }

    #[test]
    fn zero_items_have_zero_height() {
        let r = p(&[], 1000.0, 3);
        assert_eq!(r.height, 0.0);
        assert!(r.positions.is_empty());
    }
}
