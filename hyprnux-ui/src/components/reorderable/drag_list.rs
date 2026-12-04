//! The widget under [`super::reorderable_list_with`]: it lays the rows out
//! in the previewed order and owns the whole drag gesture.
//!
//! A press on a row's grip becomes a drag only once the pointer has moved
//! [`DRAG_THRESHOLD`], so a click moves nothing. While dragging, the list
//! alone reads the pointer, wherever it is (outside the list, past a
//! scrollable's edge, over the floating copy): the drop target comes from
//! the rows' current bounds, and the release always ends the drag, as does
//! Escape or the window losing focus. The rows get no input meanwhile.
//!
//! The dragged row keeps its slot at its own height, so the preview only
//! ever swaps rows and the target can't flicker between two positions. The
//! widget tree keeps the caller's item order: a row's state follows its
//! item through a drag.

use std::rc::Rc;

use iced::advanced::widget::{tree, Operation, Tree};
use iced::advanced::{layout, mouse, overlay, renderer, Clipboard, Layout, Shell, Widget};
use iced::keyboard::{self, key};
use iced::{touch, window};
use iced::{Border, Color, Element, Event, Length, Point, Rectangle, Size, Vector};

/// How far, in logical pixels, the pointer moves from a grip press before
/// the row starts to move.
const DRAG_THRESHOLD: f32 = 4.0;

/// The messages the list publishes, as [`super::reorderable_list_with`]
/// documents them.
pub(super) struct Callbacks<'a, Message> {
    pub(super) on_drag_start: Box<dyn Fn(usize) -> Message + 'a>,
    pub(super) on_drag_move: Box<dyn Fn(Point) -> Message + 'a>,
    pub(super) on_drag_over: Box<dyn Fn(usize) -> Message + 'a>,
    pub(super) on_drop: Rc<dyn Fn(usize, usize) -> Message + 'a>,
    pub(super) on_drag_cancel: Message,
}

/// The drag the caller's [`super::DragState`] shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Drag {
    pub(super) from: usize,
    pub(super) over: Option<usize>,
    /// The floating copy's top, relative to the list.
    pub(super) top: f32,
}

/// The list's measures and the drag's marks.
#[derive(Debug, Clone, Copy)]
pub(super) struct Look {
    /// The gap between two rows.
    pub(super) spacing: f32,
    /// How far right of the grip a press still grabs it.
    pub(super) grip_slop: f32,
    /// The line across the dragged row's empty slot.
    pub(super) marker_color: Color,
    pub(super) marker_thickness: f32,
    /// How far the floating copy's shadow reaches past its edges.
    pub(super) shadow_reach: f32,
}

pub(super) struct DragList<'a, Message> {
    /// The rows in the caller's order, then the floating copy while
    /// dragging.
    children: Vec<Element<'a, Message>>,
    rows: usize,
    drag: Option<Drag>,
    look: Look,
    callbacks: Callbacks<'a, Message>,
}

impl<'a, Message> DragList<'a, Message> {
    /// `rows` are the caller's rows, each a [`iced::widget::MouseArea`]
    /// around a container around a row whose first child is the grip.
    pub(super) fn new(
        rows: Vec<Element<'a, Message>>,
        floating: Option<Element<'a, Message>>,
        drag: Option<Drag>,
        look: Look,
        callbacks: Callbacks<'a, Message>,
    ) -> Self {
        let count = rows.len();
        let drag = drag.filter(|d| d.from < count);
        let mut children = rows;
        if drag.is_some() {
            children.extend(floating);
        }
        Self {
            children,
            rows: count,
            drag,
            look,
            callbacks,
        }
    }

    fn floating(&self) -> bool {
        self.children.len() > self.rows
    }

    /// The display order: the caller's, or the drop preview.
    fn order(&self) -> Vec<usize> {
        match self.drag {
            Some(d) => preview_order(self.rows, d.from, d.over.unwrap_or(d.from)),
            None => (0..self.rows).collect(),
        }
    }

    /// The row whose grip is under `point`, and that row's bounds.
    fn grip_at(&self, layout: Layout<'_>, point: Point) -> Option<(usize, Rectangle)> {
        layout
            .children()
            .take(self.rows)
            .enumerate()
            .find_map(|(index, row)| {
                let bounds = row.bounds();
                let grip = row.children().next()?.children().next()?.bounds();
                let reach = grip.x + grip.width + self.look.grip_slop;
                (bounds.contains(point) && point.x <= reach).then_some((index, bounds))
            })
    }

