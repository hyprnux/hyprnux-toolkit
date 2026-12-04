// This crate's docs are read with its private items
// (`cargo doc --document-private-items`), so a public item's doc may link to
// a private one; that build must stay free of warnings.
#![allow(rustdoc::private_intra_doc_links)]

// Design system layers
pub mod components;
pub mod icons;
pub mod primitives;
pub mod theme;
pub mod tokens;

// Runtime-configurable appearance: struct, config cascade, inotify watch,
// day/night system theme resolution — see `appearance::Appearance`. The
// model/cascade/day-night computation and the palette data model/parsing/
// accent math themselves live in the standalone, iced-free
// `hyprnux-appearance` crate; this module re-exports them and adds only the
// iced-bound plumbing (the palette-preview subprocess `iced::Task`, the
// system-theme subscription, the cascade watch).
pub mod appearance;

// Glass: the looks model apps draw and tag from (`glass::looks`: one material per look, the
// apps/shell/small slots, the fixed menu and dialog), with its Material/Role vocabulary. Lives
// in the iced-free `hyprnux-appearance` crate; re-exported here as-is so
// `crate::glass`/`hyprnux_ui::glass` resolve too. See that crate's `glass` module doc.
pub use hyprnux_appearance::glass;

// The standalone appearance-model crate `appearance` above re-exports
// from, under its own crate name — for a consumer that wants the
// iced-free model directly (`hyprnux_ui::appearance_core::appearance::…`)
// rather than through this crate's own `appearance`/`glass` re-exports.
pub use hyprnux_appearance as appearance_core;

// Contrast auditing (public) — see `contrast::audit_theme`
pub mod contrast;

// A tint drawn from an image, with an ink that reads on it.
pub mod tint;

// Hyprland `bind` text — parse/format, no i18n, no widget code.
// See that module's doc for why it sits here rather than under
// `primitives`/`components`.
pub mod shortcut;

// Vendored fonts (public) — see `fonts::load_fonts`
pub mod fonts;

// The pure GTK/Qt/Hyprland font + dark/light desktop-sync `Op`
// generator, re-exported as-is (this crate never applies its own `Op`s —
// `hyprnux-shell`/`hyprnux-settings` do, per that crate's own README).
pub use hyprnux_desktop_sync as desktop_sync;

// Compositor integration (public)
pub mod hyprland;

/// Lets this program reach Hyprland (`hyprctl`, its event socket). Every
/// app calls it once, first thing in `main()`; until then nothing in this
/// crate talks to the compositor, so the tests of an app never reach the
/// live session. See [`hyprland::hyprctl::allow_compositor`].
pub use hyprland::hyprctl::allow_compositor;

// App menus (File, Edit…): in the window, or on the desktop's menu bar
// through DBusMenu + `org_kde_kwin_appmenu`.
pub mod app_menu;

// Window-chrome state controller (public) — ties `components::window_chrome`
// to real `hyprland::window_control` dispatch/state. See `chrome::Controller`.
pub mod chrome;

// Internal implementation details (not re-exported)
pub(crate) mod internal;

// Render goldens: a component laid out and drawn headless, written as
// text. The crate's own tests, and other crates' with `test-support`.
#[cfg(any(test, feature = "test-support"))]
pub mod render_golden;

// What other crates' tests read of this crate, with `test-data`.
#[cfg(feature = "test-data")]
pub mod test_data;

// Public re-exports for liquid glass configuration
pub use internal::liquid_glass::config::LiquidGlassConfig;

// Public re-export for the backdrop-sampling glass preset — see
// `internal::glass_backdrop` module doc.
pub use internal::glass_backdrop::GlassPreset;

// Public re-export for the compositor "item surface" host — see
// `internal::subsurface` module doc. Low-level: talks
// directly to `ItemSurfaceHost`/`Item`, the way `examples/subsurface_probe`
// does with its own hand-rolled WGSL pipeline. Most consumers want
// `components::glass_item` (or `primitives::glass_pill`/`glass_panel`,
// which route through it automatically) instead.
pub use internal::subsurface::{HintShape, ItemHints};
#[cfg(target_os = "linux")]
pub use internal::subsurface::{Item, ItemCrop, ItemGeometry, ItemSurfaceHost, SubsurfaceError};

