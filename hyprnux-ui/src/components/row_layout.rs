//! A list row's line layout: the title keeps its natural width
//! whatever the trailing content, and [`row_summary`] is a trailing
//! summary (a page row's current value, "Custom (/usr/share/…/logo.png)")
//! that takes only the room left, on one line, fading out at its right
//! edge before the chevron.
//!
//! A plain `Row` with the label column `Fill` and the trailing `Shrink`
//! would lay out its `Shrink` children first, with the whole width, so a
//! long summary would take everything and the title would be laid out 0px
//! wide, the summary printing over it.

use iced::advanced::text::{Alignment as TextAlignment, Renderer as _, Text as CoreText};
use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{layout, mouse, overlay, renderer, Clipboard, Layout, Shell, Widget};
use iced::alignment::Vertical;
use iced::widget::text::{LineHeight, Shaping, Wrapping};
use iced::{Color, Element, Event, Font, Length, Pixels, Point, Rectangle, Size, Vector};

use crate::internal::text_fade::{fade_width_for, line_width, overflow_fade, FADE_BANDS};
use crate::theme::HyprnuxTheme;

/// Lays each child of `children` out in its own limits and positions them
/// on one line: `x` for each, centered vertically in the tallest.
fn centered_line(nodes: Vec<(layout::Node, f32)>, width: f32) -> layout::Node {
    let height = nodes
        .iter()
        .fold(0.0_f32, |h, (node, _)| h.max(node.size().height));
    let children = nodes
        .into_iter()
        .map(|(node, x)| {
            let y = (height - node.size().height) / 2.0;
            node.move_to(Point::new(x, y))
        })
        .collect();
    layout::Node::with_children(Size::new(width, height), children)
}

/// `row_content`'s line: an optional leading column, the label column,
/// an optional trailing element, `gap` apart and centered vertically, like
/// `row![leading, label.width(Fill), trailing].spacing(gap)
/// .align_y(Center)` — except that the trailing is laid out in the width
/// the title leaves (`title_width`, the title's natural width), so the
/// title is never squeezed. A trailing that fits lands exactly where the
/// `Row` put it.
pub(crate) fn row_line<'a, Message: 'a>(
    leading: Option<Element<'a, Message>>,
    label: Element<'a, Message>,
    trailing: Option<Element<'a, Message>>,
    title_width: f32,
    gap: f32,
) -> Element<'a, Message> {
    let has_leading = leading.is_some();
    let has_trailing = trailing.is_some();
    let mut children = Vec::with_capacity(3);
    children.extend(leading);
    children.push(label);
    children.extend(trailing);
    Element::new(RowLine {
        children,
        has_leading,
        has_trailing,
        title_width,
        gap,
    })
}

struct RowLine<'a, Message> {
    /// `[leading?, label, trailing?]`.
    children: Vec<Element<'a, Message>>,
    has_leading: bool,
    has_trailing: bool,
    title_width: f32,
    gap: f32,
}

impl<Message> RowLine<'_, Message> {
    fn layout_line(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let max_height = limits.max().height;
        let natural = layout::Limits::new(Size::ZERO, Size::new(f32::INFINITY, max_height));
        let gap = self.gap;
        let mut states = tree.children.iter_mut();
        let mut children = self.children.iter_mut();

        let leading = self.has_leading.then(|| {
            let (child, state) = (children.next().unwrap(), states.next().unwrap());
            child.as_widget_mut().layout(state, renderer, &natural)
        });
        let (label, label_state) = (children.next().unwrap(), states.next().unwrap());
        let trailing = self
            .has_trailing
            .then(|| (children.next().unwrap(), states.next().unwrap()));

        let width = match limits.max().width {
            w if w.is_finite() => w,
            // No bound: everything at its natural width.
            _ => {
                let lead = leading.as_ref().map_or(0.0, |n| n.size().width + gap);
                let label_natural = label
                    .as_widget_mut()
                    .layout(label_state, renderer, &natural)
                    .size()
                    .width;
                let trail = trailing.as_ref().map_or(0.0, |_| gap);
                lead + label_natural + trail
            }
        };

        let lead_width = leading.as_ref().map_or(0.0, |n| n.size().width + gap);
        let available = (width - lead_width).max(0.0);
        let trailing = trailing.map(|(child, state)| {
            let room = (available - gap - self.title_width).max(0.0);
            child.as_widget_mut().layout(
                state,
                renderer,
                &layout::Limits::new(Size::ZERO, Size::new(room, max_height)),
            )
        });
        let trailing_width = trailing.as_ref().map_or(0.0, |n| n.size().width + gap);
        let label_width = (available - trailing_width).max(0.0);
        let label_node = label.as_widget_mut().layout(
            label_state,
            renderer,
            &layout::Limits::new(
                Size::new(label_width, 0.0),
                Size::new(label_width, max_height),
            ),
        );

        let mut nodes = Vec::with_capacity(3);
        if let Some(node) = leading {
            nodes.push((node, 0.0));
        }
        nodes.push((label_node, lead_width));
        if let Some(node) = trailing {
            let x = width - node.size().width;
            nodes.push((node, x));
        }
        centered_line(nodes, width)
    }
}