    /// Publishes where the floating copy goes and the drop target, for the
    /// pointer at `point`.
    fn track(
        &self,
        from: usize,
        grab: Option<f32>,
        point: Point,
        layout: Layout<'_>,
        shell: &mut Shell<'_, Message>,
    ) {
        let bounds = layout.bounds();
        let grab = grab.unwrap_or_else(|| row_bounds(layout, from).height / 2.0);
        let top = point.y - bounds.y - grab;
        if self.drag.map(|d| d.top) != Some(top) {
            shell.publish((self.callbacks.on_drag_move)(Point::new(
                point.x - bounds.x,
                top,
            )));
        }
        let target = self.target(from, point, layout);
        if self.drag.and_then(|d| d.over) != Some(target) {
            shell.publish((self.callbacks.on_drag_over)(target));
        }
    }

    fn target(&self, from: usize, point: Point, layout: Layout<'_>) -> usize {
        let centers = layout
            .children()
            .take(self.rows)
            .enumerate()
            .filter(|(index, _)| *index != from)
            .map(|(_, row)| row.bounds().center_y());
        drop_target(centers, point.y)
    }
}

/// Where the gesture is, kept in the widget tree across views.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
enum Phase {
    #[default]
    Idle,
    /// A grip press that hasn't moved far enough yet.
    Pressed {
        index: usize,
        origin: Point,
        grab: f32,
    },
    /// A drag: `grab` is how far below the row's top it was grabbed, when
    /// this list started it.
    Dragging { from: usize, grab: Option<f32> },
    /// The drop or the cancel is published; the next view drops the drag.
    Ended,
}

fn is_press(event: &Event) -> bool {
    matches!(
        event,
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. })
    )
}

fn is_release(event: &Event) -> bool {
    matches!(
        event,
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerLifted { .. })
            | Event::Touch(touch::Event::FingerLost { .. })
    )
}

fn is_motion(event: &Event) -> bool {
    matches!(
        event,
        Event::Mouse(mouse::Event::CursorMoved { .. })
            | Event::Mouse(mouse::Event::WheelScrolled { .. })
            | Event::Touch(touch::Event::FingerMoved { .. })
    )
}

fn is_input(event: &Event) -> bool {
    matches!(
        event,
        Event::Mouse(_) | Event::Touch(_) | Event::Keyboard(_) | Event::InputMethod(_)
    )
}

fn row_bounds(layout: Layout<'_>, index: usize) -> Rectangle {
    layout
        .children()
        .nth(index)
        .map(|row| row.bounds())
        .unwrap_or(layout.bounds())
}

