//! `list_header` — the header of a page that lists things: an overline, a
//! title with its count, the page's tools at the end of the title's line
//! (sort and filter triggers), and a row of chips under it (the filters in
//! effect). It draws no surface of its own; it sits on the page.
//!
//! When the width runs short the tools give way in two steps, the title
//! and the count never: first [`list_header_folding`]'s compact tools (an
//! icon each) replace the full ones on the title's line, then the tools go
//! under the title, where they have the whole width and their labels back
//! (their icons when even the whole width is too narrow for the labels).
//! A count that doesn't fit beside the title goes under it; a title wider
//! than the line wraps (as plain text: the engraved heading is one line).

use iced::advanced::widget::{tree, Operation, Tree};
use iced::advanced::{layout, mouse, overlay, renderer, Clipboard, Layout, Shell, Widget};
use iced::widget::{column, container, text, Row};
use iced::{Element, Event, Length, Point, Rectangle, Size, Vector};

use crate::primitives::{self, HeadingLevel};
use crate::theme::HyprnuxTheme;

/// `title` with its `count` ("91 apps", already worded by the caller),
/// `overline` above it ("CATEGORY", shown in capitals), `tools` at the end
/// of the title's line, going under the title when they don't fit beside
/// it, and `chips` on a row of their own below, wrapping, absent when
/// empty. Tools and chips keep their own Tab stops, in reading order.
pub fn list_header<'a, Message: 'a>(
    overline: Option<&str>,
    title: &str,
    count: Option<String>,
    tools: Vec<Element<'a, Message>>,
    chips: Vec<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    header(overline, title, count, tools, None, chips, theme)
}

/// [`list_header`] whose tools first fold to `compact_tools` (the same
/// tools as icons: `primitives::menu_trigger_compact`) on the title's line
/// before going under it.
pub fn list_header_folding<'a, Message: 'a>(
    overline: Option<&str>,
    title: &str,
    count: Option<String>,
    tools: Vec<Element<'a, Message>>,
    compact_tools: Vec<Element<'a, Message>>,
    chips: Vec<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    header(
        overline,
        title,
        count,
        tools,
        Some(compact_tools),
        chips,
        theme,
    )
}

fn header<'a, Message: 'a>(
    overline: Option<&str>,
    title: &str,
    count: Option<String>,
    tools: Vec<Element<'a, Message>>,
    compact_tools: Option<Vec<Element<'a, Message>>>,
    chips: Vec<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let colors = theme.colors();
    // At its own width: a heading fills its row otherwise, which would
    // leave the count and the tools no room.
    let heading_width = primitives::heading_width(title, HeadingLevel::Display, theme);
    let heading =
        container(primitives::heading(title, HeadingLevel::Display, theme)).width(heading_width);
    let wrapped = text(title.to_owned())
        .font(theme.fonts().text)
        .size(theme.typography().display)
        .width(Length::Fill)
        .style(theme.text_style(colors.text_primary));
    let count = count.map(|count| -> Element<'a, Message> {
        text(count)
            .font(theme.fonts().text)
            .size(theme.typography().body)
            .style(theme.text_style(colors.text_secondary))
            .into()
    });
    let tool_row = |tools: Vec<Element<'a, Message>>| -> Element<'a, Message> {
        Row::with_children(tools)
            .spacing(theme.spacing().xs)
            .align_y(iced::Alignment::Center)
            .wrap()
            .vertical_spacing(theme.spacing().xs)
            .into()
    };
    let line = Element::new(HeaderLine {
        heading: heading.into(),
        wrapped: wrapped.into(),
        heading_width,
        count,
        full: tool_row(tools),
        compact: compact_tools.map(tool_row),
        gaps: Gaps {
            tools: theme.spacing().md,
            count: theme.spacing().xs,
            line: theme.spacing().sm,
        },
    });

    let mut header = column![].spacing(theme.spacing().xs).width(Length::Fill);
    if let Some(overline) = overline {
        header = header.push(
            text(overline.to_uppercase())
                .font(theme.font_at_weight(
                    crate::theme::FontRole::Small,
                    theme.typography().weights.semibold,
                ))
                .size(theme.typography().label)
                .style(theme.text_style(colors.text_secondary)),
        );
    }
    header = header.push(line);
    if !chips.is_empty() {
        header = header.push(
            Row::with_children(chips)
                .spacing(theme.spacing().xs)
                .align_y(iced::Alignment::Center)
                .wrap()
                .vertical_spacing(theme.spacing().xs),
        );
    }
    header.into()
}

