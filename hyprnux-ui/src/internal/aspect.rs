//! A box of a fixed aspect ratio: as wide as it is given, as tall
//! as the ratio makes it, its content laid out at exactly that size. So an
//! image slot keeps one shape while it loads, once loaded and when it
//! fails, and the page around it never moves.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Shell};
use iced::{Element, Event, Length, Rectangle, Size, Vector};

/// `content` in a box `ratio` (width / height) wide for its height: the
/// largest such box that fits what it is given, its full width unless a
/// bounded height is the tighter (a banner in a fixed-height row). With
/// neither bounded it is empty.
pub(crate) fn with_aspect<'a, Message: 'a>(
    ratio: f32,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(Aspect {
        ratio: if ratio.is_finite() && ratio > 0.0 {
            ratio
        } else {
            1.0
        },
        content: content.into(),
    })
}

/// The largest box of `ratio` inside `max`.
fn sized(ratio: f32, max: Size) -> Size {
    let from_width = max
        .width
        .is_finite()
        .then(|| Size::new(max.width, max.width / ratio));
    let from_height = max
        .height
        .is_finite()
        .then(|| Size::new(max.height * ratio, max.height));
    match (from_width, from_height) {
        (Some(wide), Some(tall)) if wide.height > tall.height => tall,
        (Some(wide), _) => wide,
        (None, Some(tall)) => tall,
        (None, None) => Size::ZERO,
    }
}

struct Aspect<'a, Message> {
    ratio: f32,
    content: Element<'a, Message>,
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Aspect<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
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
        let size = sized(self.ratio, limits.max());
        let content = self.content.as_widget_mut().layout(
            &mut tree.children[0],
            renderer,
            &layout::Limits::new(size, size),
        );
        layout::Node::with_children(size, vec![content])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        if let Some(content) = layout.children().next() {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                content,
                renderer,
                operation,
            );
        }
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
        if let Some(content) = layout.children().next() {
            self.content.as_widget_mut().update(
                &mut tree.children[0],
                event,
                content,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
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
        if let Some(content) = layout.children().next() {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                content,
                cursor,
                viewport,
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
        layout
            .children()
            .next()
            .map(|content| {
                self.content.as_widget().mouse_interaction(
                    &tree.children[0],
                    content,
                    cursor,
                    viewport,
                    renderer,
                )
            })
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
        let content = layout.children().next()?;
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            content,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_takes_the_width_and_the_ratios_height() {
        assert_eq!(
            sized(16.0 / 9.0, Size::new(320.0, 1000.0)),
            Size::new(320.0, 180.0)
        );
        assert_eq!(
            sized(1.0, Size::new(f32::INFINITY, 90.0)),
            Size::new(90.0, 90.0)
        );
        assert_eq!(sized(2.0, Size::INFINITE), Size::ZERO);
        // A fixed-height parent: the height bounds the box, never overflowed.
        assert_eq!(
            sized(16.0 / 9.0, Size::new(800.0, 180.0)),
            Size::new(320.0, 180.0)
        );
    }
}