/// A trailing summary: `before` (a check mark, say), the `summary` text,
/// then `after` (a chevron), `spacing().xs` apart and centered vertically,
/// like `row![before, caption(summary), after].spacing(xs).align_y(Center)`
/// — pixel for pixel when it fits. When the row leaves it less room than
/// that, `before` and `after` keep their size and the summary takes what's
/// left on one line, fading out over its last [`fade_width_for`] px
/// rather than running under the chevron. Styled as
/// [`caption`](crate::primitives::caption): the small font at caption
/// size, `text_tertiary`.
///
/// Meant for a list row's `trailing`, where the row gives it only the
/// width its title leaves (see [`list_row`](crate::components::list_row)).
pub fn row_summary<'a, Message: 'a>(
    summary: &str,
    before: Option<Element<'a, Message>>,
    after: Option<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let font = theme.fonts().small;
    let size = theme.typography().caption;
    let color = theme.colors().text_tertiary;
    let has_before = before.is_some();
    let mut children = Vec::with_capacity(3);
    children.extend(before);
    children.push(
        iced::widget::text(summary.to_string())
            .font(font)
            .size(size)
            .wrapping(Wrapping::None)
            .style(theme.text_style(color))
            .into(),
    );
    children.extend(after);
    Element::new(RowSummary {
        children,
        summary_index: usize::from(has_before),
        content: summary.to_string(),
        font,
        size,
        color,
        gap: theme.spacing().xs,
        natural_width: 0.0,
        cut: false,
    })
}