/// Compositor "item" glass — real liquid glass behind a small piece of UI
/// via a `wl_subsurface`. Most callers want
/// `components::glass_item` (or `primitives::glass_pill`/`glass_panel`,
/// which already route through it); this module is the setup half —
/// [`subsurface::attach`] and [`subsurface::ItemId`] — an application needs
/// alongside it. See `internal::subsurface`'s module doc for the full
/// mechanism.
pub mod subsurface {
    #[cfg(target_os = "linux")]
    pub use crate::internal::subsurface::engine_probe;
    pub use crate::internal::subsurface::{attach, ItemId};

    /// Best-effort readout of whether `glass_item` is currently taking the
    /// real compositor-glass path for this window: a host is connected and
    /// reports blur support, and `HYPRNUX_ITEM_GLASS` isn't `off`.
    ///
    /// "Best-effort" because the one condition this can't check from here
    /// is whether the running renderer backend is actually `wgpu`'s
    /// `Primary` (see `components::glass_item`'s module doc) — that's only
    /// observable from inside a widget's own `draw()`, which is also
    /// exactly where the host gets connected in the first place, so in
    /// practice this is accurate from the first frame any `glass_item` has
    /// drawn onward. Meant for diagnostics/labels (see
    /// `examples/showcase`'s "glass-items" page), not for gating behavior —
    /// `glass_item` itself already re-checks everything, per-item, every
    /// frame.
    pub fn is_compositor_active() -> bool {
        !crate::internal::subsurface::capability::env_disabled()
            && crate::internal::subsurface::registry::handle().capable()
    }

    /// Whether a `glass_item_with_hints` item is currently able to
    /// send `hyprglass_item_v1` hints for this window: same "best-effort"
    /// caveat as [`is_compositor_active`] (only observable once a
    /// `glass_item`/`glass_item_with_hints` has drawn at least one frame),
    /// and diagnostic-only for the identical reason — a caller never needs
    /// to check this before building `HintShape`/`ItemHints`, since every
    /// hint request is a documented no-op when it isn't.
    pub fn is_item_hints_active() -> bool {
        !crate::internal::subsurface::capability::env_disabled()
            && crate::internal::subsurface::registry::handle().supports_item_hints()
    }

    /// Event-driven notification of [`is_compositor_active`]'s value
    /// changing — no polling, see
    /// `internal::subsurface::capability::capability_changed_subscription`'s
    /// doc for the full mechanism (a background thread parked on a
    /// `Condvar`, woken only on a real flip). Emits the current value
    /// immediately on subscribe — so a page that starts listening after the
    /// flip already happened still gets the right answer right away —
    /// then again on every later change.
    ///
    /// Needed because a `view()` that calls [`is_compositor_active`]
    /// directly can only ever see whatever was true *before* the current
    /// frame's own `glass_item`s had a chance to connect (the host connects
    /// lazily, from inside a `glass_item`'s own `draw()`), and nothing
    /// re-runs `view()` afterwards — the readout would stay on "in-app
    /// fallback" while the compositor path is, in fact, already active. A
    /// consumer maps this into its own `Message` (e.g.
    /// `capability_changed().map(Message::GlassCapabilityChanged)`),
    /// includes it in `subscription()`, and stores the latest value in its
    /// own state instead of re-deriving it from `is_compositor_active()` in
    /// `view()`.
    pub fn capability_changed() -> iced::Subscription<bool> {
        crate::internal::subsurface::capability::capability_changed_subscription()
    }

    /// The most recent [`iced_wgpu::Engine`] any widget's `draw()` has
    /// observed in this window — `None` until at least one frame has drawn
    /// either a `glass_item` or an [`engine_probe`] widget.
    ///
    /// For low-level `ItemSurfaceHost`/`Item` API consumers only (see
    /// `examples/subsurface_probe`) — `glass_item` never needs this, since
    /// its own `draw()` already has the ambient renderer directly.
    #[cfg(target_os = "linux")]
    pub fn engine() -> Option<iced_wgpu::Engine> {
        crate::internal::subsurface::registry::handle().last_engine()
    }
}

/// Keyboard-shortcuts inhibitor setup — the window-level
/// half `components::shortcut_field` needs alongside it, the same "one more
/// identically-shaped `Task` to chain at window-open" pattern as
/// `subsurface`'s own module (see that module doc's comparison, and
/// `internal::shortcuts_inhibit`'s module doc for the full mechanism).
pub mod shortcuts_inhibit {
    pub use crate::internal::shortcuts_inhibit::attach;
}