impl<Message: Clone> Widget<Message, iced::Theme, iced::Renderer> for DragList<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Phase>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Phase::default())
    }

    fn children(&self) -> Vec<Tree> {
        self.children.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.children);
        let phase = tree.state.downcast_mut::<Phase>();
        *phase = match (self.drag, *phase) {
            (Some(d), Phase::Dragging { from, grab }) if from == d.from => {
                Phase::Dragging { from, grab }
            }
            (Some(d), _) => Phase::Dragging {
                from: d.from,
                grab: None,
            },
            (None, pressed @ Phase::Pressed { index, .. }) if index < self.rows => pressed,
            (None, _) => Phase::Idle,
        };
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
        let limits = limits.width(Length::Fill).height(Length::Shrink);
        let child_limits =
            layout::Limits::new(Size::ZERO, Size::new(limits.max().width, f32::INFINITY));
        let mut nodes: Vec<layout::Node> = self
            .children
            .iter_mut()
            .zip(&mut tree.children)
            .map(|(child, state)| child.as_widget_mut().layout(state, renderer, &child_limits))
            .collect();

        let mut y = 0.0;
        for (position, index) in self.order().into_iter().enumerate() {
            if position > 0 {
                y += self.look.spacing;
            }
            let node = &mut nodes[index];
            node.move_to_mut(Point::new(0.0, y));
            y += node.size().height;
        }

        let width = match limits.max().width {
            w if w.is_finite() => w,
            _ => nodes.iter().map(|n| n.size().width).fold(0.0, f32::max),
        };
        layout::Node::with_children(Size::new(width, y), nodes)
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
            for ((row, state), layout) in self
                .children
                .iter_mut()
                .take(self.rows)
                .zip(&mut tree.children)
                .zip(layout.children())
            {
                row.as_widget_mut()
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
        // Wherever the pointer is: a parent may only levitate it.
        let pointer = cursor.land().position();
        let phase = *tree.state.downcast_ref::<Phase>();
        let next = match phase {
            Phase::Dragging { from, grab } => {
                let next = if is_motion(event) {
                    if let Some(point) = pointer {
                        self.track(from, grab, point, layout, shell);
                    }
                    phase
                } else if is_release(event) {
                    let target = pointer
                        .map(|point| self.target(from, point, layout))
                        .or(self.drag.and_then(|d| d.over))
                        .unwrap_or(from);
                    shell.publish(if target == from {
                        self.callbacks.on_drag_cancel.clone()
                    } else {
                        (self.callbacks.on_drop)(from, target)
                    });
                    Phase::Ended
                } else if matches!(
                    event,
                    Event::Keyboard(keyboard::Event::KeyPressed {
                        key: keyboard::Key::Named(key::Named::Escape),
                        ..
                    }) | Event::Window(window::Event::Unfocused)
                ) {
                    shell.publish(self.callbacks.on_drag_cancel.clone());
                    Phase::Ended
                } else {
                    phase
                };
                if is_press(event) || is_release(event) || next == Phase::Ended {
                    shell.capture_event();
                }
                next
            }
            Phase::Ended => {
                if is_press(event) || is_release(event) {
                    shell.capture_event();
                }
                phase
            }
            Phase::Pressed {
                index,
                origin,
                grab,
            } => {
                if is_release(event) {
                    // A click on the grip: nothing moves.
                    shell.capture_event();
                    Phase::Idle
                } else if let Some(point) = pointer
                    .filter(|point| is_motion(event) && point.distance(origin) >= DRAG_THRESHOLD)
                {
                    shell.publish((self.callbacks.on_drag_start)(index));
                    self.track(index, Some(grab), point, layout, shell);
                    shell.capture_event();
                    Phase::Dragging {
                        from: index,
                        grab: Some(grab),
                    }
                } else {
                    phase
                }
            }
            Phase::Idle => {
                let grabbed = cursor
                    .position()
                    .filter(|_| is_press(event))
                    .and_then(|point| Some((point, self.grip_at(layout, point)?)));
                match grabbed {
                    Some((point, (index, bounds))) => {
                        shell.capture_event();
                        Phase::Pressed {
                            index,
                            origin: point,
                            grab: point.y - bounds.y,
                        }
                    }
                    None => phase,
                }
            }
        };
        *tree.state.downcast_mut::<Phase>() = next;

        let rows_get_it = match next {
            Phase::Dragging { .. } | Phase::Ended => !is_input(event),
            Phase::Idle | Phase::Pressed { .. } => !shell.is_event_captured(),
        };
        if !rows_get_it {
            return;
        }
        for ((row, state), layout) in self
            .children
            .iter_mut()
            .take(self.rows)
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            row.as_widget_mut().update(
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
        match tree.state.downcast_ref::<Phase>() {
            Phase::Dragging { .. } | Phase::Ended => return mouse::Interaction::Grabbing,
            Phase::Pressed { .. } => return mouse::Interaction::Grab,
            Phase::Idle => {}
        }
        if let Some(point) = cursor.position() {
            if self.grip_at(layout, point).is_some() {
                return mouse::Interaction::Grab;
            }
        }
        self.children
            .iter()
            .take(self.rows)
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((row, state), layout)| {
                row.as_widget()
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
        use iced::advanced::Renderer as _;

        let dragged = self.drag.map(|d| d.from);
        // No hover look on the rows under a drag.
        let cursor = if dragged.is_some() {
            mouse::Cursor::Unavailable
        } else {
            cursor
        };
        for (index, ((row, state), layout)) in self
            .children
            .iter()
            .take(self.rows)
            .zip(&tree.children)
            .zip(layout.children())
            .enumerate()
        {
            let bounds = layout.bounds();
            if !bounds.intersects(viewport) {
                continue;
            }
            if dragged == Some(index) {
                let thickness = self.look.marker_thickness;
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle {
                            y: bounds.center_y() - thickness / 2.0,
                            height: thickness,
                            ..bounds
                        },
                        border: Border {
                            radius: (thickness / 2.0).into(),
                            ..Border::default()
                        },
                        ..renderer::Quad::default()
                    },
                    self.look.marker_color,
                );
            } else {
                row.as_widget()
                    .draw(state, renderer, theme, style, layout, cursor, viewport);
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
        let Some(drag) = self.drag.filter(|_| self.floating()) else {
            let rows = self.rows;
            return overlay::from_children(
                &mut self.children[..rows],
                tree,
                layout,
                renderer,
                viewport,
                translation,
            );
        };
        let list = layout.bounds() + translation;
        let element = self.children.last_mut()?;
        let tree = tree.children.last_mut()?;
        Some(overlay::Element::new(Box::new(FloatingCopy {
            element,
            tree,
            list,
            top: drag.top,
            reach: self.look.shadow_reach,
        })))
    }
}

/// The dragged row's floating copy, above everything, at the list's width,
/// kept within the list's height. Its node has room around the copy for
/// the shadow, as an overlay is drawn clipped to its node.
struct FloatingCopy<'b, 'a, Message> {
    element: &'b mut Element<'a, Message>,
    tree: &'b mut Tree,
    /// The list's bounds in the window.
    list: Rectangle,
    /// The copy's top, relative to the list.
    top: f32,
    reach: f32,
}

impl<Message> overlay::Overlay<Message, iced::Theme, iced::Renderer>
    for FloatingCopy<'_, '_, Message>
{
    fn layout(&mut self, renderer: &iced::Renderer, _bounds: Size) -> layout::Node {
        let limits = layout::Limits::new(Size::ZERO, Size::new(self.list.width, f32::INFINITY));
        let copy = self
            .element
            .as_widget_mut()
            .layout(self.tree, renderer, &limits);
        let size = copy.size();
        let lowest = (self.list.height - size.height).max(0.0);
        let top = self.top.clamp(0.0, lowest);
        let reach = self.reach;
        layout::Node::with_children(
            Size::new(size.width + 2.0 * reach, size.height + 2.0 * reach),
            vec![copy.move_to(Point::new(reach, reach))],
        )
        .move_to(Point::new(self.list.x - reach, self.list.y + top - reach))
    }

    fn draw(
        &self,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        if let Some(copy) = layout.children().next() {
            self.element.as_widget().draw(
                self.tree,
                renderer,
                theme,
                style,
                copy,
                cursor,
                &layout.bounds(),
            );
        }
    }
}

impl<'a, Message: Clone + 'a> From<DragList<'a, Message>> for Element<'a, Message> {
    fn from(list: DragList<'a, Message>) -> Self {
        Element::new(list)
    }
}

/// The order the rows show in while `from` is held over position `to`:
/// the order a drop there produces.
pub(super) fn preview_order(count: usize, from: usize, to: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..count).collect();
    if from < count && to < count && from != to {
        let item = order.remove(from);
        order.insert(to, item);
    }
    order
}