struct RowSummary<'a, Message> {
    /// `[before?, summary text, after?]`.
    children: Vec<Element<'a, Message>>,
    summary_index: usize,
    content: String,
    font: Font,
    size: f32,
    color: Color,
    gap: f32,
    /// The summary's width on one line, set by `layout`.
    natural_width: f32,
    /// Whether `layout` gave the summary less room than `natural_width`,
    /// read by `draw` to fade it rather than draw it whole.
    cut: bool,
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for RowSummary<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        self.children.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.children);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let max = limits.max();
        let natural = layout::Limits::new(Size::ZERO, Size::new(f32::INFINITY, max.height));
        let gaps = self.gap * (self.children.len() - 1) as f32;
        let summary_index = self.summary_index;

        let mut nodes: Vec<Option<layout::Node>> = self
            .children
            .iter_mut()
            .zip(&mut tree.children)
            .enumerate()
            .map(|(index, (child, state))| {
                (index != summary_index)
                    .then(|| child.as_widget_mut().layout(state, renderer, &natural))
            })
            .collect();
        let fixed: f32 = nodes.iter().flatten().map(|n| n.size().width).sum();

        // Cut only when the room is short of the shaped width itself. The
        // box is then given that width rounded up, so a whole summary never
        // wraps; its text node may come out a fraction narrower than the
        // rounded width, which is why `draw` reads `cut` rather than
        // comparing the two.
        self.natural_width = line_width(&self.content, self.font, self.size);
        let room = (max.width - fixed - gaps).max(0.0);
        self.cut = self.natural_width > room;
        let summary_width = self.natural_width.ceil().min(room);
        nodes[summary_index] = Some(self.children[summary_index].as_widget_mut().layout(
            &mut tree.children[summary_index],
            renderer,
            &layout::Limits::new(Size::ZERO, Size::new(summary_width, max.height)),
        ));

        let mut x = 0.0;
        let placed: Vec<(layout::Node, f32)> = nodes
            .into_iter()
            .flatten()
            .map(|node| {
                let at = x;
                x += node.size().width + self.gap;
                (node, at)
            })
            .collect();
        let width = (x - self.gap).max(0.0);
        centered_line(placed, width)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        operate_children(&mut self.children, tree, layout, renderer, operation);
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
        update_children(
            &mut self.children,
            tree,
            event,
            layout,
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
        interaction_of_children(&self.children, tree, layout, cursor, viewport, renderer)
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
        for (index, ((child, state), layout)) in self
            .children
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .enumerate()
        {
            let bounds = layout.bounds();
            let cut = (index == self.summary_index && self.cut)
                .then(|| {
                    overflow_fade(
                        bounds.x,
                        bounds.x + bounds.width,
                        self.natural_width,
                        fade_width_for(self.size),
                    )
                })
                .flatten();
            match cut {
                None => child
                    .as_widget()
                    .draw(state, renderer, theme, style, layout, cursor, viewport),
                Some((fade_start, fade_end)) => {
                    self.draw_faded(renderer, bounds, fade_start, fade_end, viewport)
                }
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
            &mut self.children,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<Message> RowSummary<'_, Message> {
    /// The cut summary: the line at full ink up to `fade_start`, then
    /// [`FADE_BANDS`] ever fainter strips to `fade_end`, each the same line
    /// clipped to its strip — the stepped fade `text_fade` draws on a
    /// canvas, here through the renderer's own clip bounds.
    fn draw_faded(
        &self,
        renderer: &mut iced::Renderer,
        bounds: Rectangle,
        fade_start: f32,
        fade_end: f32,
        viewport: &Rectangle,
    ) {
        let text = CoreText {
            content: self.content.clone(),
            bounds: Size::new(f32::INFINITY, bounds.height),
            size: Pixels(self.size),
            line_height: LineHeight::default(),
            font: self.font,
            align_x: TextAlignment::Left,
            align_y: Vertical::Top,
            shaping: Shaping::default(),
            wrapping: Wrapping::None,
        };
        let strip = |left: f32, right: f32| {
            Rectangle::new(
                Point::new(left, bounds.y),
                Size::new(right - left, bounds.height),
            )
            .intersection(viewport)
        };
        if let Some(clip) = strip(bounds.x, fade_start) {
            renderer.fill_text(text.clone(), bounds.position(), self.color, clip);
        }
        let band_width = (fade_end - fade_start) / FADE_BANDS as f32;
        for band in 0..FADE_BANDS {
            let alpha = 1.0 - (band + 1) as f32 / FADE_BANDS as f32;
            let left = fade_start + band_width * band as f32;
            if let Some(clip) = strip(left, left + band_width) {
                let color = Color {
                    a: self.color.a * alpha,
                    ..self.color
                };
                renderer.fill_text(text.clone(), bounds.position(), color, clip);
            }
        }
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for RowLine<'_, Message> {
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
        self.layout_line(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        operate_children(&mut self.children, tree, layout, renderer, operation);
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
        update_children(
            &mut self.children,
            tree,
            event,
            layout,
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
        interaction_of_children(&self.children, tree, layout, cursor, viewport, renderer)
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

fn operate_children<Message>(
    children: &mut [Element<'_, Message>],
    tree: &mut Tree,
    layout: Layout<'_>,
    renderer: &iced::Renderer,
    operation: &mut dyn Operation,
) {
    operation.container(None, layout.bounds());
    operation.traverse(&mut |operation| {
        children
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

#[allow(clippy::too_many_arguments)]
fn update_children<Message>(
    children: &mut [Element<'_, Message>],
    tree: &mut Tree,
    event: &Event,
    layout: Layout<'_>,
    cursor: mouse::Cursor,
    renderer: &iced::Renderer,
    clipboard: &mut dyn Clipboard,
    shell: &mut Shell<'_, Message>,
    viewport: &Rectangle,
) {
    for ((child, state), layout) in children
        .iter_mut()
        .zip(&mut tree.children)
        .zip(layout.children())
    {
        child.as_widget_mut().update(
            state, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
    }
}

fn interaction_of_children<Message>(
    children: &[Element<'_, Message>],
    tree: &Tree,
    layout: Layout<'_>,
    cursor: mouse::Cursor,
    viewport: &Rectangle,
    renderer: &iced::Renderer,
) -> mouse::Interaction {
    children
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
