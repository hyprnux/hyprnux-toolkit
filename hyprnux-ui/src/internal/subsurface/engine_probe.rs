//! [`engine_probe`]: a zero-size widget whose sole job is observing the
//! ambient [`iced_wgpu::Engine`] the first time it draws, for low-level
//! `internal::subsurface` API consumers that drive their own
//! [`super::ItemSurfaceHost`]/[`super::Item`] instead of the `glass_item`
//! widget — `examples/subsurface_probe`, whose whole point is a
//! hand-rolled WGSL pipeline talking directly to the shared device, not
//! `glass_item`'s own content-drawing path.
//!
//! `glass_item` never needs this: its own `draw()` already receives the
//! ambient `&mut iced::Renderer` directly, so it calls
//! `wgpu_renderer.engine()` itself. This widget exists only because a
//! `subsurface_probe`-style consumer has no `draw()` of its own to read one
//! from — placing this once, anywhere in the view tree, is the only way
//! for such a consumer to ever see the engine at all.

use iced::advanced::widget::{self, Widget};
use iced::advanced::{layout, mouse, renderer};
use iced::{Element, Length, Rectangle, Size};

use super::registry;

/// Draws nothing and occupies no layout space; every frame, if the ambient
/// renderer is the `wgpu` `Primary` backend, records its `Engine` for
/// [`super::registry`]'s `last_engine()` to hand back later. Place it
/// anywhere in the view tree — e.g. wrapped in a zero-size `Space`-like
/// slot, or stacked behind real content.
pub fn engine_probe<'a, Message: 'a>() -> Element<'a, Message> {
    Element::new(EngineProbe {
        _marker: std::marker::PhantomData,
    })
}

struct EngineProbe<Message> {
    _marker: std::marker::PhantomData<Message>,
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for EngineProbe<Message> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(0.0), Length::Fixed(0.0))
    }

    fn layout(
        &mut self,
        _tree: &mut widget::Tree,
        _renderer: &iced::Renderer,
        _limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(Size::ZERO)
    }

    fn draw(
        &self,
        _tree: &widget::Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &renderer::Style,
        _layout: layout::Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        if let iced::Renderer::Primary(wgpu_renderer) = renderer {
            registry::handle().observe_engine(&wgpu_renderer.engine());
        }
    }
}
