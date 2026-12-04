//! `caption_actions_bar` — a caption with its actions flush right, that
//! folds when the width runs out (a section's "pending changes" footer
//! in a narrow side sheet keeps its Save button inside the section).
//!
//! ```ignore
//! components::caption_actions_bar(
//!     primitives::caption("Applies to every account on this computer.", theme),
//!     vec![undo_button, save_button],   // source order: the main action last
//!     theme,
//! )
//! ```
//!
//! The actions keep their natural size, `spacing().sm` apart. Three
//! layouts, the first that fits:
//! 1. **One line**: the caption at the left, the actions flush right, all
//!    centered vertically — exactly `row![caption, Space::Fill, actions]
//!    .spacing(sm).align_y(Center)`.
//! 2. **Caption above**: the caption across the whole width (wrapping),
//!    the actions on one line under it, flush right.
//! 3. **Stacked**: when even the actions alone don't fit, each on its own
//!    line under the caption, flush right, in source order (the main
//!    action last, as `dialog_actions`' right-aligned style orders them).
//!
//! No stock iced layout decides from its content's width: `Row` gives its
//! first child the whole width, and `Row::wrap` aligns against its own
//! intrinsic width, so the actions wouldn't end flush right.

use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{layout, mouse, overlay, renderer, Clipboard, Layout, Shell, Widget};
use iced::{Element, Event, Length, Point, Rectangle, Size, Vector};

use crate::theme::HyprnuxTheme;

/// A caption and its actions — see this module's doc.
pub fn caption_actions_bar<'a, Message: 'a>(
    caption: impl Into<Element<'a, Message>>,
    actions: Vec<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let mut children = Vec::with_capacity(actions.len() + 1);
    children.push(caption.into());
    children.extend(actions);
    Element::new(CaptionActionsBar {
        children,
        gap: theme.spacing().sm,
    })
}

/// Which of the three layouts [`arrange`] picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fold {
    OneLine,
    CaptionAbove,
    Stacked,
}

/// Where everything goes: the fold, the caption's and each action's
/// top-left corner, and the bar's height.
#[derive(Debug, Clone, PartialEq)]
struct Arrangement {
    fold: Fold,
    caption: Point,
    actions: Vec<Point>,
    height: f32,
}

/// The pure placement. `caption` is the caption's size on one line at its
/// natural width, `caption_wrapped(width)` its size when wrapped to
/// `width` (only asked for when the one-line layout doesn't fit),
/// `actions` their natural sizes.
fn arrange(
    width: f32,
    caption: Size,
    caption_wrapped: impl FnOnce(f32) -> Size,
    actions: &[Size],
    gap: f32,
) -> Arrangement {
    let actions_width =
        actions.iter().map(|a| a.width).sum::<f32>() + gap * actions.len().saturating_sub(1) as f32;
    let actions_height = actions.iter().fold(0.0_f32, |h, a| h.max(a.height));
    let lead = if actions.is_empty() { 0.0 } else { gap };

    // A row of actions starting at `y`, flush right, each centered in
    // `line_height`.
    let action_row = |y: f32, line_height: f32| {
        let mut x = width - actions_width;
        actions
            .iter()
            .map(|a| {
                let at = Point::new(x, y + (line_height - a.height) / 2.0);
                x += a.width + gap;
                at
            })
            .collect::<Vec<_>>()
    };

    if caption.width + lead + actions_width <= width {
        let height = caption.height.max(actions_height);
        return Arrangement {
            fold: Fold::OneLine,
            caption: Point::new(0.0, (height - caption.height) / 2.0),
            actions: action_row(0.0, height),
            height,
        };
    }

    let wrapped = caption_wrapped(width);
    let top = if actions.is_empty() {
        wrapped.height
    } else {
        wrapped.height + gap
    };
    if actions_width <= width {
        return Arrangement {
            fold: Fold::CaptionAbove,
            caption: Point::ORIGIN,
            actions: action_row(top, actions_height),
            height: top + actions_height,
        };
    }

    let mut y = top;
    let stacked = actions
        .iter()
        .map(|a| {
            let at = Point::new(width - a.width, y);
            y += a.height + gap;
            at
        })
        .collect();
    Arrangement {
        fold: Fold::Stacked,
        caption: Point::ORIGIN,
        actions: stacked,
        height: y - gap,
    }
}

