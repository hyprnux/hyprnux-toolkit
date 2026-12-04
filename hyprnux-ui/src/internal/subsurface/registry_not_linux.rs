#![forbid(unsafe_code)]
//! Off Linux there is no compositor "item surface" to host: this registry never connects, so every
//! `glass_item` takes its in-app fallback path, and nothing here talks to a window system.

use iced::{Font, Pixels, Rectangle};
use iced_wgpu::Engine;

use super::hints::ItemHints;
use super::item_id::ItemId;

/// `iced::Renderer`, as on Linux: what a compositor item's own renderer would be.
pub(super) type ItemRenderer = iced::Renderer;

/// An ambient renderer's default font/text size, as on Linux.
#[expect(
    dead_code,
    reason = "no item is drawn off Linux, so nothing reads the defaults"
)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct RendererDefaults {
    pub(crate) font: Font,
    pub(crate) size: Pixels,
}

/// The registry's handle, as on Linux; here it holds nothing and never reports a capability.
pub(crate) struct Handle;

pub(crate) fn handle() -> Handle {
    Handle
}

impl Handle {
    /// Never capable: there is no compositor host off Linux.
    pub(crate) fn capable(&self) -> bool {
        false
    }

    /// Never: there is no compositor host to take hints.
    pub(crate) fn supports_item_hints(&self) -> bool {
        false
    }

    /// Always `None`: the caller draws its in-app fallback.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn visible<R>(
        &self,
        _id: ItemId,
        _bounds: Rectangle,
        _viewport: Rectangle,
        _engine: &Engine,
        _defaults: RendererDefaults,
        _hints: Option<&ItemHints>,
        _draw: impl FnOnce(&mut ItemRenderer) -> R,
    ) -> Option<R> {
        None
    }

    /// No presenter to install.
    pub(crate) fn ensure_presenter(&self, _renderer: &mut iced_wgpu::Renderer) {}

    /// No item is ever hidden under an overlay: there is no item.
    pub(crate) fn is_occluded(&self, _id: &ItemId, _bounds: Rectangle) -> bool {
        false
    }

    /// Nothing reads the occluders off Linux.
    pub(crate) fn mark_occluder(&self, _bounds: Rectangle) {}

    /// No item to hide.
    pub(crate) fn occluded(&self, _id: &ItemId, _bounds: Rectangle) {}
}
