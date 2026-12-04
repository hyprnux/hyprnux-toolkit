//! `glass_item` — a piece of UI with **real, compositor-rendered liquid
//! glass** behind it, via a `wl_subsurface` carrying an
//! `ext-background-effect-v1` blur region (see
//! `internal::subsurface`'s module doc for the full mechanism). Falls back
//! to the existing in-app backdrop-sampling shader
//! (`internal::glass_backdrop`, unchanged) when the compositor can't do it
//! — a broken/absent hyprglass, a non-Wayland/non-`wgpu` renderer backend,
//! or `HYPRNUX_ITEM_GLASS=off`.
//!
//! `primitives::glass_panel`/`glass_pill` are thin wrappers over this
//! widget: every existing caller of those two (e.g.
//! `components::window_chrome`'s capsule clusters) gets real compositor
//! glass automatically wherever it's available, with their fallback look
//! completely unchanged.
//!
//! ## Capability
//!
//! A `glass_item` takes the compositor path only when *all* of:
//! 1. the running renderer is `iced::Renderer::Primary` (the `wgpu`
//!    backend — never true for the `tiny-skia` fallback, which has no
//!    concept of a second GPU surface at all);
//! 2. a host is connected for this window (see
//!    `internal::subsurface::attach`) and reports real
//!    `ext-background-effect-v1` blur support;
//! 3. `HYPRNUX_ITEM_GLASS` isn't set to `off`;
//! 4. it wasn't sitting underneath an in-app overlay last frame — see the
//!    "occluded" section below.
//!
//! Otherwise it draws exactly what `glass_panel` always has: the
//! `BackdropGlassProgram` shader behind the content, both in the ambient
//! renderer.
//!
//! ## Occluded by an in-app overlay
//!
//! A `glass_item`'s subsurface is *always* stacked above the host window's
//! own surface, regardless of where in the widget tree it was drawn. That's
//! fine when nothing else in the window covers it — but an in-app overlay
//! (a `menu_button` panel, a dialog panel, the modal scrim —
//! `internal::glass_backdrop::BackdropGlassProgram`-drawn content, all
//! rendered *into* the window's own surface) that visually sits on top of a
//! `glass_item` in the widget tree still loses to it at the compositor
//! level: the item's subsurface paints straight through the overlay.
//! Repro: showcase `--page glass-items --open-menu`.
//!
//! The workaround (only relevant while `theme.overlay_glass() ==
//! OverlayGlass::InApp`, the default — once overlays render through
//! `glass_item` too, `OverlayGlass::Compositor`, both live in the same
//! compositor stacking order and this problem disappears on its own; see
//! `theme::OverlayGlass`'s doc): the three call sites that
//! build an in-app overlay (`menu_button::menu_panel_surface`,
//! `feedback::dialog_panel_glass`, `feedback::modal_overlay`) wrap their
//! *in-app-path* output in `internal::subsurface::occluder`, which marks its
//! own bounds — plus how many items had already drawn this frame — in the
//! registry. `draw_compositor` below checks
//! [`registry::Handle::is_occluded`] *before* attempting the compositor path
//! at all: if this item sat underneath one of last frame's marks, it takes
//! the in-app fallback this frame instead (the exact same fallback
//! *rendering* path already taken when no host is connected), so the
//! overlay's own in-app glass blurs over it correctly.
//!
//! **Occluded is hidden, not evicted.** An occluded frame also calls
//! [`registry::Handle::occluded`], which keeps any existing subsurface
//! alive — parked far off-screen — rather than letting it fall out of the
//! registry the way an off-screen/clipped item does. Skipping the registry
//! entirely while occluded (the same as the off-screen case) would
//! flip-flop: evicted on the first occluded frame (tearing the
//! subsurface/`wgpu::Surface` down), which erases the bookkeeping
//! `is_occluded` itself depends on, which makes the *next* frame read as
//! "never drawn, not occluded" and recreate everything — repeating every
//! other frame for as long as the overlay stays open. See `registry.rs`'s
//! `FrameState` for the state machine that prevents this.
//!
//! One frame of lag is unavoidable (an item draws before any overlay later
//! in the same frame's tree can mark itself) and harmless — see
//! `internal::subsurface::occluder`'s module doc and `registry.rs`'s
//! `occludes` for the exact decision rule and why items *nested inside* an
//! overlay's own content are never affected by it.