struct CaptionActionsBar<'a, Message> {
    /// The caption, then the actions.
    children: Vec<Element<'a, Message>>,
    gap: f32,
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for CaptionActionsBar<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        self.children.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.children);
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
        let natural = layout::Limits::new(Size::ZERO, Size::INFINITE);
        let (caption, actions) = self.children.split_at_mut(1);
        let (caption_state, action_states) = tree.children.split_at_mut(1);
        let caption = &mut caption[0];
        let caption_state = &mut caption_state[0];

        let action_nodes: Vec<layout::Node> = actions
            .iter_mut()
            .zip(action_states.iter_mut())
            .map(|(action, state)| action.as_widget_mut().layout(state, renderer, &natural))
            .collect();
        let action_sizes: Vec<Size> = action_nodes.iter().map(|n| n.size()).collect();

        let one_line = caption
            .as_widget_mut()
            .layout(caption_state, renderer, &natural);
        let natural_width =
            one_line.size().width + action_sizes.iter().map(|a| a.width + self.gap).sum::<f32>();
        let width = match limits.max().width {
            w if w.is_finite() => w,
            _ => natural_width,
        };

        let mut wrapped = None;
        let arrangement = arrange(
            width,
            one_line.size(),
            |width| {
                let node = caption.as_widget_mut().layout(
                    caption_state,
                    renderer,
                    &layout::Limits::new(Size::ZERO, Size::new(width, f32::INFINITY)),
                );
                let size = node.size();
                wrapped = Some(node);
                size
            },
            &action_sizes,
            self.gap,
        );
        let caption_node = wrapped.unwrap_or(one_line);

        let mut nodes = Vec::with_capacity(action_nodes.len() + 1);
        nodes.push(caption_node.move_to(arrangement.caption));
        nodes.extend(
            action_nodes
                .into_iter()
                .zip(&arrangement.actions)
                .map(|(node, &at)| node.move_to(at)),
        );
        layout::Node::with_children(Size::new(width, arrangement.height), nodes)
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
            self.children
                .iter_mut()
                .zip(&mut tree.children)
                .zip(layout.children())
                .for_each(|((child, state), layout)| {
                    child
                        .as_widget_mut()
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
        for ((child, state), layout) in self
            .children
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            child.as_widget_mut().update(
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
        self.children
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((child, state), layout)| {
                child
                    .as_widget()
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
        for ((child, state), layout) in self
            .children
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
        {
            child
                .as_widget()
                .draw(state, renderer, theme, style, layout, cursor, viewport);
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
            &mut self.children,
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

    const GAP: f32 = 12.0;
    const CAPTION: Size = Size::new(300.0, 16.0);
    const UNDO: Size = Size::new(190.0, 32.0);
    const SAVE: Size = Size::new(110.0, 32.0);

    /// The caption wrapped to `width`: a line of 16px per 300px of text.
    fn wrapped(width: f32) -> Size {
        let lines = (CAPTION.width / width).ceil();
        Size::new(CAPTION.width.min(width), 16.0 * lines)
    }

    #[test]
    fn a_wide_bar_is_one_line_with_the_actions_flush_right_and_centered() {
        let a = arrange(900.0, CAPTION, wrapped, &[UNDO, SAVE], GAP);
        assert_eq!(a.fold, Fold::OneLine);
        assert_eq!(a.height, 32.0);
        assert_eq!(a.caption, Point::new(0.0, 8.0));
        assert_eq!(a.actions[1].x + SAVE.width, 900.0, "Save ends at the edge");
        assert_eq!(a.actions[0].x + UNDO.width + GAP, a.actions[1].x);
        assert_eq!(a.actions[0].y, 0.0);
    }

    #[test]
    fn exactly_enough_room_still_fits_on_one_line() {
        let width = CAPTION.width + GAP + UNDO.width + GAP + SAVE.width;
        assert_eq!(
            arrange(width, CAPTION, wrapped, &[UNDO, SAVE], GAP).fold,
            Fold::OneLine
        );
        assert_eq!(
            arrange(width - 1.0, CAPTION, wrapped, &[UNDO, SAVE], GAP).fold,
            Fold::CaptionAbove
        );
    }

    #[test]
    fn a_narrower_bar_puts_the_caption_above_the_actions() {
        let a = arrange(440.0, CAPTION, wrapped, &[UNDO, SAVE], GAP);
        assert_eq!(a.fold, Fold::CaptionAbove);
        assert_eq!(a.caption, Point::ORIGIN);
        assert_eq!(a.actions[0].y, 16.0 + GAP);
        assert_eq!(a.actions[1].x + SAVE.width, 440.0);
        assert_eq!(a.height, 16.0 + GAP + 32.0);
    }

    #[test]
    fn actions_that_do_not_fit_side_by_side_stack_flush_right_in_order() {
        let a = arrange(250.0, CAPTION, wrapped, &[UNDO, SAVE], GAP);
        assert_eq!(a.fold, Fold::Stacked);
        let caption_height = wrapped(250.0).height;
        assert_eq!(
            a.actions[0],
            Point::new(250.0 - UNDO.width, caption_height + GAP)
        );
        assert_eq!(
            a.actions[1],
            Point::new(250.0 - SAVE.width, caption_height + GAP + UNDO.height + GAP)
        );
        assert_eq!(a.height, caption_height + GAP + 32.0 + GAP + 32.0);
    }

    #[test]
    fn a_bar_without_actions_is_just_its_caption() {
        let a = arrange(900.0, CAPTION, wrapped, &[], GAP);
        assert_eq!(a.fold, Fold::OneLine);
        assert_eq!(a.height, CAPTION.height);
        let a = arrange(200.0, CAPTION, wrapped, &[], GAP);
        assert_eq!(a.fold, Fold::CaptionAbove);
        assert_eq!(a.height, wrapped(200.0).height);
    }
}
