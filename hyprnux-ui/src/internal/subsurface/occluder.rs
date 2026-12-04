//! [`occluder`]: a zero-behavior wrapper that marks its own laid-out bounds
//! as covering everything drawn so far this frame — the widget half of the
//! fix for an in-app overlay that a compositor glass item's
//! `wl_subsurface` paints straight through (see `components::glass_item`'s
//! module doc, "occluded" section, for the full mechanism and why it only
//! applies to in-app overlays).
//!
//! Wrapped, on their in-app (`OverlayGlass::InApp`, the default) path only,
//! around the three overlay constructions that visually cover whatever the
//! window already painted underneath them:
//! `components::menu_button::menu_panel_surface`'s dropdown panel,
//! `components::feedback::dialog_panel_glass`'s dialog panel, and
//! `components::feedback::modal_overlay`'s scrim. Every one of them draws
//! into the host window's own surface — but a `glass_item` sitting
//! underneath one is a `wl_subsurface`, always stacked above that same
//! surface regardless of where in the widget tree it was drawn (`mod.rs`'s
//! module doc) — so without this mark, such an item paints on top of the
//! overlay that should be covering it.
//!
//! This widget does nothing to `content` itself: every method except
//! `draw()` delegates straight through unchanged (same shape as
//! `components::feedback`'s private `KeyboardGuard`, for the same
//! "transparent passthrough wrapper" reason). `draw()` calls
//! [`registry::handle().mark_occluder`](super::registry::Handle::mark_occluder)
//! with its own resolved `layout.bounds()` — in the same absolute,
//! window-space coordinates a `glass_item`'s own bounds are laid out in, so
//! the two are directly comparable — *before* drawing `content`, which is
//! exactly what makes the recorded `frame_order` index mean "however many
//! items had drawn before this overlay" rather than "before this overlay's
//! own content": see `registry.rs`'s `occludes` for the comparison this
//! feeds.

use iced::advanced::widget::{self, Widget};
use iced::advanced::{layout, mouse, overlay, renderer, Clipboard, Shell};
use iced::{Element, Event, Length, Rectangle, Size, Vector};

use super::registry;

/// Marks `content`'s own laid-out bounds as an occluder for the rest of
/// this frame, then draws it unchanged — see the module doc. `content` is
/// typically the whole panel/scrim `Element` an in-app overlay builds for
/// itself (this crate's default `iced::Theme`/`iced::Renderer` type
/// parameters, matching every other component in this crate).
pub(crate) fn occluder<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(Occluder {
        content: content.into(),
    })
}

struct Occluder<'a, Message> {
    content: Element<'a, Message>,
}

impl<'a, Message> Widget<Message, iced::Theme, iced::Renderer> for Occluder<'a, Message> {
    fn tag(&self) -> widget::tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> widget::tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<widget::Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut widget::Tree) {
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
        tree: &mut widget::Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }

    #[allow(clippy::too_many_arguments)]
    fn update(
        &mut self,
        tree: &mut widget::Tree,
        event: &Event,
        layout: layout::Layout<'_>,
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

    fn mouse_interaction(
        &self,
        tree: &widget::Tree,
        layout: layout::Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn operate(
        &mut self,
        tree: &mut widget::Tree,
        layout: layout::Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, operation);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut widget::Tree,
        layout: layout::Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw(
        &self,
        tree: &widget::Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: layout::Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        // Before drawing `content` — see the module doc for why this
        // ordering is what makes the recorded index mean "drawn before this
        // overlay" rather than "before this overlay's own content".
        registry::handle().mark_occluder(layout.bounds());
        self.content
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }
}