use iced::advanced::text::Renderer as _;
use iced::advanced::widget::{self, tree, Widget};
use iced::advanced::{layout, mouse, renderer, Clipboard, Renderer as _, Shell};
use iced::widget::{container, Shader};
use iced::{Alignment, Element, Event, Length, Rectangle, Size, Transformation};

use crate::internal::glass_backdrop::{BackdropGlassProgram, GlassPreset};
use crate::internal::glass_key;
use crate::internal::subsurface::registry::RendererDefaults;
use crate::internal::subsurface::{capability, registry, ItemId};

// Re-exports — so a caller only needs this module for both the widget and
// its optional per-item glass-hint types, rather than reaching into
// `internal::subsurface` directly for the latter.
pub use crate::internal::subsurface::{HintShape, ItemHints};

/// Wraps `content` with real compositor liquid glass when available,
/// falling back to the in-app backdrop-sampling shader otherwise — see the
/// module doc for exactly when each path is taken.
///
/// `id` only names it in logs (`primitives::glass_panel`'s `label` doc):
/// each instance gets its own compositor item and fallback textures.
/// `content` is centered within `width`×`height`, matching `glass_panel`'s
/// existing layout exactly.
pub fn glass_item<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    width: Length,
    height: Length,
    preset: GlassPreset,
    id: &'static str,
) -> Element<'a, Message> {
    GlassItem::new(content.into(), width, height, preset, id, None).into()
}

/// [`glass_item`], plus per-item `hyprglass_item_v1` hints — a
/// preset name and/or a rounded clip shape sent to the compositor for this
/// item alone, see `internal::subsurface`'s "Per-item glass hints" module
/// doc section for the full mechanism. Harmless to call regardless of
/// compositor support: every hint request is a documented no-op when the
/// plugin doesn't implement this protocol (as of this writing, it never
/// does) or the manager global isn't currently bound — see
/// [`ItemHints`]/[`HintShape`]'s own docs.
///
/// A plain sibling function, not a builder (`glass_item(...).with_hints(...)`)
/// — this crate's own convention for an optional-parameter variant is a
/// second function with the extra argument tacked on (`list_row`/
/// `list_row_disabled`, `dialog_actions`/`dialog_actions_styled`,
/// `glass_panel`/`app_glass_panel`), never a stateful builder type; a
/// builder would also have to justify its own default/terminal-call shape
/// for a widget-constructing function that already returns a plain
/// `Element`, for no benefit here (there is exactly one extra parameter,
/// not an open set of independently-optional ones).
pub fn glass_item_with_hints<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    width: Length,
    height: Length,
    preset: GlassPreset,
    id: &'static str,
    hints: ItemHints,
) -> Element<'a, Message> {
    GlassItem::new(content.into(), width, height, preset, id, Some(hints)).into()
}

struct GlassItem<'a, Message> {
    id: &'static str,
    width: Length,
    height: Length,
    /// `content`, pre-centered — the exact same
    /// `container(...).align_x(Center).align_y(Center)` wrapper
    /// `glass_panel` builds around its content. Kept as a single child (rather
    /// than laying `content` out ourselves) so this widget doesn't need to
    /// reimplement `container`'s own centering/sizing rules.
    content: Element<'a, Message>,
    /// Fallback-only: the real `BackdropGlassProgram` shader, drawn behind
    /// `content` in the ambient renderer exactly as `glass_panel` always
    /// has. Always constructed (never `Option`) so this widget's `children()`
    /// shape — and therefore its `widget::Tree` diffing — never changes
    /// based on which path a given frame happens to take.
    backdrop: Element<'a, Message>,
    /// `None` for a plain [`glass_item`] (no hint object is ever created for
    /// this item); `Some` for [`glass_item_with_hints`], forwarded to
    /// `registry::Handle::visible` on every `draw_compositor` call.
    hints: Option<ItemHints>,
}

impl<'a, Message: 'a> GlassItem<'a, Message> {
    fn new(
        content: Element<'a, Message>,
        width: Length,
        height: Length,
        preset: GlassPreset,
        id: &'static str,
        hints: Option<ItemHints>,
    ) -> Self {
        // A `Length::Shrink` axis hugs `content` there (see `layout`):
        // a `Fill` wrapper would stretch it to the available space instead.
        let hug = |length: Length| {
            if length == Length::Shrink {
                Length::Shrink
            } else {
                Length::Fill
            }
        };
        let content = container(content)
            .width(hug(width))
            .height(hug(height))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .into();
        let backdrop = Shader::new(BackdropGlassProgram::new(preset, id))
            .width(Length::Fill)
            .height(Length::Fill)
            .into();

        Self {
            id,
            width,
            height,
            content,
            backdrop,
            hints,
        }
    }
}

