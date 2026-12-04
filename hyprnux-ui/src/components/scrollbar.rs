use iced::widget::scrollable;
use iced::{Element, Length};

use crate::theme::HyprnuxTheme;

/// 10px hit target containing a 6px visual scroller — see
/// `HyprnuxTheme::scrollbar_style`'s doc comment for why "widens on hover"
/// is approximated with fixed geometry.
/// The rail's width (px) and its margin either side.
const BAR_WIDTH: f32 = 10.0;
const BAR_MARGIN: f32 = 2.0;

/// The room (px) a vertical scrollbar takes at its scrollable's trailing
/// edge, rail and margins: what the window controls in the right corner
/// stay clear of.
pub(crate) const BAR_ROOM: f32 = BAR_WIDTH + 2.0 * BAR_MARGIN;

pub(crate) fn bar() -> scrollable::Scrollbar {
    scrollable::Scrollbar::new()
        .width(BAR_WIDTH)
        .scroller_width(6.0)
        .margin(BAR_MARGIN)
}

/// Vertical scrollable with glass-themed scrollbar.
pub fn themed_scrollable<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let scroll_style = theme.scrollbar_style();
    scrollable(content)
        .direction(scrollable::Direction::Vertical(bar()))
        .style(scroll_style)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// [`themed_scrollable`], with an explicit widget id — for a caller that
/// needs to scroll this scrollable into a particular position later (e.g.
/// `iced::widget::operation::scroll_to`, to bring an inline form below the
/// fold into view after a validation error). See `layout::PageOptions::id`,
/// the intended caller.
pub fn themed_scrollable_with_id<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    id: iced::widget::Id,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let scroll_style = theme.scrollbar_style();
    scrollable(content)
        .direction(scrollable::Direction::Vertical(bar()))
        .style(scroll_style)
        .width(Length::Fill)
        .height(Length::Fill)
        .id(id)
        .into()
}

/// [`themed_scrollable_with_id`], publishing `on_scroll(viewport)` each
/// time it scrolls: for a caller that loads only what is in view (a long
/// grid of thumbnails) and needs to know where the view is.
pub fn themed_scrollable_with_id_on_scroll<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    id: iced::widget::Id,
    on_scroll: impl Fn(scrollable::Viewport) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let scroll_style = theme.scrollbar_style();
    scrollable(content)
        .direction(scrollable::Direction::Vertical(bar()))
        .style(scroll_style)
        .width(Length::Fill)
        .height(Length::Fill)
        .id(id)
        .on_scroll(on_scroll)
        .into()
}

/// Horizontal scrollable with glass-themed scrollbar.
pub fn themed_scrollable_horizontal<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let scroll_style = theme.scrollbar_style();
    scrollable(content)
        .direction(scrollable::Direction::Horizontal(bar()))
        .style(scroll_style)
        .width(Length::Fill)
        .into()
}

/// The task that reads where the scrollable `id` is scrolled to and sends
/// `on_read(Some(offset))`, or `on_read(None)` when no scrollable has that
/// id on screen. For an app that restores a page's scroll when
/// the user goes Back: read it as the page is left, keep it in the history
/// entry, then hand it to `iced::widget::operation::scroll_to(id, offset)`
/// once the page is shown again. For a scrollable anchored at its start
/// (the default): one anchored at its end (`anchor_bottom`) reports its
/// offset from the end, which `scroll_to` would read from the start.
pub fn scroll_offset<Message: Send + 'static>(
    id: impl Into<iced::widget::Id>,
    on_read: impl Fn(Option<scrollable::AbsoluteOffset>) -> Message + Send + 'static,
) -> iced::Task<Message> {
    iced::advanced::widget::operate(ReadOffset {
        id: id.into(),
        offset: None,
    })
    .map(on_read)
}

/// [`scroll_offset`]'s operation: the offset of the scrollable with `id`.
struct ReadOffset {
    id: iced::widget::Id,
    offset: Option<scrollable::AbsoluteOffset>,
}

