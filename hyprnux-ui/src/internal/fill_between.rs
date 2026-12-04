//! A column whose middle child gets the height its header and footer
//! leave: the gallery viewer's picture shrinks on a short window
//! and the caption under it always shows. iced's own `column` lays its
//! children out in order, so a middle child as tall as the window would
//! push the footer out of it.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Shell};
use iced::{Element, Event, Length, Point, Rectangle, Size, Vector};

/// `header`, `middle` and `footer` (if any) stacked with `spacing`, as tall
/// as they are, at most the height given less `reserve`: `header` and
/// `footer` are measured first and `middle` gets the rest. `reserve` keeps
/// that much of the height clear (a margin around a dialog).
pub(crate) fn fill_between<'a, Message: 'a>(
    header: impl Into<Element<'a, Message>>,
    middle: impl Into<Element<'a, Message>>,
    footer: Option<Element<'a, Message>>,
    spacing: f32,
    reserve: f32,
) -> Element<'a, Message> {
    let mut children = vec![header.into(), middle.into()];
    children.extend(footer);
    Element::new(FillBetween {
        children,
        spacing,
        reserve,
    })
}

struct FillBetween<'a, Message> {
    /// Header, middle, then the footer if there is one.
    children: Vec<Element<'a, Message>>,
    spacing: f32,
    reserve: f32,
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for FillBetween<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        self.children.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.children);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let max = limits.max();
        let height = (max.height - self.reserve).max(0.0);
        let gaps = self.spacing * self.children.len().saturating_sub(1) as f32;
        let has_footer = self.children.len() > 2;
        let mut lay = |index: usize, max_height: f32| {
            self.children[index].as_widget_mut().layout(
                &mut tree.children[index],
                renderer,
                &layout::Limits::new(Size::ZERO, Size::new(max.width, max_height)),
            )
        };
        let header = lay(0, height);
        let footer = has_footer.then(|| lay(2, height));
        let footer_height = footer.as_ref().map_or(0.0, |node| node.size().height);
        let left = (height - header.size().height - footer_height - gaps).max(0.0);
        let middle = lay(1, left);

        let mut nodes = vec![header, middle];
        nodes.extend(footer);
        let mut y = 0.0;
        let mut width: f32 = 0.0;
        for node in &mut nodes {
            *node = node.clone().move_to(Point::new(0.0, y));
            y += node.size().height + self.spacing;
            width = width.max(node.size().width);
        }
        let width = if max.width.is_finite() {
            max.width
        } else {
            width
        };
        layout::Node::with_children(Size::new(width, (y - self.spacing).max(0.0)), nodes)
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
            for ((child, state), layout) in self
                .children
                .iter_mut()
                .zip(&mut tree.children)
                .zip(layout.children())
            {
                child
                    .as_widget_mut()
                    .operate(state, layout, renderer, operation);
            }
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
    use iced::widget::Space;

    /// A 400 px tall slot, 40 px reserved, a 50 px header, a 30 px footer
    /// and 10 px gaps: the middle gets 400 - 40 - 50 - 30 - 20 = 260 px,
    /// and the footer sits at the bottom of what is left.
    #[test]
    fn the_middle_gets_what_header_and_footer_leave() {
        let renderer = crate::internal::test_support::renderer();
        let mut column: Element<'_, ()> = fill_between(
            Space::new().width(Length::Fill).height(50.0),
            Space::new().width(Length::Fill).height(Length::Fill),
            Some(Space::new().width(Length::Fill).height(30.0).into()),
            10.0,
            40.0,
        );
        let mut tree = Tree::new(&column);
        let node = column.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(600.0, 400.0)),
        );
        let children: Vec<_> = node.children().iter().map(|n| n.bounds()).collect();
        assert_eq!(children[1].height, 260.0);
        assert_eq!(children[2].y, 50.0 + 10.0 + 260.0 + 10.0);
        assert_eq!(node.size(), Size::new(600.0, 360.0));
    }
}
