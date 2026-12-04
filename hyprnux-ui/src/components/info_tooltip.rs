//! [`info_tooltip`]: a small "i" that shows more about a setting on hover
//! or keyboard focus, instead of permanent text under it.
//!
//! iced's own `tooltip` opens on hover only, so this is its own widget: it
//! wraps a [`Focusable`] (so Tab reaches it and the ring draws) and opens
//! its tip when the pointer has rested on it for [`HOVER_DELAY`], or at
//! once when Tab lands on it. The tip is a glass panel (the menus'
//! `Role::Menu` material; the `Thick` surface under reduced transparency),
//! its text wrapped at [`MAX_TIP_WIDTH`], placed under the "i" (above it
//! when there's no room below) and moved back inside the window when it
//! would cross an edge.

use std::time::{Duration, Instant};

use iced::advanced::widget::{tree, Operation, Tree};
use iced::advanced::{layout, mouse, overlay, renderer, Clipboard, Layout, Shell, Widget};
use iced::widget::{container, text, Shader, Space};
use iced::{window, Color, Element, Event, Length, Point, Rectangle, Size, Theme, Vector};

use crate::components::focus::{FocusState, Focusable};
use crate::glass::Role;
use crate::icons::{icon_text, IconName};
use crate::internal::glass_backdrop::BackdropGlassProgram;
use crate::internal::sized_underlay::content_sized_underlay;
use crate::theme::{Elevation, HyprnuxTheme, MaterialMode, SurfaceLevel};

/// How long the pointer rests on the "i" before its tip opens.
pub const HOVER_DELAY: Duration = Duration::from_millis(350);

/// The tip's text wraps at this width.
pub const MAX_TIP_WIDTH: f32 = 280.0;

/// A small "i" (`IconName::Info`, `icon_small`, `text_tertiary`, turning
/// `text_secondary` while its tip shows) that shows `tip` on hover (after
/// [`HOVER_DELAY`]) and on keyboard focus. One Tab stop; `Escape` or
/// moving on closes it. Place it right after the label it explains.
pub fn info_tooltip<'a, Message: Clone + 'a>(
    tip: impl Into<String>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let size = theme.sizing().icon_small;
    // No color of its own: drawn in the ink `InfoTooltip::draw` passes.
    let icon = icon_text(IconName::Info, size)
        .line_height(text::LineHeight::Absolute(size.into()))
        .center();
    // Square, so the focus ring is a circle around the glyph.
    let icon = container(icon).width(size).height(size);
    let trigger = Focusable::new(icon, size / 2.0, theme).capture_activation(true);

    Element::new(InfoTooltip {
        trigger: trigger.into(),
        tip: tip_panel(tip.into(), theme),
        ink: theme.colors().text_tertiary,
        active_ink: theme.colors().text_secondary,
        gap: theme.spacing().xxs,
        margin: theme.spacing().xs,
    })
}

/// The tip: the text on the menus' glass, or on a `Thick` raised card
/// under reduced transparency.
fn tip_panel<'a, Message: 'a>(tip: String, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let radius = theme.radii().small;
    let label = text(tip)
        .font(theme.fonts().small)
        .size(theme.typography().caption)
        .style(theme.text_style(theme.colors().text_primary))
        .wrapping(text::Wrapping::Word);
    let content: Element<'a, Message> = container(label)
        .max_width(MAX_TIP_WIDTH)
        .padding([theme.spacing().xs, theme.spacing().sm])
        .into();

    if matches!(theme.material_mode(), MaterialMode::Glass(_)) {
        let preset = theme.glass(Role::Menu).with_corner_radius(radius);
        let border = theme.colors().border_subtle;
        let glass: Element<'a, Message> =
            Shader::new(BackdropGlassProgram::new(preset, "info-tooltip"))
                .width(Length::Fill)
                .height(Length::Fill)
                .into();
        let outline: Element<'a, Message> = container(Space::new())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_theme: &Theme| container::Style {
                border: iced::Border {
                    radius: radius.into(),
                    width: 1.0,
                    color: border,
                },
                ..container::Style::default()
            })
            .into();
        let underlay = iced::widget::Stack::new()
            .push(glass)
            .push(outline)
            .width(Length::Fill)
            .height(Length::Fill)
            .into();
        content_sized_underlay(content, underlay, Length::Shrink, Length::Shrink)
    } else {
        let surface = theme.surface_style(SurfaceLevel::Thick, Elevation::Raised);
        container(content)
            .style(move |t: &Theme| {
                let mut style = surface(t);
                style.border.radius = radius.into();
                style
            })
            .into()
    }
}

struct InfoTooltip<'a, Message> {
    trigger: Element<'a, Message>,
    tip: Element<'a, Message>,
    ink: Color,
    active_ink: Color,
    gap: f32,
    margin: f32,
}

/// Where the pointer is, and since when.
#[derive(Debug, Clone, Copy, Default)]
struct State {
    /// When the pointer came over the "i", while it stays.
    hovered_since: Option<Instant>,
    /// The tip is showing.
    open: bool,
}

