//! The widget: lays the panel out, animates it, and routes events to it.

use super::layout::panel_rect;
use super::motion::State;
use super::{SheetStyle, SheetWidth};
use crate::components::focus::{cycle_focus, FocusFirstTextEntry, FocusProbe};
use crate::theme::scale_alpha;
use crate::tokens::side_sheet as side_sheet_tokens;
use iced::advanced::widget::{self, Operation, Tree, Widget};
use iced::advanced::{layout, mouse, overlay, renderer, Clipboard, Layout, Renderer as _, Shell};
use iced::keyboard::{self, key::Named, Key};
use iced::{window, Background, Element, Event, Length, Point, Rectangle, Size, Theme, Vector};
use std::time::Instant;

/// The raw widget behind [`side_sheet`](super::side_sheet). See the `side_sheet` module doc.
pub struct SideSheetWidget<'a, Message> {
    pub(super) base: Element<'a, Message>,
    pub(super) panel: Element<'a, Message>,
    pub(super) open: bool,
    pub(super) on_close: Message,
    pub(super) on_closed: Option<Message>,
    pub(super) width: SheetWidth,
    pub(super) full_width_below: Option<f32>,
    pub(super) scrim: bool,
    pub(super) style: SheetStyle,
    /// Inset from the area's top/right/bottom edges (floating styles).
    pub(super) margin: f32,
    /// Space kept around the focus when Tab scrolls the panel to it.
    pub(super) focus_margin: f32,
    /// See `SideSheetOptions::focus_first_field`.
    pub(super) focus_first_field: bool,
    pub(super) reduce_motion: bool,
}

impl<Message: Clone> SideSheetWidget<'_, Message> {
    /// Syncs the state with `open` and steps the animation; publishes
    /// `on_closed` once and keeps frames coming while animating.
    fn tick(&self, state: &mut State, now: Instant, shell: &mut Shell<'_, Message>) {
        state.set_open(self.open, now, self.reduce_motion);
        state.advance(now, self.reduce_motion, self.style);
        if state.closed_pending {
            state.closed_pending = false;
            if let Some(message) = &self.on_closed {
                shell.publish(message.clone());
            }
        }
        if state.animating {
            shell.request_redraw();
        }
    }

    /// Moves focus among the panel's own focusable widgets, wrapping.
    fn trap_focus(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        forward: bool,
    ) {
        cycle_focus(
            &mut self.panel,
            &mut tree.children[1],
            panel_layout(layout),
            renderer,
            forward,
            self.focus_margin,
        );
    }
}