/// Where a [`HeaderLine`] puts its tools, and which form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placement {
    /// At the end of the title's line; `compact` for the folded form.
    Line { compact: bool },
    /// On a line of their own under the title.
    Under { compact: bool },
}

impl Placement {
    fn compact(self) -> bool {
        match self {
            Placement::Line { compact } | Placement::Under { compact } => compact,
        }
    }
}

/// The placement for tools `full` (and `compact`) px wide next to a title
/// block `title` px wide, in `width`, `gap` apart: the full tools on the
/// line, else the compact ones there, else under the title — the full ones
/// when they fit the whole width, else the compact ones when they do, else
/// the full ones wrapping.
fn place(width: f32, title: f32, gap: f32, full: f32, compact: Option<f32>) -> Placement {
    let room = width - title - gap;
    let fits = |room: f32| compact.is_some_and(|compact| compact <= room);
    if full <= room {
        Placement::Line { compact: false }
    } else if fits(room) {
        Placement::Line { compact: true }
    } else {
        Placement::Under {
            compact: full > width && fits(width),
        }
    }
}

/// The room a [`HeaderLine`] keeps.
#[derive(Debug, Clone, Copy)]
struct Gaps {
    /// Least room between the title block and the tools on one line.
    tools: f32,
    /// Between the title and its count, beside or under it.
    count: f32,
    /// Between the title block and the tools under it.
    line: f32,
}

/// The last layout's placement, and whether the title wrapped.
#[derive(Debug, Default)]
struct State {
    placement: Option<Placement>,
    wrapped: bool,
}

/// The title's line: the heading (`wrapped`, the plain text that wraps,
/// once the line is narrower than `heading_width`: the engraved heading is
/// one line), its count beside it (under it when it doesn't fit), the tools
/// placed as [`Placement`] says. Children: heading, full tools, compact
/// tools (when given), count (when given), wrapped heading. Laid out:
/// heading, tools, count.
struct HeaderLine<'a, Message> {
    heading: Element<'a, Message>,
    wrapped: Element<'a, Message>,
    heading_width: f32,
    count: Option<Element<'a, Message>>,
    full: Element<'a, Message>,
    compact: Option<Element<'a, Message>>,
    gaps: Gaps,
}

const HEADING: usize = 0;
const FULL: usize = 1;