/// Where the dragged row lands for the pointer at `y`: the number of the
/// other rows whose middle is above it, given their middles as shown now.
///
/// Stable under its own preview: moving the dragged slot past a row moves
/// that row by the slot's height, away from the pointer.
pub(super) fn drop_target(other_centers: impl IntoIterator<Item = f32>, y: f32) -> usize {
    other_centers.into_iter().filter(|&c| c < y).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preview_is_the_order_a_drop_produces() {
        assert_eq!(preview_order(4, 0, 2), [1, 2, 0, 3]);
        assert_eq!(preview_order(4, 3, 1), [0, 3, 1, 2]);
        assert_eq!(preview_order(4, 1, 1), [0, 1, 2, 3]);
        assert_eq!(preview_order(4, 1, 9), [0, 1, 2, 3]);
    }

    #[test]
    fn the_target_counts_the_rows_above_the_pointer() {
        let centers = [10.0, 50.0, 90.0];
        assert_eq!(drop_target(centers, -5.0), 0);
        assert_eq!(drop_target(centers, 49.0), 1);
        assert_eq!(drop_target(centers, 51.0), 2);
        assert_eq!(drop_target(centers, 500.0), 3);
    }

    /// Rows of uneven heights: once the slot (height 30) moves below a row,
    /// the same pointer still picks that position.
    #[test]
    fn the_target_holds_once_the_preview_moves() {
        // Slot at 0..30, then rows of 60 and 20.
        assert_eq!(drop_target([60.0, 100.0], 61.0), 1);
        // Slot now below the first row: rows at 0..60 and 90..110.
        assert_eq!(drop_target([30.0, 100.0], 61.0), 1);
    }
}