/// This instance's compositor item: its label and a number no other
/// instance has, kept in the widget's tree state so it holds across frames.
struct ItemKey(ItemId);

impl<'a, Message: 'a> Widget<Message, iced::Theme, iced::Renderer> for GlassItem<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<ItemKey>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(ItemKey(ItemId::from(format!(
            "{}#{}",
            self.id,
            glass_key::next()
        ))))
    }

    fn children(&self) -> Vec<widget::Tree> {
        vec![
            widget::Tree::new(&self.content),
            widget::Tree::new(&self.backdrop),
        ]
    }

    fn diff(&self, tree: &mut widget::Tree) {
        tree.diff_children(&[self.content.as_widget(), self.backdrop.as_widget()]);
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.width, self.height)
    }

    fn size_hint(&self) -> Size<Length> {
        self.size()
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        // Content first, so a `Length::Shrink` axis can resolve to its
        // measured size (a content-driven dialog). On a `Fill`/`Fixed` axis
        // the wrapper built in `new` fills `limits.max()`, which is exactly
        // what that axis resolves to.
        let limits = limits.width(self.width).height(self.height);
        let content_node =
            self.content
                .as_widget_mut()
                .layout(&mut tree.children[0], renderer, &limits.loose());
        let size = limits.resolve(self.width, self.height, content_node.size());
        let child_limits = layout::Limits::new(Size::ZERO, size);

        let backdrop_node =
            self.backdrop
                .as_widget_mut()
                .layout(&mut tree.children[1], renderer, &child_limits);

        layout::Node::with_children(size, vec![content_node, backdrop_node])
    }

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
        let mut children = layout.children();
        let content_layout = children
            .next()
            .expect("GlassItem::layout always lays out content first");

        // The fallback shader has no interactive state of its own — only
        // `content` (the actual UI) ever needs events. This holds
        // regardless of which path `draw()` takes this frame: the
        // compositor path never intercepts input either (the item's own
        // subsurface has an empty input region — see
        // `internal::subsurface::item::Item::create` — so the parent
        // surface, i.e. this same widget tree, is exactly what receives
        // the event either way).
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            content_layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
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
        let mut children = layout.children();
        let content_layout = children
            .next()
            .expect("GlassItem::layout always lays out content first");
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            content_layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn operate(
        &mut self,
        tree: &mut widget::Tree,
        layout: layout::Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        let mut children = layout.children();
        let content_layout = children
            .next()
            .expect("GlassItem::layout always lays out content first");
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                content_layout,
                renderer,
                operation,
            );
        });
    }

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
        let bounds = layout.bounds();
        let mut children = layout.children();
        let content_layout = children
            .next()
            .expect("GlassItem::layout always lays out content first");
        let backdrop_layout = children
            .next()
            .expect("GlassItem::layout always lays out the fallback shader second");

        let drew_via_compositor = self.draw_compositor(
            tree,
            renderer,
            theme,
            style,
            bounds,
            content_layout,
            cursor,
            viewport,
        );

        if !drew_via_compositor {
            self.backdrop.as_widget().draw(
                &tree.children[1],
                renderer,
                theme,
                style,
                backdrop_layout,
                cursor,
                viewport,
            );
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                content_layout,
                cursor,
                viewport,
            );
        }
    }
}