impl<'a, Message> HeaderLine<'a, Message> {
    fn elements(&self) -> Vec<&Element<'a, Message>> {
        let mut elements = vec![&self.heading, &self.full];
        elements.extend(&self.compact);
        elements.extend(&self.count);
        elements.push(&self.wrapped);
        elements
    }

    fn wrapped_index(&self) -> usize {
        self.count_index() + usize::from(self.count.is_some())
    }

    /// The heading the last layout chose, and its child index.
    fn heading(&self, tree: &Tree) -> (&Element<'a, Message>, usize) {
        if tree.state.downcast_ref::<State>().wrapped {
            (&self.wrapped, self.wrapped_index())
        } else {
            (&self.heading, HEADING)
        }
    }

    /// The child index of the tools `placement` shows.
    fn tools_index(&self, placement: Placement) -> usize {
        if placement.compact() && self.compact.is_some() {
            FULL + 1
        } else {
            FULL
        }
    }

    fn count_index(&self) -> usize {
        FULL + 1 + usize::from(self.compact.is_some())
    }

    fn tools(&self, placement: Placement) -> &Element<'a, Message> {
        match self.compact.as_ref() {
            Some(compact) if placement.compact() => compact,
            _ => &self.full,
        }
    }

    fn tools_mut(&mut self, placement: Placement) -> &mut Element<'a, Message> {
        match self.compact.as_mut() {
            Some(compact) if placement.compact() => compact,
            _ => &mut self.full,
        }
    }

    fn placement(tree: &Tree) -> Placement {
        tree.state
            .downcast_ref::<State>()
            .placement
            .unwrap_or(Placement::Line { compact: false })
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for HeaderLine<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        self.elements().into_iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        let elements: Vec<_> = self
            .elements()
            .into_iter()
            .map(|element| element.as_widget())
            .collect();
        tree.diff_children(&elements);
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
        let width = limits.max().width;
        let unbounded = layout::Limits::new(Size::ZERO, Size::INFINITE);
        let line = layout::Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
        let gaps = self.gaps;

        // The title block: the heading, its count beside it when both fit.
        let wrapped = self.heading_width > width;
        tree.state.downcast_mut::<State>().wrapped = wrapped;
        let heading = if wrapped {
            let index = self.wrapped_index();
            self.wrapped
                .as_widget_mut()
                .layout(&mut tree.children[index], renderer, &line)
        } else {
            self.heading
                .as_widget_mut()
                .layout(&mut tree.children[HEADING], renderer, &line)
        };
        let heading_size = heading.size();
        let count_index = self.count_index();
        let count = self.count.as_mut().map(|count| {
            count
                .as_widget_mut()
                .layout(&mut tree.children[count_index], renderer, &unbounded)
        });
        let (title_size, count_at) = match count.as_ref().map(layout::Node::size) {
            None => (heading_size, Point::ORIGIN),
            Some(size) if heading_size.width + gaps.count + size.width <= width => {
                let height = heading_size.height.max(size.height);
                (
                    Size::new(heading_size.width + gaps.count + size.width, height),
                    Point::new(heading_size.width + gaps.count, height - size.height),
                )
            }
            Some(size) => (
                Size::new(
                    heading_size.width.max(size.width),
                    heading_size.height + gaps.count + size.height,
                ),
                Point::new(0.0, heading_size.height + gaps.count),
            ),
        };

        let natural = |element: &mut Element<'_, Message>, tree: &mut Tree| {
            element
                .as_widget_mut()
                .layout(tree, renderer, &unbounded)
                .size()
                .width
        };
        let full_width = natural(&mut self.full, &mut tree.children[FULL]);
        let compact_width = self
            .compact
            .as_mut()
            .map(|compact| natural(compact, &mut tree.children[FULL + 1]));
        let placement = place(
            width,
            title_size.width,
            gaps.tools,
            full_width,
            compact_width,
        );

        // As in `first_fit`: the form left behind starts fresh, so a menu
        // open in one doesn't reopen by itself in the other.
        let index = self.tools_index(placement);
        let state = tree.state.downcast_mut::<State>();
        let left = state.placement.map(|previous| self.tools_index(previous));
        state.placement = Some(placement);
        if let Some(left) = left.filter(|&left| left != index) {
            let element = if left == FULL {
                Some(&self.full)
            } else {
                self.compact.as_ref()
            };
            if let (Some(element), Some(tree)) = (element, tree.children.get_mut(left)) {
                *tree = Tree::new(element);
            }
        }

        let tool_limits = match placement {
            Placement::Line { .. } => unbounded,
            Placement::Under { .. } => line,
        };
        let tools = self.tools_mut(placement).as_widget_mut().layout(
            &mut tree.children[index],
            renderer,
            &tool_limits,
        );
        let tools_size = tools.size();
        let (title_top, tools_at, height) = match placement {
            Placement::Under { .. } => {
                let top = title_size.height + gaps.line;
                (0.0, Point::new(0.0, top), top + tools_size.height)
            }
            Placement::Line { .. } => {
                let height = title_size.height.max(tools_size.height);
                (
                    height - title_size.height,
                    Point::new(width - tools_size.width, (height - tools_size.height) / 2.0),
                    height,
                )
            }
        };
        let mut children = vec![
            heading.move_to(Point::new(0.0, title_top)),
            tools.move_to(tools_at),
        ];
        children.extend(
            count.map(|count| count.move_to(Point::new(count_at.x, title_top + count_at.y))),
        );
        layout::Node::with_children(Size::new(width, height), children)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        // Only the tools are focusable; the title and its count are text.
        let placement = Self::placement(tree);
        let Some(tools) = layout.children().nth(1) else {
            return;
        };
        let index = self.tools_index(placement);
        self.tools_mut(placement).as_widget_mut().operate(
            &mut tree.children[index],
            tools,
            renderer,
            operation,
        );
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
        // Only the tools take input; the title and its count are text.
        let placement = Self::placement(tree);
        let Some(tools) = layout.children().nth(1) else {
            return;
        };
        let index = self.tools_index(placement);
        self.tools_mut(placement).as_widget_mut().update(
            &mut tree.children[index],
            event,
            tools,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        let placement = Self::placement(tree);
        let Some(tools) = layout.children().nth(1) else {
            return mouse::Interaction::None;
        };
        self.tools(placement).as_widget().mouse_interaction(
            &tree.children[self.tools_index(placement)],
            tools,
            cursor,
            viewport,
            renderer,
        )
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
        let placement = Self::placement(tree);
        let mut children = layout.children();
        let (Some(heading), Some(tools)) = (children.next(), children.next()) else {
            return;
        };
        let (heading_element, heading_index) = self.heading(tree);
        heading_element.as_widget().draw(
            &tree.children[heading_index],
            renderer,
            theme,
            style,
            heading,
            cursor,
            viewport,
        );
        if let (Some(count), Some(count_layout)) = (&self.count, children.next()) {
            count.as_widget().draw(
                &tree.children[self.count_index()],
                renderer,
                theme,
                style,
                count_layout,
                cursor,
                viewport,
            );
        }
        self.tools(placement).as_widget().draw(
            &tree.children[self.tools_index(placement)],
            renderer,
            theme,
            style,
            tools,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        // Only the tools open anything (a menu, a panel).
        let placement = Self::placement(tree);
        let tools = layout.children().nth(1)?;
        let index = self.tools_index(placement);
        self.tools_mut(placement).as_widget_mut().overlay(
            &mut tree.children[index],
            tools,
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

    #[test]
    fn the_tools_fold_then_go_under_the_title() {
        let (full, compact) = (300.0, Some(100.0));
        let at = |width| place(width, 200.0, 16.0, full, compact);
        assert_eq!(at(600.0), Placement::Line { compact: false });
        assert_eq!(at(400.0), Placement::Line { compact: true });
        assert_eq!(
            at(300.0),
            Placement::Under { compact: false },
            "the labels back"
        );
        assert_eq!(
            at(250.0),
            Placement::Under { compact: true },
            "no room for the labels"
        );
        assert_eq!(
            place(250.0, 200.0, 16.0, full, None),
            Placement::Under { compact: false },
            "no compact form: the full one wraps"
        );
    }

    /// The line laid out `width` wide, with a heading 200 px wide that
    /// wraps to 80 px high: heading, tools and count bounds, and the
    /// height.
    fn laid_out(width: f32) -> (Rectangle, Rectangle, Rectangle, f32) {
        let mut line: Element<'static, ()> = Element::new(HeaderLine {
            heading: Space::new().width(200.0).height(40.0).into(),
            wrapped: Space::new().width(Length::Fill).height(80.0).into(),
            heading_width: 200.0,
            count: Some(Space::new().width(60.0).height(20.0).into()),
            full: Space::new().width(300.0).height(32.0).into(),
            compact: Some(Space::new().width(100.0).height(32.0).into()),
            gaps: Gaps {
                tools: 16.0,
                count: 8.0,
                line: 12.0,
            },
        });
        let mut tree = Tree::new(&line);
        let renderer = crate::internal::test_support::renderer();
        let node = line.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(width, 1000.0)),
        );
        let bounds: Vec<_> = node.children().iter().map(layout::Node::bounds).collect();
        (bounds[0], bounds[1], bounds[2], node.size().height)
    }

    #[test]
    fn the_tools_end_the_line_or_start_the_next() {
        // Title block: 200 + 8 + 60 = 268.
        let (_, tools, count, height) = laid_out(700.0);
        assert_eq!((tools.x, tools.width), (400.0, 300.0), "full, at the end");
        assert_eq!(
            (count.x, count.y, height),
            (208.0, 20.0, 40.0),
            "the count beside"
        );
        let (_, tools, _, _) = laid_out(450.0);
        assert_eq!(
            (tools.x, tools.width),
            (350.0, 100.0),
            "compact, at the end"
        );
        let (_, tools, _, height) = laid_out(300.0);
        assert_eq!(
            (tools.x, tools.y, tools.width),
            (0.0, 52.0, 300.0),
            "full, under"
        );
        assert_eq!(height, 52.0 + 32.0);
        let (_, tools, _, _) = laid_out(260.0);
        assert_eq!(tools.width, 100.0, "compact, under: no room for the labels");
    }

    #[test]
    fn the_title_and_its_count_are_never_cut() {
        // The count goes under a title it can't sit beside.
        let (heading, tools, count, _) = laid_out(230.0);
        assert_eq!(heading.width, 200.0);
        assert_eq!((count.x, count.y, count.width), (0.0, 48.0, 60.0));
        assert_eq!(tools.y, 40.0 + 8.0 + 20.0 + 12.0, "the tools under both");
        // A title wider than the line wraps across it.
        let (heading, _, count, _) = laid_out(150.0);
        assert_eq!((heading.width, heading.height), (150.0, 80.0));
        assert_eq!(count.y, 80.0 + 8.0);
    }
}