fn panel_layout(layout: Layout<'_>) -> Layout<'_> {
    layout.children().nth(1).expect("side sheet panel layout")
}

fn is_input(event: &Event) -> bool {
    !matches!(event, Event::Window(_))
}

impl<Message: Clone> Widget<Message, Theme, iced::Renderer> for SideSheetWidget<'_, Message> {
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<State>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(State::new(self.open, Instant::now()))
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.base), Tree::new(&self.panel)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.base, &self.panel]);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let base = self
            .base
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        // Meant for a bounded area (the content area right of a sidebar,
        // never inside a scrollable). An unbounded axis falls back to the
        // base's own size rather than an infinitely tall/wide panel.
        let max = limits.max();
        let area = Size::new(
            if max.width.is_finite() {
                max.width
            } else {
                base.size().width
            },
            if max.height.is_finite() {
                max.height
            } else {
                base.size().height
            },
        );

        let (x, y, w, h) = panel_rect(
            area,
            self.width,
            self.full_width_below,
            self.style,
            self.margin,
        );
        let panel_size = Size::new(w, h);
        let panel = self
            .panel
            .as_widget_mut()
            .layout(
                &mut tree.children[1],
                renderer,
                &layout::Limits::new(panel_size, panel_size),
            )
            .move_to(Point::new(x, y));

        layout::Node::with_children(area, vec![base, panel])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        let active = tree.state.downcast_ref::<State>().active();
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            let mut children = layout.children();
            let base_layout = children.next();
            let panel_layout = children.next();
            match (active, base_layout, panel_layout) {
                (true, _, Some(l)) => self.panel.as_widget_mut().operate(
                    &mut tree.children[1],
                    l,
                    renderer,
                    operation,
                ),
                (false, Some(l), _) => {
                    self.base
                        .as_widget_mut()
                        .operate(&mut tree.children[0], l, renderer, operation)
                }
                _ => {}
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
        let now = match event {
            Event::Window(window::Event::RedrawRequested(now)) => *now,
            _ => Instant::now(),
        };
        let mut state = *tree.state.downcast_ref::<State>();
        self.tick(&mut state, now, shell);
        if !self.open {
            if std::mem::take(&mut state.field_focused) {
                // Closed: nothing keeps the focus for the next opening.
                self.panel.as_widget_mut().operate(
                    &mut tree.children[1],
                    panel_layout(layout),
                    renderer,
                    &mut widget::operation::focusable::unfocus::<()>(),
                );
            }
        } else if self.focus_first_field && !state.field_focused {
            // The first event since it opened (or since its first frame,
            // open): the panel is laid out, its first field takes the focus.
            state.field_focused = true;
            let panel = panel_layout(layout);
            let mut probe = FocusProbe::default();
            self.panel
                .as_widget_mut()
                .operate(&mut tree.children[1], panel, renderer, &mut probe);
            if !probe.focused {
                self.panel.as_widget_mut().operate(
                    &mut tree.children[1],
                    panel,
                    renderer,
                    &mut FocusFirstTextEntry::default(),
                );
                shell.request_redraw();
            }
        }
        *tree.state.downcast_mut::<State>() = state;

        let mut children = layout.children();
        let base_layout = children.next().expect("side sheet base layout");
        let panel_layout = children.next().expect("side sheet panel layout");

        // Window events (resize, redraw) reach both children so the base
        // keeps animating/resizing underneath. Each gets the cursor `draw`
        // gives it: a hover that waits for a redraw (an info tip's delay)
        // must see the pointer there too.
        if !is_input(event) {
            let base_cursor = if state.active() {
                mouse::Cursor::Unavailable
            } else {
                cursor
            };
            let panel_cursor = if state.fully_open() {
                cursor
            } else {
                mouse::Cursor::Unavailable
            };
            let (base_tree, rest) = tree.children.split_at_mut(1);
            self.base.as_widget_mut().update(
                &mut base_tree[0],
                event,
                base_layout,
                base_cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
            self.panel.as_widget_mut().update(
                &mut rest[0],
                event,
                panel_layout,
                panel_cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
            return;
        }

        if !state.active() {
            self.base.as_widget_mut().update(
                &mut tree.children[0],
                event,
                base_layout,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
            return;
        }

        // Open or animating: the base is inert. The panel only takes input
        // once it has stopped moving.
        if !state.fully_open() {
            return;
        }

        self.panel.as_widget_mut().update(
            &mut tree.children[1],
            event,
            panel_layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        if shell.is_event_captured() {
            return;
        }

        let outside_press = match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => cursor
                .position()
                .is_some_and(|p| !panel_layout.bounds().contains(p)),
            Event::Touch(iced::touch::Event::FingerPressed { position, .. }) => {
                !panel_layout.bounds().contains(*position)
            }
            _ => false,
        };
        if outside_press {
            shell.publish(self.on_close.clone());
            shell.capture_event();
            return;
        }

        if let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event {
            match key {
                Key::Named(Named::Escape) => {
                    shell.publish(self.on_close.clone());
                    shell.capture_event();
                }
                Key::Named(Named::Tab) => {
                    self.trap_focus(tree, layout, renderer, !modifiers.shift());
                    shell.capture_event();
                    shell.request_redraw();
                }
                _ => {}
            }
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
        let state = tree.state.downcast_ref::<State>();
        let mut children = layout.children();
        let base_layout = children.next();
        let panel_layout = children.next();
        if !state.active() {
            base_layout
                .map(|l| {
                    self.base.as_widget().mouse_interaction(
                        &tree.children[0],
                        l,
                        cursor,
                        viewport,
                        renderer,
                    )
                })
                .unwrap_or_default()
        } else if state.fully_open() {
            panel_layout
                .map(|l| {
                    self.panel.as_widget().mouse_interaction(
                        &tree.children[1],
                        l,
                        cursor,
                        viewport,
                        renderer,
                    )
                })
                .unwrap_or_default()
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let mut children = layout.children();
        let (Some(base_layout), Some(panel_layout)) = (children.next(), children.next()) else {
            return;
        };

        // A cursor-less base while covered clears its stale hover styling.
        let base_cursor = if state.active() {
            mouse::Cursor::Unavailable
        } else {
            cursor
        };
        self.base.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            base_layout,
            base_cursor,
            viewport,
        );

        let p = state.progress;
        if p <= 0.0 {
            return;
        }

        // A layer of its own, above the base's (as `iced::widget::Stack` does
        // for every layer after the first): a scrollable inside the base
        // draws its content in its own later layer, which would otherwise
        // render on top of a panel drawn into this parent layer.
        renderer.with_layer(*viewport, |renderer| {
            let dim = match self.style {
                SheetStyle::Flush | SheetStyle::Inspector => {
                    self.scrim.then_some(side_sheet_tokens::SCRIM_ALPHA)
                }
                SheetStyle::Drawer => Some(side_sheet_tokens::DRAWER_SCRIM_ALPHA),
            };
            if let Some(alpha) = dim {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: layout.bounds(),
                        ..renderer::Quad::default()
                    },
                    Background::Color(scale_alpha(side_sheet_tokens::SCRIM_INK, alpha * p)),
                );
            }

            // Slides in from fully off-screen: the panel's width plus the
            // right margin of a floating card.
            let translation =
                Vector::new((1.0 - p) * (panel_layout.bounds().width + self.margin), 0.0);
            let panel_cursor = if state.fully_open() {
                cursor
            } else {
                mouse::Cursor::Unavailable
            };
            renderer.with_translation(translation, |renderer| {
                self.panel.as_widget().draw(
                    &tree.children[1],
                    renderer,
                    theme,
                    style,
                    panel_layout,
                    panel_cursor,
                    &(*viewport - translation),
                );
            });
        });
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        let active = tree.state.downcast_ref::<State>().active();
        let mut children = layout.children();
        let base_layout = children.next()?;
        let panel_layout = children.next()?;
        let (base_tree, rest) = tree.children.split_at_mut(1);
        if active {
            self.panel.as_widget_mut().overlay(
                &mut rest[0],
                panel_layout,
                renderer,
                viewport,
                translation,
            )
        } else {
            self.base.as_widget_mut().overlay(
                &mut base_tree[0],
                base_layout,
                renderer,
                viewport,
                translation,
            )
        }
    }
}
