//! A line of text cut with "…" to the width it gets, measured
//! with the real font, never splitting a grapheme.
//!
//! ```ignore
//! primitives::text_ellipsis(format!("Results for \"{query}\""), &theme)
//!     .tooltip_when_cut()
//! ```
//!
//! The whole text stays with the widget: operations see it uncut
//! (`Operation::text`), and `tooltip_when_cut` shows it on hover, only when
//! some of it is hidden. The cut is kept across frames and taken again only
//! when the text, the width, the font or the size change.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{tree, Operation, Tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Shell};
use iced::{Color, Element, Event, Font, Length, Rectangle, Size, Vector};

pub use crate::internal::text_fade::Cut;

use crate::components::tooltip::{tooltip, TooltipPosition};
use crate::internal::one_line::{one_line_with, WasCut};
use crate::theme::HyprnuxTheme;

/// The line's height over its font size by default, iced's own.
const LINE_HEIGHT: f32 = 1.3;

/// `content` on one line, cut with "…" where it no longer fits: body size
/// and font in the primary text colour, cut at the end, as wide as it is
/// given. See the builder's methods for the rest.
pub fn text_ellipsis(content: impl Into<String>, theme: &HyprnuxTheme) -> TextEllipsis<'_> {
    TextEllipsis {
        content: content.into(),
        size: theme.typography().body,
        font: theme.fonts().text,
        color: theme.text_primary(),
        cut: Cut::End,
        width: Length::Fill,
        line_height: LINE_HEIGHT,
        tooltip: false,
        theme,
    }
}

/// A [`text_ellipsis`] being built.
pub struct TextEllipsis<'t> {
    content: String,
    size: f32,
    font: Font,
    color: Color,
    cut: Cut,
    width: Length,
    line_height: f32,
    tooltip: bool,
    theme: &'t HyprnuxTheme,
}

impl TextEllipsis<'_> {
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    pub fn font(mut self, font: Font) -> Self {
        self.font = font;
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// Where the text goes when it does not fit: [`Cut::End`] by default,
    /// [`Cut::Middle`] for a path or a file name.
    pub fn cut(mut self, cut: Cut) -> Self {
        self.cut = cut;
        self
    }

    /// `Fill` (the default) takes the width given; `Shrink` is as wide as
    /// the text and cut only past the width given; `Fixed` is that wide.
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    /// The line's height over its font size: iced's own 1.3 by default,
    /// 1.0 for a label packed under an icon.
    pub fn line_height(mut self, line_height: f32) -> Self {
        self.line_height = line_height;
        self
    }

    /// The whole text in a tooltip on hover, only while some of it is cut.
    pub fn tooltip_when_cut(mut self) -> Self {
        self.tooltip = true;
        self
    }
}

impl<'a, Message: 'a> From<TextEllipsis<'_>> for Element<'a, Message> {
    fn from(text: TextEllipsis<'_>) -> Self {
        let line = one_line_with(
            text.content.clone(),
            text.size,
            text.font,
            text.line_height,
            text.color,
            text.cut,
            text.width,
        );
        if !text.tooltip {
            return line;
        }
        Element::new(WhenCut {
            content: tooltip(line, text.content, TooltipPosition::Top, text.theme),
        })
    }
}

/// A tooltip around a line that shows only while the line is cut.
struct WhenCut<'a, Message> {
    content: Element<'a, Message>,
}

/// Whether a line inside was cut, as it reports it.
#[derive(Default)]
struct FindCut(bool);