impl iced::advanced::widget::Operation<Option<scrollable::AbsoluteOffset>> for ReadOffset {
    fn traverse(
        &mut self,
        operate: &mut dyn FnMut(
            &mut dyn iced::advanced::widget::Operation<Option<scrollable::AbsoluteOffset>>,
        ),
    ) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        id: Option<&iced::widget::Id>,
        _bounds: iced::Rectangle,
        _content_bounds: iced::Rectangle,
        translation: iced::Vector,
        _state: &mut dyn iced::advanced::widget::operation::Scrollable,
    ) {
        if id == Some(&self.id) {
            self.offset = Some(scrollable::AbsoluteOffset {
                x: translation.x,
                y: translation.y,
            });
        }
    }

    fn finish(
        &self,
    ) -> iced::advanced::widget::operation::Outcome<Option<scrollable::AbsoluteOffset>> {
        // `None` too is an answer: the caller learns the id is not shown.
        iced::advanced::widget::operation::Outcome::Some(self.offset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::layout::{self, Layout};
    use iced::advanced::widget::{Operation, Tree};
    use iced::widget::{column, Space};
    use iced::Size;

    /// The offset a scrollable reports after a scroll, and `None` for an
    /// id nothing has.
    #[test]
    fn the_offset_is_read_back_and_an_unknown_id_is_none() {
        let renderer = crate::internal::test_support::renderer();
        let mut element: Element<'_, ()> =
            scrollable(column![Space::new().width(Length::Fill).height(2000.0)])
                .id(iced::widget::Id::new("page"))
                .height(300.0)
                .into();
        let mut tree = Tree::new(&element);
        let node = element.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(400.0, 1000.0)),
        );
        let root = Layout::new(&node);
        let mut scroll = iced::advanced::widget::operation::scrollable::scroll_to::<()>(
            iced::widget::Id::new("page"),
            scrollable::AbsoluteOffset {
                x: None,
                y: Some(640.0),
            },
        );
        element
            .as_widget_mut()
            .operate(&mut tree, root, &renderer, &mut scroll);
        let mut read = |id: &str| {
            let mut operation = ReadOffset {
                id: iced::widget::Id::from(id.to_string()),
                offset: None,
            };
            element.as_widget_mut().operate(
                &mut tree,
                root,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut operation),
            );
            match operation.finish() {
                iced::advanced::widget::operation::Outcome::Some(offset) => offset,
                _ => panic!("the read always answers"),
            }
        };
        assert_eq!(read("page").map(|offset| offset.y), Some(640.0));
        assert_eq!(read("elsewhere"), None);
    }

    /// A wheel turn over the `on_scroll` variant publishes its viewport,
    /// scrolled down by the turn.
    #[test]
    fn the_on_scroll_variant_publishes_where_it_is_scrolled() {
        let theme = HyprnuxTheme::new(true);
        let renderer = crate::internal::test_support::renderer();
        let room = Size::new(400.0, 300.0);
        let mut element: Element<'_, f32> = themed_scrollable_with_id_on_scroll(
            column![Space::new().width(Length::Fill).height(2000.0)],
            iced::widget::Id::new("grid"),
            |viewport| viewport.absolute_offset().y,
            &theme,
        );
        let mut tree = Tree::new(&element);
        let node = element.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, room),
        );
        let mut messages = Vec::new();
        element.as_widget_mut().update(
            &mut tree,
            &iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
                delta: iced::mouse::ScrollDelta::Pixels { x: 0.0, y: -120.0 },
            }),
            Layout::new(&node),
            iced::mouse::Cursor::Available(iced::Point::new(100.0, 100.0)),
            &renderer,
            &mut iced::advanced::clipboard::Null,
            &mut iced::advanced::Shell::new(&mut messages),
            &iced::Rectangle::with_size(room),
        );
        assert_eq!(messages, vec![120.0]);
    }
}