impl<'a, Message: 'a> GlassItem<'a, Message> {
    /// Tries the real compositor-glass path; returns `true` if it drew
    /// (meaning the ambient renderer must draw *nothing* for this item —
    /// its content already landed in the item's own subsurface) or `false`
    /// if the caller should run the fallback path instead. See the module
    /// doc's "Capability" section for the exact conditions.
    #[allow(clippy::too_many_arguments)]
    fn draw_compositor(
        &self,
        tree: &widget::Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        bounds: Rectangle,
        content_layout: layout::Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) -> bool {
        if capability::env_disabled() {
            return false;
        }

        let id = tree.state.downcast_ref::<ItemKey>().0.clone();

        // Occluder check: made before anything else below touches the
        // registry at all — an occluded item takes the exact same fallback
        // *rendering* path as "no host"/`Secondary` renderer/`env_disabled`
        // (this same `return false`), but must not simply skip the registry
        // altogether the way those do: `Handle::occluded` keeps any existing
        // subsurface alive-but-hidden instead of letting `present_all`'s
        // eviction loop drop it — see that method's doc for the flip-flop
        // evict/recreate cycle this avoids, and this module's "occluded" doc
        // section for the full mechanism.
        if registry::handle().is_occluded(&id, bounds) {
            registry::handle().occluded(&id, bounds);
            return false;
        }

        // A `Secondary` (tiny-skia) renderer would explain a persistent
        // fallback with zero related error output, since that branch is a
        // silent, expected `return false` below — log it once, gated the
        // same as `internal::subsurface`'s own attach/connect milestones
        // (see `capability::debug_enabled`'s doc), since this is the one
        // capability condition that can only ever be observed from inside
        // a widget's own `draw()`.
        if capability::debug_enabled() {
            static LOGGED_BACKEND: std::sync::Once = std::sync::Once::new();
            LOGGED_BACKEND.call_once(|| {
                eprintln!(
                    "hyprnux_ui::subsurface: renderer backend is {}",
                    match renderer {
                        iced::Renderer::Primary(_) => "Primary (wgpu)",
                        iced::Renderer::Secondary(_) => "Secondary (tiny-skia)",
                    }
                );
            });
        }

        let iced::Renderer::Primary(wgpu_renderer) = renderer else {
            return false;
        };

        let registry = registry::handle();
        registry.ensure_presenter(wgpu_renderer);
        let engine = wgpu_renderer.engine();
        // Read via the `iced_core::Renderer` trait (`Renderer as _` above)
        // so a freshly created item renderer inherits the app's real
        // configured defaults rather than iced's own built-in ones — see
        // `registry::Handle::visible`'s doc for why this matters.
        let defaults = RendererDefaults {
            font: wgpu_renderer.default_font(),
            size: wgpu_renderer.default_size(),
        };

        registry
            .visible(
                id,
                bounds,
                *viewport,
                &engine,
                defaults,
                self.hints.as_ref(),
                |item_renderer| {
                    item_renderer.reset(Rectangle::with_size(bounds.size()));

                    // The compositor supplies blur/refraction *and* tint:
                    // hyprglass's subsurfaces preset (e.g. `item-clear` in
                    // the user's Hyprland config) paints the per-item tint
                    // from its own global config. This item's own texture
                    // must therefore carry only `content` (icons/text) on a
                    // fully transparent background — no client-side tint
                    // quad here — so it composites *with* the real glass
                    // rather than fighting it. `GlassPreset`'s tint fields
                    // only apply on the fallback path, baked into
                    // `backdrop`'s shader (see `new`).
                    //
                    // Translates every draw call this closure issues by
                    // `-bounds`, so content addressed at its normal,
                    // window-space `content_layout` bounds lands at (0, 0)
                    // in the item's own texture. Offsetting the layout
                    // (`Layout::with_offset`) would do the same; this crate
                    // uses the transformation form so `content_layout`
                    // itself never needs to be rebuilt.
                    item_renderer.with_transformation(
                        Transformation::translate(-bounds.x, -bounds.y),
                        |item_renderer| {
                            self.content.as_widget().draw(
                                &tree.children[0],
                                item_renderer,
                                theme,
                                style,
                                content_layout,
                                cursor,
                                viewport,
                            );
                        },
                    );
                },
            )
            .is_some()
    }
}

impl<'a, Message: 'a> From<GlassItem<'a, Message>> for Element<'a, Message> {
    fn from(widget: GlassItem<'a, Message>) -> Self {
        Element::new(widget)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item_id(label: &'static str) -> ItemId {
        let element: Element<'static, ()> = glass_item(
            iced::widget::Space::new(),
            Length::Fixed(10.0),
            Length::Fixed(10.0),
            GlassPreset::default(),
            label,
        );
        let tree = widget::Tree::new(&element);
        tree.state.downcast_ref::<ItemKey>().0.clone()
    }

    /// Two items with the same label still get compositor items of their
    /// own, named after the label.
    #[test]
    fn two_items_with_one_label_get_their_own_compositor_item() {
        let (a, b) = (item_id("same"), item_id("same"));
        assert_ne!(a, b);
        assert!(a.to_string().starts_with("same#"), "{a}");
    }
}
