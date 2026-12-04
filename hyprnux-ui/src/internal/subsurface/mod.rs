//! Compositor "item" surfaces — real liquid glass *behind* a small piece
//! of UI (a pill, a toolbar, a round button), the same mechanism macOS
//! calls `CABackdropLayer`: a `wl_subsurface` of the host window, carrying
//! an `ext-background-effect-v1` blur region, with the item's own tint and
//! icons painted on top and alpha exactly 0 everywhere outside its shape.
//!
//! A patched compositor (hyprglass) renders the glass itself, at the point
//! in its own render pass where it draws the subsurface, so the lens
//! samples the desktop, any window glass, and the window's already-painted
//! content beneath it in one pass. This module only ever speaks the
//! *client* side of that contract.
//!
//! ## Why a second Wayland connection is safe here
//!
//! [`ItemSurfaceHost::connect`] wraps the *same* `wl_display` the host
//! toolkit (iced/winit) already owns via
//! `wayland_backend::client::Backend::from_foreign_display` — this does
//! not fork the connection or open a second socket, it's a second Rust
//! handle onto the one real libwayland connection. Wrapping that in our
//! own [`wayland_client::Connection`] and creating our own
//! [`wayland_client::EventQueue`] from it gives this module a dispatch
//! group the *server* has no notion of: Wayland queues are a purely
//! client-side grouping, so objects we bind to our queue are never
//! touched by winit's own event loop, and vice versa. This queue is never
//! *read* by this module at all (see `host.rs`'s "Never blocks" section):
//! `ItemSurfaceHost::connect` only ever sends `get_registry` and flushes,
//! never rounds-tripping; [`ItemSurfaceHost::pump`]'s once-per-
//! `glass_item`-draw call only ever calls `dispatch_pending` (replaying
//! whatever winit's own event-loop read has already queued up onto this
//! queue) plus binding any newly-seen global — so there is nothing to
//! interleave with winit's own dispatch, and nothing here can ever contend
//! with winit's own `prepare_read`/`read` pairing on this one real
//! connection.
//!
//! ## Module layout
//!
//! - [`host`] — [`ItemSurfaceHost`]: connects and lazily binds the globals
//!   (see `host.rs`'s doc), and borrows iced's own wgpu
//!   instance/adapter/device/queue via an [`iced_wgpu::Engine`] rather than
//!   owning a private GPU context — see `host.rs`'s doc and `vendor/iced_wgpu-0.14.0/PATCH.md`.
//! - [`item`] — [`Item`]: one `wl_subsurface` + its own `wgpu::Surface`,
//!   created from a host, repositioned and rendered into per frame.
//! - [`item_id`] — [`ItemId`]: a glass item's stable cross-frame key.
//! - [`registry`][]: per-window (see its own "single-window assumption" doc)
//!   lifecycle for every live glass item — create/reposition/resize/
//!   present/gc — driven by `components::glass_item`'s widget `draw()` and
//!   the vendor-patched item-presenter hook.
//! - [`occluder`](mod@occluder) — a widget wrapper that marks an in-app overlay's own
//!   bounds so a `glass_item` sitting underneath it takes its in-app
//!   fallback instead of painting through it (a `wl_subsurface` is always
//!   stacked above the host window's own surface, regardless of the
//!   overlay's own place in the widget tree) — see its own module doc,
//!   `components::glass_item`'s module doc ("occluded" section), and
//!   `registry.rs`'s `occludes` for the full mechanism.
//! - [`attach`](mod@attach) — [`attach()`]: the `Task` an application runs once at
//!   window-open to make `glass_item` capable in that window.
//! - [`capability`]: the `HYPRNUX_ITEM_GLASS=off` escape hatch.
//! - [`state`][]: the private queue's `Dispatch` plumbing.
//! - [`error`][]: [`SubsurfaceError`].
//! - [`protocol`]: hand-generated client bindings for protocols
//!   `wayland-protocols` doesn't bundle — today, just
//!   [`protocol::hyprglass_item`].
//! - [`hints`] — [`HintShape`]/[`ItemHints`]: the pure per-item glass-hint
//!   data model — see this doc's "Per-item glass hints" section.
//!
//! ## Fallback
//!
//! [`ItemSurfaceHost::supports_blur`] is `false` when
//! `ext_background_effect_manager_v1` isn't advertised at all, or is
//! advertised without the `blur` capability bit (hyprglass not loaded, or
//! blur disabled) — callers should keep using the existing in-app
//! backdrop-glass shader (`internal::glass_backdrop`) in that case rather
//! than creating items that would render with no real glass under them.
//! Checking the capability bitmask the manager sends on bind (and on every
//! change) is a one-shot, cheap check — no per-frame protocol round-trip
//! needed to tell "protocol present but blur off" apart from "protocol
//! absent"; both take the same fallback branch. **Also `false` for a
//! short, bounded window right after a window opens** (see `host.rs`'s
//! "Never blocks" and "Fast initial resolution" sections): binding the
//! manager and observing its `capabilities` event
//! both happen off the thread that calls `connect()`, on a dedicated
//! background thread, rather than synchronously inside `connect()` itself
//! — resolved quickly there regardless of whether the app keeps drawing
//! new frames, specifically so this window can't stretch out into "forever"
//! for a page that draws once and goes idle — so this same fallback branch
//! is also what an item draws for those first frames — indistinguishable
//! from "hyprglass isn't loaded" from the caller's side, and just as
//! harmless, since the switch to the real path (once it comes) happens on
//! this same per-frame check, not a one-time decision. `components::glass_item`
//! is the widget that actually makes this choice per item, per frame; see
//! its own doc for the exact capability rule (host connected AND blur
//! supported AND the running renderer is the wgpu `Primary` backend AND
//! `HYPRNUX_ITEM_GLASS` isn't `off`).
//!
//! ## Per-item glass hints (`hyprglass_item_v1`)
//!
//! A second, optional protocol layered on top of everything above: a
//! per-surface hint object (`hyprglass_item_manager_v1`/
//! `hyprglass_item_v1`, `protocols/hyprglass-item-v1.xml`, generated
//! bindings in [`protocol::hyprglass_item`]) that tells the compositor
//! which named preset to render an item's glass with and what rounded-rect
//! shape to clip it to — see [`hints`] ([`HintShape`]/[`ItemHints`]) for
//! the data model and `item::Item::sync_hints` for the client-side send
//! logic. Like `ext-background-effect-v1`, the manager is bound lazily by
//! [`host::ItemSurfaceHost::pump`] (`host::ItemSurfaceHost::
//! supports_item_hints`) — but unlike every other global here, it is
//! explicitly expected to come and go *while this process keeps running*
//! (a hyprglass plugin reload), not just once at startup: [`state::HostState`]'s
//! own `Dispatch<WlRegistry>` impl special-cases `GlobalRemove` for
//! *this one global's name only* (every other global stays deliberately
//! unhandled, per `state.rs`'s own doc), and the protocol's own courtesy
//! `finished` event is handled the same way, both converging on one
//! `HostState::hyprglass_item_manager_gone` flag `bind_globals` consumes.
//! A later `Global` re-announcing the same interface re-binds it and bumps
//! `host::ItemSurfaceHost::item_hint_generation`, which is what makes every
//! live item's `item::Item::sync_hints` notice its own `hyprglass_item_v1`
//! object is now stale (tied to a manager the protocol guarantees stays
//! permanently inert once its creator is gone) and recreate a fresh one,
//! resending every hint unconditionally on it. With no global advertised at
//! all (a compositor or plugin that doesn't implement this protocol) every
//! one of these code paths simply never runs — no hint object is ever
//! created, no request is ever sent.
//!
//! `components::glass_item::glass_item` never touches any of
//! this; `components::glass_item::glass_item_with_hints` is the opt-in
//! entry point, used today only by the three `OverlayGlass::Compositor`
//! in-app-overlay call sites (`menu_button::menu_panel_surface`,
//! `feedback::dialog_panel_glass`, `feedback::modal_overlay`).
//!
//! ## Color pipeline
//!
//! An item's own [`iced_wgpu::Renderer`] shares its `Engine` with the host
//! window (see [`host`]'s doc), so it draws into an offscreen scene texture
//! in the *host's* negotiated format — **not always `Rgba16Float`**: which
//! format that is depends on `HYPRNUX_SURFACE_FORMAT`
//! (`vendor/iced_wgpu-0.14.0/src/window/compositor.rs`'s
//! `surface_format_mode`; unset defaults to `Rgba16Float` on this repo's HDR
//! setup, per `vendor/iced_wgpu-0.14.0/PATCH.md`'s "Item scene-target format
//! fix" and "Surface format modes"). It then presents through its *own*,
//! independently negotiated `wgpu::Surface` ([`item::Item::create`]), which
//! is where an item-specific choice lives: [`item::Item::create`]
//! prefers a non-sRGB 8-bit destination format (`Bgra8Unorm`/`Rgba8Unorm`)
//! over an sRGB one, regardless of host format.
//!
//! Which blit the vendor patch's `BlitMode` then needs (installed via
//! `iced_wgpu::Renderer::set_item_color_fixup` in `registry.rs`'s
//! `ensure_item`, selected per-frame in `blit_scene_to_frame`) depends on
//! *both* formats: a floating-point host (the `fp16`/default mode) holds
//! correctly composited, *premultiplied linear* color, so
//! `BlitMode::UnpremultiplyEncodePremultiply` manually unpremultiplies,
//! sRGB-encodes, and re-premultiplies on the way out, instead of letting a
//! mismatched sRGB destination's automatic hardware encode apply to
//! already-premultiplied linear values (`encode(c*a)` instead of the
//! correct `encode(c)*a`) — the failure that would make dark icons over
//! glass read thin/washed-out, and a light "tint" look like a solid white
//! veil. A non-sRGB, non-float host (`8bit`/`10bit` mode) already holds
//! values in the item destination's own convention, so `blit_scene_to_frame`
//! picks plain `BlitMode::Passthrough` for it instead — the same blit the
//! host window's own present path always uses. See
//! `vendor/iced_wgpu-0.14.0/PATCH.md`'s "Item color pipeline fix" and
//! "Surface format modes" for the full derivation; the host window's own
//! present path is untouched by any of this (`item_color_fixup` defaults
//! `false` and nothing outside this module ever sets it).