impl Operation for FindCut {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn custom(
        &mut self,
        _id: Option<&iced::widget::Id>,
        _bounds: Rectangle,
        state: &mut dyn std::any::Any,
    ) {
        if let Some(WasCut(cut)) = state.downcast_ref::<WasCut>() {
            self.0 |= cut;
        }
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for WhenCut<'_, Message> {
    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, operation);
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
        self.content.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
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
        self.content
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        let mut find = FindCut::default();
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, &mut find);
        if !find.0 {
            return None;
        }
        self.content
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::internal::test_support::renderer;

    const QUERY: &str = "Résultats pour \"visionneuse de photos et d'images RAW\"";

    /// `element` laid out in `width` px.
    fn laid_out(element: &mut Element<'static, ()>, width: f32) -> (Tree, layout::Node) {
        let mut tree = Tree::new(&*element);
        let node = element.as_widget_mut().layout(
            &mut tree,
            &renderer(),
            &layout::Limits::new(Size::ZERO, Size::new(width, 100.0)),
        );
        (tree, node)
    }

    /// What operations see: the text, and whether it was cut.
    #[derive(Default)]
    struct Seen(Vec<String>, bool);

    impl Operation for Seen {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }

        // font-scan-allow: `Operation::text`, the text handed to operations, not a text widget.
        fn text(&mut self, _id: Option<&iced::widget::Id>, _bounds: Rectangle, text: &str) {
            self.0.push(text.to_string());
        }

        fn custom(
            &mut self,
            _id: Option<&iced::widget::Id>,
            _bounds: Rectangle,
            state: &mut dyn std::any::Any,
        ) {
            if let Some(WasCut(cut)) = state.downcast_ref::<WasCut>() {
                self.1 |= cut;
            }
        }
    }

    fn seen(element: &mut Element<'static, ()>, tree: &mut Tree, node: &layout::Node) -> Seen {
        let mut seen = Seen::default();
        element
            .as_widget_mut()
            .operate(tree, Layout::new(node), &renderer(), &mut seen);
        seen
    }

    /// hyprnux-store's search title: cut in a narrow window, whole in a
    /// wide one, and operations see the whole text either way.
    #[test]
    fn the_line_is_cut_only_when_it_does_not_fit_and_keeps_its_whole_text() {
        crate::fonts::load_vendored_for_tests();
        let theme = HyprnuxTheme::new(true);
        for (width, cut) in [(280.0, true), (900.0, false)] {
            let mut line: Element<'static, ()> = text_ellipsis(QUERY, &theme).into();
            let (mut tree, node) = laid_out(&mut line, width);
            let seen = seen(&mut line, &mut tree, &node);
            assert_eq!(seen.0, [QUERY], "at {width} px");
            assert_eq!(seen.1, cut, "cut at {width} px");
        }
    }

    /// `Shrink` is as wide as the text, cut or not, never wider than the
    /// room; `Fill` takes the room.
    #[test]
    fn shrink_is_as_wide_as_the_text_up_to_the_room() {
        crate::fonts::load_vendored_for_tests();
        let theme = HyprnuxTheme::new(true);
        let width = |content: &str, mode: Length, room: f32| {
            let mut line: Element<'static, ()> = text_ellipsis(content, &theme).width(mode).into();
            laid_out(&mut line, room).1.size().width
        };
        let short = width("Photos", Length::Shrink, 900.0);
        assert!(short > 0.0 && short < 100.0, "{short}");
        let cut = width(QUERY, Length::Shrink, 280.0);
        assert!(cut > 240.0 && cut <= 280.0, "{cut}");
        assert_eq!(width("Photos", Length::Fill, 900.0), 900.0);
    }

    /// The tooltip shows on hover only while the line is cut.
    #[test]
    fn the_tooltip_shows_only_when_the_line_is_cut() {
        crate::fonts::load_vendored_for_tests();
        let theme = HyprnuxTheme::new(true);
        let tip_on_hover = |width: f32| {
            let mut line: Element<'static, ()> =
                text_ellipsis(QUERY, &theme).tooltip_when_cut().into();
            let (mut tree, node) = laid_out(&mut line, width);
            let inside = iced::Point::new(10.0, 5.0);
            let mut messages = Vec::new();
            line.as_widget_mut().update(
                &mut tree,
                &Event::Mouse(mouse::Event::CursorMoved { position: inside }),
                Layout::new(&node),
                mouse::Cursor::Available(inside),
                &renderer(),
                &mut iced::advanced::clipboard::Null,
                &mut Shell::new(&mut messages),
                &Rectangle::with_size(Size::new(width, 100.0)),
            );
            let shown = line
                .as_widget_mut()
                .overlay(
                    &mut tree,
                    Layout::new(&node),
                    &renderer(),
                    &Rectangle::with_size(Size::new(width, 100.0)),
                    Vector::ZERO,
                )
                .is_some();
            shown
        };
        assert!(tip_on_hover(280.0), "cut: the whole text on hover");
        assert!(!tip_on_hover(900.0), "whole: no tooltip");
    }
}