impl<Message> InfoTooltip<'_, Message> {
    fn state(tree: &Tree) -> State {
        *tree.state.downcast_ref::<State>()
    }

    /// Whether Tab has put the ring on the trigger.
    fn keyboard_focused(tree: &Tree) -> bool {
        tree.children[0].state.downcast_ref::<FocusState>().visible
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for InfoTooltip<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.trigger), Tree::new(&self.tip)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.trigger, &self.tip]);
    }

    fn size(&self) -> Size<Length> {
        self.trigger.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.trigger
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.trigger
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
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
        self.trigger.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );

        let focused = Self::keyboard_focused(tree);
        let state = tree.state.downcast_mut::<State>();
        let was_open = state.open;
        if matches!(
            event,
            Event::Mouse(_) | Event::Window(window::Event::RedrawRequested(_))
        ) {
            let now = Instant::now();
            state.hovered_since = if cursor.is_over(layout.bounds()) {
                let since = state.hovered_since.unwrap_or(now);
                let elapsed = now.saturating_duration_since(since);
                if elapsed < HOVER_DELAY {
                    shell.request_redraw_at(since + HOVER_DELAY);
                }
                Some(since)
            } else {
                None
            };
        }
        let rested = state
            .hovered_since
            .is_some_and(|since| since.elapsed() >= HOVER_DELAY);
        state.open = focused || rested;
        if state.open != was_open {
            shell.invalidate_layout();
            shell.request_redraw();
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
        self.trigger.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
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
        _style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let ink = if Self::state(tree).open {
            self.active_ink
        } else {
            self.ink
        };
        let style = renderer::Style { text_color: ink };
        self.trigger.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            &style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        _renderer: &iced::Renderer,
        _viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        if !Self::state(tree).open {
            return None;
        }
        Some(overlay::Element::new(Box::new(TipOverlay {
            tip: &mut self.tip,
            tree: &mut tree.children[1],
            anchor: layout.bounds() + translation,
            gap: self.gap,
            margin: self.margin,
        })))
    }
}

struct TipOverlay<'a, 'b, Message> {
    tip: &'b mut Element<'a, Message>,
    tree: &'b mut Tree,
    /// The "i"'s bounds, in window coordinates.
    anchor: Rectangle,
    gap: f32,
    /// The least space kept between the tip and a window edge.
    margin: f32,
}

/// Where a `size` tip goes for an `anchor` "i" in a `window`-sized window:
/// its left edge on the "i"'s, `gap` below it, or above it when there's no
/// room below; moved back inside the window, `margin` from its edges.
fn tip_position(anchor: Rectangle, size: Size, window: Size, gap: f32, margin: f32) -> Point {
    let max_x = (window.width - margin - size.width).max(margin);
    let x = anchor.x.clamp(margin, max_x);
    let below = anchor.y + anchor.height + gap;
    let above = anchor.y - gap - size.height;
    let y = if below + size.height <= window.height - margin || above < margin {
        below
    } else {
        above
    };
    let max_y = (window.height - margin - size.height).max(margin);
    Point::new(x, y.clamp(margin, max_y))
}

impl<Message> overlay::Overlay<Message, iced::Theme, iced::Renderer>
    for TipOverlay<'_, '_, Message>
{
    fn layout(&mut self, renderer: &iced::Renderer, bounds: Size) -> layout::Node {
        let limits = layout::Limits::new(Size::ZERO, bounds);
        let node = self
            .tip
            .as_widget_mut()
            .layout(self.tree, renderer, &limits);
        let position = tip_position(self.anchor, node.size(), bounds, self.gap, self.margin);
        node.move_to(position)
    }

    fn draw(
        &self,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        self.tip.as_widget().draw(
            self.tree,
            renderer,
            theme,
            style,
            layout,
            cursor,
            // Its own bounds, not an infinite viewport: the glass's `Stack`
            // draws the text in a layer clipped to the viewport.
            &layout.bounds(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Size = Size::new(800.0, 600.0);
    const TIP: Size = Size::new(280.0, 60.0);

    fn anchor(x: f32, y: f32) -> Rectangle {
        Rectangle::new(Point::new(x, y), Size::new(16.0, 16.0))
    }

    #[test]
    fn the_tip_goes_under_the_i_on_its_left_edge() {
        assert_eq!(
            tip_position(anchor(100.0, 100.0), TIP, WINDOW, 4.0, 8.0),
            Point::new(100.0, 120.0)
        );
    }

    #[test]
    fn near_the_right_edge_it_moves_back_inside() {
        let at = tip_position(anchor(700.0, 100.0), TIP, WINDOW, 4.0, 8.0);
        assert_eq!(at.x, 800.0 - 8.0 - 280.0);
    }

    #[test]
    fn near_the_bottom_it_goes_above() {
        let at = tip_position(anchor(100.0, 560.0), TIP, WINDOW, 4.0, 8.0);
        assert_eq!(at.y, 560.0 - 4.0 - 60.0);
    }

    #[test]
    fn a_window_smaller_than_the_tip_keeps_it_at_the_margin() {
        let at = tip_position(anchor(10.0, 10.0), TIP, Size::new(200.0, 50.0), 4.0, 8.0);
        assert_eq!(at, Point::new(8.0, 8.0));
    }
}