#[cfg(target_os = "linux")]
mod attach;
#[cfg(not(target_os = "linux"))]
#[path = "attach_not_linux.rs"]
mod attach;
pub(crate) mod capability;
#[cfg(target_os = "linux")]
mod engine_probe;
#[cfg(target_os = "linux")]
mod error;
#[cfg(target_os = "linux")]
mod geometry;
mod hints;
#[cfg(target_os = "linux")]
mod host;
#[cfg(target_os = "linux")]
mod item;
mod item_id;
mod occluder;
#[cfg(target_os = "linux")]
mod protocol;
#[cfg(target_os = "linux")]
pub(crate) mod registry;
#[cfg(not(target_os = "linux"))]
#[path = "registry_not_linux.rs"]
pub(crate) mod registry;
#[cfg(target_os = "linux")]
mod state;

pub use attach::attach;
#[cfg(target_os = "linux")]
pub use engine_probe::engine_probe;
#[cfg(target_os = "linux")]
pub use error::SubsurfaceError;
pub(crate) use hints::{overlay_hint_shape, OverlayKind};
pub use hints::{HintShape, ItemHints};
#[cfg(target_os = "linux")]
pub use host::ItemSurfaceHost;
#[cfg(target_os = "linux")]
pub use item::{Item, ItemCrop, ItemGeometry};
pub use item_id::ItemId;
pub(crate) use occluder::occluder;
