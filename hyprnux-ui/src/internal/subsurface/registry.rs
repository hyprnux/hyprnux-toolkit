//! [`Handle`]: the thread-local, per-window bookkeeping that turns "a
//! widget calls `draw()` every frame" into "a `wl_subsurface` exists,
//! stays positioned, and gets presented before the parent window commits".
//!
//! ## Single-window assumption
//!
//! This registry is one `thread_local!`, i.e. effectively a *singleton per
//! process* rather than genuinely per-window. That is fine for a
//! single-window application (the showcase, and every real hyprnux-shell
//! surface today: each is its own process) and is called out explicitly
//! here rather than silently baked in: a multi-window application that
//! wants glass items in more than one window needs this keyed by
//! `iced::window::Id` instead — not attempted in this stage.
//!
//! iced's own `update`/`view`/`draw` calls do all run on a single OS
//! thread (the winit event-loop thread), which is what makes
//! `thread_local!` safe for state — like this registry — that is only
//! ever touched from inside those calls. **A `Task`'s `.then()`/`.map()`
//! continuations are not covered by that guarantee**: they run wherever
//! iced's async executor happens to poll them, which in practice can be a
//! different OS thread than the one this `thread_local!` lives on. A
//! continuation that filled the registry directly would fill *a* thread's
//! `REGISTRY` that is not reliably the render thread's — every `glass_item`
//! would then see `pending_handles == None` forever and silently stay on
//! the fallback path. [`PENDING_WINDOW`] avoids that: a process-wide,
//! `Send`-safe mailbox a `Task` continuation can publish integers into
//! from any thread, drained into this thread-local registry by
//! [`Registry::ensure_host`] — which only ever runs from `draw()`, i.e.
//! the right thread.
//!
//! ## Lifecycle, per frame
//!
//! 1. [`attach`](super::attach::attach) (see `attach.rs`) records this
//!    window's raw Wayland display/surface pointers once, at window-open
//!    time.
//! 2. Every `glass_item` widget's `draw()` calls [`Handle::visible`] with
//!    its id/bounds and a closure to draw its content — the registry's own
//!    [`Registry::scale`] (kept fresh every frame, see its doc) supplies the
//!    scale factor, not the caller. The first
//!    call ever made (any item, any frame) lazily connects
//!    [`ItemSurfaceHost`] using the engine that call handed in (see
//!    `host.rs`'s doc on why that's possible without a private wgpu
//!    context) and installs this renderer's item-presenter hook
//!    (`vendor/iced_wgpu-0.14.0/PATCH.md`, "Item presenter hook"). Every
//!    call after that (already-connected host) instead pumps the host's
//!    private queue (`ItemSurfaceHost::pump`) so a live compositor
//!    capability change is actually observed — see that method's doc.
//!    Connecting never blocks *this thread*: the
//!    actual connect + initial bind/capability resolution happens on a
//!    background thread (`ItemSurfaceHost::connect_in_background`, see
//!    `host.rs`'s "Fast initial resolution" section), polled here with a
//!    non-blocking channel check, so [`Handle::capable`]/
//!    [`ItemSurfaceHost::supports_blur`] stay `false` — the same fallback
//!    branch as "hyprglass isn't loaded" — for a short, bounded window
//!    (typically resolved well within the first few drawn frames, and not
//!    dependent on how many of those frames actually happen) rather than
//!    an unbounded one; see `host.rs`'s "Never blocks" section for the full
//!    mechanism and why this never flickers back and forth once it does
//!    flip.
//! 3. [`Handle::visible`] creates the item's `wl_subsurface` on first sight
//!    of its id, repositions it on `bounds` changes, and recreates it on a
//!    size change (a subsurface's own wgpu surface isn't resizable in
//!    place — cheap enough at the item counts this is built for; resizing
//!    in place would be an optimization, not a correctness fix).
//!    Marks the item "seen" and runs the caller's closure against its
//!    private [`iced_wgpu::Renderer`] (wrapped, see [`ItemRenderer`]).
//! 4. At the very end of the *ambient* renderer's own `present()` (the
//!    vendor-patched hook), [`Registry::present_all`] runs: every item still
//!    marked "seen" gets rendered + presented through
//!    `iced_wgpu::window::compositor::present` (verbatim — the exact same
//!    offscreen-scene-texture-plus-blit path the main window uses) and its
//!    "seen" flag is cleared for the next frame; every item *not* marked
//!    seen (its widget wasn't drawn this frame — removed from the tree, or
//!    fully outside the current clip, see `glass_item.rs`) is dropped,
//!    tearing down its `wl_subsurface`.
//! 5. **Occluder handling.** A `glass_item` sitting underneath an
//!    open in-app overlay (a menu panel, a dialog panel, the modal scrim —
//!    see `components::glass_item`'s module doc, "occluded" section) calls
//!    [`Handle::occluded`] instead of step 2's [`Handle::visible`]: it keeps
//!    the item's entry `seen` (so step 4 doesn't drop it) but marks it
//!    `hidden`, parking its subsurface far off-screen instead of tearing it
//!    down. Step 4 skips render/present for a `hidden` entry entirely.
//!    When the overlay closes, the next ordinary [`Handle::visible`] call
//!    clears `hidden` and restores its real position — see `registry.rs`'s
//!    `FrameState` for the full state machine and why simply skipping
//!    `visible()` while occluded would flip-flop between evicting and
//!    recreating the item every other frame.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::panic::{self, AssertUnwindSafe};
use std::ptr::NonNull;
use std::sync::{Arc, Mutex, PoisonError};

use iced::advanced::graphics::Viewport;
use iced::{Color, Font, Pixels, Rectangle};
use iced_wgpu::graphics::compositor::SurfaceError;
use iced_wgpu::Engine;

use super::capability;
use super::error::SubsurfaceError;
use super::geometry::{item_crop, item_geometry, occludes, restack_pairs};
use super::hints::ItemHints;
use super::host::ItemSurfaceHost;
use super::item::Item;
use super::item_id::ItemId;

/// `iced::Renderer::Primary(inner)` always holds an `iced_wgpu::Renderer`
/// in this workspace (the `wgpu` feature is always enabled — see
/// `Cargo.toml`), but the *type* is the four-crate-wide fallback enum,
/// because that's what `iced::Element`'s default `Renderer` type parameter
/// actually is. An item's own renderer is kept wrapped in the same enum
/// (rather than as a bare `iced_wgpu::Renderer`) purely so it can be handed
/// straight to `Element::as_widget().draw(...)`, which requires exactly
/// this type — see `glass_item.rs`.
pub(super) type ItemRenderer = iced::Renderer;

/// Where [`Handle::occluded`] parks an
/// item's subsurface (both axes) while it's hidden. Far enough off any real
/// output that its last-committed buffer can never be visible, valid per
/// protocol (`wl_subsurface.set_position`'s own doc: "coordinates are not
/// restricted to the parent surface area, negative values are allowed"),
/// and touches nothing about the item's actual size/crop/viewport — see
/// that method's doc for why size/crop must stay untouched.
const HIDDEN_OFFSET: i32 = -100_000;

/// An ambient renderer's default font/text size, read via
/// `iced_core::Renderer::default_font()`/`default_size()` — see
/// [`Handle::visible`]'s doc for why a freshly created item renderer needs
/// these rather than iced's own built-in defaults.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RendererDefaults {
    pub(crate) font: Font,
    pub(crate) size: Pixels,
}

struct Entry {
    /// `None` only for the duration of a [`Handle::visible`] call that has
    /// taken it out to run the caller's `draw` closure outside the
    /// registry's own borrow — see that method's doc for why. Always
    /// `Some` again by the time [`Registry::present_all`] looks at it, since
    /// every `glass_item` in the tree has finished drawing (and thus put
    /// its renderer back) before the ambient renderer's own `present()`
    /// (which runs `present_all`) is reached.
    renderer: Option<ItemRenderer>,
    item: Item,
    bounds: Rectangle,
    /// Per-frame seen/hidden/draw-order bookkeeping — see [`FrameState`]'s
    /// doc. Grouped into its own small type (rather than three loose fields
    /// on `Entry`) so the exact state transitions `Handle::visible`/
    /// `Handle::occluded`/`Registry::present_all` apply are a single,
    /// pure, unit-tested source of truth instead of three call sites each
    /// hand-rolling the same bookkeeping slightly differently.
    frame: FrameState,
}

/// **The per-frame state machine behind `Entry`'s
/// `seen`/`hidden`/`draw_order_index` bookkeeping**, factored out
/// as a small, pure, `Copy` type specifically so it's unit-testable without
/// a real `Item`/wgpu/Wayland surface (`Entry` can't be constructed in a
/// test at all — it owns live compositor resources). `Handle::visible`,
/// `Handle::occluded`, and `Registry::present_all`'s eviction loop each call
/// exactly one of this type's methods rather than mutating `Entry`'s
/// fields inline, so the tests in this module exercise the *exact*
/// logic the real registry runs, not a parallel reimplementation of it.
///
/// The three transitions:
/// - [`Self::visible`] — an ordinary drawn-and-uncovered frame
///   (`Handle::visible`).
/// - [`Self::occluded`] — drawn, but sitting underneath an in-app overlay
///   this frame (`Handle::occluded`). Keeps `seen` (so
///   [`Self::should_evict`] stays `false` — this is what prevents a
///   flip-flop: an occluded item that skipped `Handle::visible` entirely
///   would leave `seen` `false`, get evicted and have its subsurface torn
///   down every single frame it stayed covered, then be recreated the
///   moment `is_occluded` next read a stale, reset `draw_order_index` as
///   "never drawn" and let it back onto the compositor path — repeating
///   every other frame for as long as the overlay stayed open) while marking
///   `hidden` (so `Registry::present_all` still skips render/present for
///   it, and `Registry::ensure_item` knows to force a reposition once it's
///   visible again).
/// - [`Self::reset_for_next_frame`] — `present_all`'s own per-frame
///   epilogue for an entry it keeps: clears `seen` for the *next* frame's
///   `visible`/`occluded` call to set again. Deliberately leaves `hidden`
///   and `draw_order_index` untouched — only a real [`Self::visible`] call
///   (an actual unhide) clears `hidden`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct FrameState {
    /// Set by [`Self::visible`]/[`Self::occluded`], cleared by
    /// [`Self::reset_for_next_frame`] — see the module doc's per-frame
    /// lifecycle. [`Self::should_evict`] is this field's negation.
    seen: bool,
    /// `true` while this item is occluded by an in-app overlay.
    /// `Registry::present_all` skips render/present for a `hidden` entry —
    /// its subsurface stays parked off-screen (`Handle::occluded`'s doc) —
    /// but keeps it registered rather than evicting it.
    hidden: bool,
    /// This item's `frame_order` index as of the last frame
    /// `Handle::visible` *or* `Handle::occluded` ran for it — `None` until
    /// the first time either ever has. Compared against
    /// [`Registry::occluders_prev`] by [`Handle::is_occluded`], which reads
    /// it *before* this frame's own call would overwrite it — see that
    /// method's doc for why last frame's value is exactly the one that
    /// check needs.
    draw_order_index: Option<usize>,
}

impl FrameState {
    /// [`Handle::visible`]'s transition: an ordinary drawn, uncovered
    /// frame. Always clears `hidden`, whether or not it was previously
    /// set — the one and only place a hidden item becomes visible again.
    fn visible(self, draw_order_index: usize) -> Self {
        Self {
            seen: true,
            hidden: false,
            draw_order_index: Some(draw_order_index),
        }
    }

    /// [`Handle::occluded`]'s transition: drawn, but covered by an
    /// in-app overlay this frame. Still advances `draw_order_index` (not
    /// left stale), so a *second* (or later) consecutive occluded frame
    /// keeps comparing correctly against `occluders_prev` too — this is
    /// what actually prevents the flip-flop: without it, the very next
    /// frame would see a stale/absent order and stop treating this item as
    /// occluded at all.
    fn occluded(self, draw_order_index: usize) -> Self {
        Self {
            seen: true,
            hidden: true,
            draw_order_index: Some(draw_order_index),
        }
    }

    /// `Registry::present_all`'s own per-frame epilogue for an entry
    /// [`Self::should_evict`] said to keep — see this type's doc for why
    /// `hidden`/`draw_order_index` are untouched here.
    fn reset_for_next_frame(self) -> Self {
        Self {
            seen: false,
            ..self
        }
    }

    /// What `Registry::present_all`'s eviction loop (a `HashMap::retain`)
    /// does with this state: evict (tearing the subsurface down) unless
    /// `seen`. An occluded-but-hidden item is still `seen` (see
    /// [`Self::occluded`]), so this is `false` for it — the whole
    /// mechanism, in one line.
    fn should_evict(self) -> bool {
        !self.seen
    }
}

struct Registry {
    /// Set once by [`Registry::take_pending_window`] (which drains
    /// [`PENDING_WINDOW`] — see its doc for why the hand-off from
    /// `attach()` can't fill this field directly); consumed the first time
    /// [`Handle::visible`] needs a host. Kept as raw pointers (not yet an
    /// [`ItemSurfaceHost`]) because connecting needs an [`Engine`], which
    /// isn't available until the first glass-item widget actually draws.
    pending_handles: Option<(NonNull<c_void>, NonNull<c_void>)>,
    /// The host window's scale factor — a widget's own `draw()` has no way
    /// to read this itself (iced widgets draw in logical pixels; only the
    /// compositor layer tracks the physical scale), so it must arrive this
    /// way. Refreshed every frame by [`Self::present_all`] from the *host
    /// renderer's own presented `Viewport`* (see `vendor/iced_wgpu-0.14.0/
    /// PATCH.md`'s "Item scale fix" — reading `window::scale_factor` once
    /// at `attach()` time would be too early to be reliable on a
    /// fractionally-scaled output and would never see a later output
    /// change). [`Self::ensure_item`] reads it when it builds
    /// or resizes an item's geometry, so a scale change is picked up on
    /// that item's very next drawn frame — the same one-frame "next drawn
    /// frame" latency every other registry state change already has (see
    /// `attach::attach`'s doc). Defaults to `1.0` before the very first
    /// `present_all` call.
    scale: f32,
    host: Option<ItemSurfaceHost>,
    /// `Some` while [`ItemSurfaceHost::connect_in_background`]'s spawned
    /// thread is still working — see [`Self::ensure_host`]. Polled with a
    /// non-blocking `try_recv()` every call; cleared (to `None`) the moment
    /// it yields a result, successful or not.
    connecting: Option<std::sync::mpsc::Receiver<Result<ItemSurfaceHost, SubsurfaceError>>>,
    /// Set once host connection has failed, so [`Handle::visible`] stops
    /// retrying (and logging) every single frame forever.
    host_failed: bool,
    items: HashMap<ItemId, Entry>,
    /// Items [`Registry::present_all`] gave up on for good this process —
    /// see that method's doc. Checked by [`Handle::visible`] so a caller
    /// keeps drawing its in-app fallback for this id forever after, rather
    /// than paying for a doomed create-item/render/evict cycle (and an
    /// error line) every single frame.
    failed_items: HashSet<ItemId>,
    /// The most recent [`Engine`] any widget's `draw()` has observed —
    /// see [`Handle::observe_engine`]. Exists purely so low-level API
    /// consumers (`examples/subsurface_probe`, which drives its own
    /// `ItemSurfaceHost`/`Item` instead of going through `glass_item`) have
    /// *some* way to reach an `Engine` at all: unlike `glass_item`, they
    /// have no `draw()` of their own to read one from.
    last_engine: Option<Engine>,
    /// Gates the `HYPRNUX_ITEM_GLASS_DEBUG=1` "first item created" line to
    /// once per process — every real resize/recreate after that is
    /// expected, per-item churn, not a milestone worth another line.
    logged_first_item: bool,
    /// Gates the `HYPRNUX_ITEM_GLASS_DEBUG=1` "first present" line to once
    /// per process — see [`Self::present_all`].
    logged_first_present: bool,
    /// This frame's [`Handle::visible`] calls, in call order — i.e. the
    /// draw-order-derived z-order every item should end up in, bottom to
    /// top. Pushed to by every `visible` call, drained (`std::mem::take`)
    /// and reconciled onto the compositor by [`Self::restack`] at the top
    /// of every [`Self::present_all`]. See the module's z-order design doc
    /// on `restack` for why this needs no other ordering input.
    frame_order: Vec<ItemId>,
    /// The order last actually applied to the compositor via
    /// [`Self::restack`] — kept across frames purely so that method can
    /// diff against it and skip re-issuing `place_above` when nothing
    /// changed (the overwhelmingly common case at a steady 60fps).
    stack_order: Vec<ItemId>,
    /// `Handle::capable()`'s resolved value as of the end of the last
    /// [`Self::ensure_host`] call — compared against the freshly-resolved
    /// value on every call so [`capability::notify_capability_changed`]
    /// fires exactly on a real flip (most commonly: once, the first frame a
    /// host connects and reports blur support), never on every frame a
    /// `glass_item` merely happens to draw. See `capability_changed()`'s
    /// doc for the consumer side.
    last_known_capable: bool,
    /// **Occluder marks** (see `glass_item.rs`'s module doc,
    /// "occluded" section, for the full mechanism this is part of). This
    /// frame's accumulated occluder marks — every [`super::occluder`](fn@super::occluder)-
    /// wrapped in-app overlay's own bounds, paired with its `frame_order`
    /// index at the moment it drew (i.e. how many [`Handle::visible`] calls
    /// had already happened) — pushed by [`Handle::mark_occluder`]. Swapped
    /// into [`Self::occluders_prev`] at the top of every
    /// [`Self::present_all`] — the exact same per-frame boundary
    /// `frame_order` itself is drained at — then left empty for this new
    /// frame to fill.
    occluders_current: Vec<(Rectangle, usize)>,
    /// Last frame's [`Self::occluders_current`] — what
    /// [`Handle::is_occluded`] checks a glass item's bounds against this
    /// frame. One frame stale by construction: a widget's own `draw()` runs
    /// before any in-app overlay drawn later in the same frame has had a
    /// chance to record its mark, so there is no way to react to *this*
    /// frame's overlay in the same frame it appears — see `glass_item.rs`'s
    /// module doc for why that lag is accepted rather than worked around.
    occluders_prev: Vec<(Rectangle, usize)>,
}

impl Default for Registry {
    fn default() -> Self {
        Self {
            pending_handles: None,
            scale: 1.0,
            host: None,
            connecting: None,
            host_failed: false,
            items: HashMap::new(),
            failed_items: HashSet::new(),
            last_engine: None,
            logged_first_item: false,
            logged_first_present: false,
            frame_order: Vec::new(),
            stack_order: Vec::new(),
            last_known_capable: false,
            occluders_current: Vec::new(),
            occluders_prev: Vec::new(),
        }
    }
}

thread_local! {
    /// Never dropped (`ManuallyDrop`, so no TLS destructor is registered
    /// for it at all). Its items own `wgpu::Surface`s and Wayland proxies
    /// on winit's display connection, and by the time a thread's TLS
    /// destructors run at process exit (`exit` -> `__call_tls_dtors`),
    /// that connection is already gone: dropping them then made the
    /// Vulkan driver marshal a request on a freed `wl_proxy`, a SIGSEGV
    /// on every close (leaving the process lingering while the crash is
    /// core-dumped). At exit the kernel and the
    /// compositor reclaim all of it anyway; during the app's life, items
    /// are still removed and dropped normally by [`Registry`]'s own gc.
    static REGISTRY: ManuallyDrop<RefCell<Registry>> =
        ManuallyDrop::new(RefCell::new(Registry::default()));
}

/// `attach()`'s raw Wayland `(display, parent_surface)` handles, narrowed
/// to `usize` bit patterns — a process-wide, `Send`-safe mailbox standing
/// in for [`Registry::pending_handles`], which cannot be filled directly
/// from `attach()`'s `Task` continuation:
/// that closure runs wherever iced's async executor (smol) happens to
/// poll it, which is not guaranteed to be the OS thread this module's
/// `thread_local!` `REGISTRY` lives on — the same thread every
/// `glass_item` widget's `draw()` (and therefore [`Registry::ensure_host`],
/// this mailbox's only reader) runs on. See the module doc's "Single-window
/// assumption" section for why it exists: a `NonNull<c_void>` pair
/// is `!Send` and could never cross that boundary safely at all —
/// writing it from the continuation would just quietly fill the wrong
/// thread's `thread_local!`. A `usize` bit pattern can travel here,
/// and is only ever reconstructed back into a pointer — never dereferenced
/// — once [`Registry::take_pending_window`] has drained it back on the
/// right thread.
///
/// Poison-tolerant (see [`publish_pending_window`]/[`Registry::take_pending_window`]):
/// a panic elsewhere while this lock is held must not permanently strand
/// every later `attach()`/`ensure_host` call on a lock that can never be
/// acquired again.
static PENDING_WINDOW: Mutex<Option<(usize, usize)>> = Mutex::new(None);

/// Publishes `attach()`'s resolved Wayland handles (as raw `usize` bit
/// patterns — see [`PENDING_WINDOW`]'s doc) for
/// [`Registry::take_pending_window`] to pick up the next time any
/// `glass_item` draws, on whatever thread that turns out to be. Safe to
/// call from any thread: nothing here dereferences a pointer, only stores
/// integers.
pub(crate) fn publish_pending_window(display: usize, parent_surface: usize) {
    let mut pending = PENDING_WINDOW
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    *pending = Some((display, parent_surface));
}

/// The registry's public interface — a zero-sized handle, so call sites
/// read as `registry::handle().visible(...)` rather than reaching for the
/// `thread_local!` directly.
pub(crate) struct Handle;

pub(crate) fn handle() -> Handle {
    Handle
}

impl Handle {
    /// Whether a host is connected *and* currently reports real compositor
    /// blur support. `false` before the first glass-item widget has drawn
    /// a single frame (the host connects lazily — see the module doc) as
    /// well as when hyprglass isn't loaded.
    pub(crate) fn capable(&self) -> bool {
        REGISTRY.with(|registry| {
            registry
                .borrow()
                .host
                .as_ref()
                .is_some_and(ItemSurfaceHost::supports_blur)
        })
    }

    /// Whether a host is connected *and* currently has
    /// `hyprglass_item_v1` hints bound — see
    /// [`ItemSurfaceHost::supports_item_hints`]'s doc. Diagnostic only
    /// (mirrors [`Self::capable`]'s own doc): a caller never needs to check
    /// this before passing [`ItemHints`] to `components::glass_item::
    /// glass_item_with_hints` — every hint request is a documented no-op on
    /// a compositor/plugin that doesn't support them.
    pub(crate) fn supports_item_hints(&self) -> bool {
        REGISTRY.with(|registry| {
            registry
                .borrow()
                .host
                .as_ref()
                .is_some_and(ItemSurfaceHost::supports_item_hints)
        })
    }

    /// Ensures a host exists (connecting lazily from `engine` on first
    /// call) and, if `id`'s bounds intersect `viewport`, ensures its
    /// subsurface exists/is positioned/sized correctly, marks it seen this
    /// frame, and runs `draw` against its private [`ItemRenderer`].
    ///
    /// `draw` runs with the registry's own borrow released, not "entirely
    /// inside" it: the renderer is taken out of its `Entry` first (see
    /// [`Entry::renderer`]'s doc), `draw` runs against that owned value,
    /// and it's put back afterwards. This is what makes it safe for `draw`
    /// to call back into `Handle` methods, including this one — which
    /// happens exactly when `content` passed to `glass_item` is itself
    /// (or contains) another `glass_item`: its `draw_compositor` calls
    /// `registry::handle().visible(...)` again, for a different `ItemId`,
    /// from inside this call's `draw`. Holding this method's own borrow
    /// across `draw` would make that a guaranteed
    /// `already borrowed: BorrowMutError` panic; nothing is borrowed while
    /// `draw` runs, so nesting degrades to "the inner item also goes
    /// through this same path", not a crash.
    ///
    /// `defaults` is the *ambient* renderer's own default font/text size
    /// (`wgpu_renderer.default_font()`/`.default_size()` in `glass_item.rs`,
    /// via the `iced_core::Renderer` trait) — threaded through so a freshly
    /// created item renderer (see `ensure_item`) inherits whatever the host
    /// application configured (`iced::application(...).default_font(...)`,
    /// etc.) instead of silently falling back to iced's own built-in
    /// default the moment an item takes the compositor path. Only read when
    /// an item's renderer is actually (re)created — an existing item's
    /// renderer keeps whatever defaults it was built with even if the
    /// app's defaults change later, same "set once, at creation" contract
    /// as everything else about an item's renderer instance. Bundled into
    /// one struct (rather than two more arguments) to keep this method
    /// under clippy's argument-count lint.
    ///
    /// `hints` is `None` for a plain `components::glass_item::
    /// glass_item` — no `hyprglass_item_v1` object is ever created for this
    /// `id`. `Some` (from `glass_item_with_hints`) threads through to `ensure_item`,
    /// which forwards it to `Item::sync_hints` every frame — see that
    /// method's doc.
    ///
    /// Returns `None` (without calling `draw`) when: no pending handles
    /// yet, the host failed to connect, the compositor doesn't support
    /// blur, `id`'s bounds don't intersect `viewport` at all (fully
    /// clipped/off-screen — see the module doc's step 4: simply not
    /// marking it seen leaves it to be torn down by the next
    /// `present_all`), `id` failed to render earlier and was given up on
    /// for good (see [`Registry::failed_items`]), or creating/resizing this
    /// particular item's subsurface failed. Every case means the same thing
    /// to a caller: draw the fallback path for this item, this frame.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn visible<R>(
        &self,
        id: ItemId,
        bounds: Rectangle,
        viewport: Rectangle,
        engine: &Engine,
        defaults: RendererDefaults,
        hints: Option<&ItemHints>,
        draw: impl FnOnce(&mut ItemRenderer) -> R,
    ) -> Option<R> {
        let mut renderer = REGISTRY.with(|registry| {
            let mut registry = registry.borrow_mut();
            registry.ensure_host(engine);

            if !registry
                .host
                .as_ref()
                .is_some_and(ItemSurfaceHost::supports_blur)
            {
                return None;
            }
            // `None` here means fully clipped/off-screen — disjoint from
            // `viewport` entirely. A non-`None`, *partial* intersection is the crop
            // case: threaded through to `ensure_item` below, which resolves
            // it into an `ItemCrop` (or `None` when `visible` covers all of
            // `bounds`) — see `item_crop`'s doc.
            let visible = bounds.intersection(&viewport)?;
            if registry.failed_items.contains(&id) {
                return None;
            }

            registry.ensure_item(&id, bounds, visible, engine, defaults, hints)?;
            // Records this frame's draw order for `present_all`'s
            // `restack` — see `Registry::frame_order`'s doc and the
            // module's z-order design doc. Pushed after every early return
            // above (clipped, failed, creation error) has already bailed,
            // so `frame_order` only ever contains items that actually got
            // an entry this frame. Before the `items` borrow below so both
            // can be live without aliasing `registry` twice.
            let draw_order_index = registry.frame_order.len();
            registry.frame_order.push(id.clone());
            let entry = registry.items.get_mut(&id)?;
            entry.frame = entry.frame.visible(draw_order_index);
            entry.renderer.take()
        })?;

        let result = draw(&mut renderer);

        REGISTRY.with(|registry| {
            // The entry can't have been dropped while `draw` ran — nothing
            // in this module removes an item outside `present_all`/`gc`,
            // both of which only ever run after every widget in the tree
            // (and thus this call) has already returned — but this still
            // degrades safely (the renderer is just dropped) rather than
            // panicking if that ever changes.
            if let Some(entry) = registry.borrow_mut().items.get_mut(&id) {
                entry.renderer = Some(renderer);
            }
        });

        Some(result)
    }

    /// Records `engine` as this thread's most recently observed one — see
    /// [`Registry::last_engine`]'s doc for who this is for.
    pub(crate) fn observe_engine(&self, engine: &Engine) {
        REGISTRY.with(|registry| registry.borrow_mut().last_engine = Some(engine.clone()));
    }

    /// The most recent [`Engine`] observed via [`Handle::observe_engine`],
    /// if any widget has drawn at least one frame yet.
    pub(crate) fn last_engine(&self) -> Option<Engine> {
        REGISTRY.with(|registry| registry.borrow().last_engine.clone())
    }

    /// Installs this registry's presenter on `renderer` if it doesn't have
    /// one yet — see `vendor/iced_wgpu-0.14.0/PATCH.md`'s "Item presenter
    /// hook" and this module's doc, step 4.
    pub(crate) fn ensure_presenter(&self, renderer: &mut iced_wgpu::Renderer) {
        if renderer.has_item_presenter() {
            return;
        }
        renderer.set_item_presenter(Arc::new(|engine: &Engine, scale: f32| {
            REGISTRY.with(|registry| registry.borrow_mut().present_all(engine, scale));
        }));
    }

    /// Whether `id`'s glass item, laid out
    /// at `bounds` this frame, sat underneath an in-app overlay drawn on top
    /// of it *last* frame — see [`occludes`] for the exact rule.
    /// `components::glass_item::GlassItem::draw_compositor` checks this
    /// before attempting the compositor path at all: an occluded item takes
    /// its in-app fallback for this frame instead (the same fallback it
    /// already takes when no host is connected), so an in-app overlay's own
    /// in-app glass correctly blurs over it instead of a `wl_subsurface`
    /// painting through the overlay on top. See `glass_item.rs`'s module
    /// doc, "occluded" section, for the full mechanism and why it is a
    /// stopgap until overlays render through the compositor too.
    ///
    /// Cheap on every frame no in-app overlay is open at all: `occludes`
    /// short-circuits on an empty `occluders_prev`, the overwhelmingly
    /// common case.
    pub(crate) fn is_occluded(&self, id: &ItemId, bounds: Rectangle) -> bool {
        REGISTRY.with(|registry| {
            let registry = registry.borrow();
            let item_order = registry
                .items
                .get(id)
                .and_then(|entry| entry.frame.draw_order_index);
            occludes(bounds, item_order, &registry.occluders_prev)
        })
    }

    /// Records `bounds` as covering
    /// everything drawn so far this frame — called by [`super::occluder`](fn@super::occluder)'s
    /// widget wrapper, from its own `draw()`, *before* it draws its wrapped
    /// content. See [`Registry::occluders_current`]'s doc for the field
    /// this feeds and [`occludes`] for how it's later read.
    pub(crate) fn mark_occluder(&self, bounds: Rectangle) {
        REGISTRY.with(|registry| {
            let mut registry = registry.borrow_mut();
            let mark_order = registry.frame_order.len();
            registry.occluders_current.push((bounds, mark_order));
        });
    }

    /// Called by
    /// `components::glass_item::GlassItem::draw_compositor` *instead of*
    /// [`Handle::visible`] on a frame [`Handle::is_occluded`] said `id` sat
    /// underneath an in-app overlay. Keeps any existing entry alive —
    /// `seen` (so `Registry::present_all`'s eviction loop doesn't drop it)
    /// and `hidden` (so that same loop skips render/present for it) — and
    /// advances its `draw_order_index` exactly like an ordinary
    /// `Handle::visible` call would, so a *second* consecutive occluded
    /// frame still compares correctly against `occluders_prev`.
    ///
    /// **Why this exists at all:** without it, an occluded item would
    /// simply never call `Handle::visible`, so it would never be marked
    /// `seen`, so `Registry::present_all` would evict it — tearing its
    /// subsurface and `wgpu::Surface` down — every single frame it stayed
    /// covered. The very next frame, `is_occluded` would find no entry at
    /// all (`draw_order_index: None`), read as "never drawn, not
    /// occluded", and let it back onto the compositor path, recreating
    /// everything — then evict it again the frame after. While an overlay
    /// stayed open this would flip-flop every other frame: real
    /// subsurface/`wgpu::Surface` churn, visibly flickering between the
    /// compositor and in-app glass paths.
    ///
    /// **Hiding an already-created item is a reposition, not a teardown or
    /// a resize.** Its `wp_viewport` destination/blur-region size and crop
    /// are left exactly as they were — a zero-size viewport destination is
    /// a protocol error (`item_crop`'s doc), and there is no correctness
    /// reason to touch either just to stop showing the item. Only
    /// `wl_subsurface.set_position` — already this crate's ordinary,
    /// every-frame reposition mechanism (`Registry::ensure_item`) — moves
    /// it to [`HIDDEN_OFFSET`], far enough off any real output that its
    /// last-committed buffer can never be visible again. `set_position`'s
    /// doc notes this state lives on the *parent* (the host window)'s own
    /// pending state and is promoted whenever the parent's `wl_surface`
    /// next commits — which happens this same frame regardless (the
    /// ambient/host renderer is mid-`present()`, which is what reached this
    /// call at all via the item-presenter hook) — so no extra render or
    /// commit of the *item's own* surface is needed to make the move take
    /// effect: nothing here calls [`Item::render`]. Issued only on the
    /// frame this item *becomes* hidden (`!was_hidden` below) — while it
    /// stays occluded across further frames, its subsurface is already
    /// parked, so there's nothing left to (re)send.
    ///
    /// Only acts when `id` already has a live `Entry` — an item that was
    /// never created (never drawn while capable, or the frame it first
    /// would have been happens to already be occluded) has no subsurface to
    /// hide, and its caller's own in-app fallback already covers it with no
    /// registry state needed at all.
    ///
    /// Restored — `hidden` cleared, position/crop set back to real
    /// `bounds` — by `Registry::ensure_item`/[`Handle::visible`] the next
    /// frame this item is unoccluded and visible again; see
    /// `ensure_item`'s doc for why it must force that reposition rather
    /// than only reacting to a `bounds` change.
    pub(crate) fn occluded(&self, id: &ItemId, bounds: Rectangle) {
        REGISTRY.with(|registry| {
            let mut registry = registry.borrow_mut();
            if !registry.items.contains_key(id) {
                return;
            }

            let draw_order_index = registry.frame_order.len();
            registry.frame_order.push(id.clone());

            let entry = registry
                .items
                .get_mut(id)
                .expect("just checked contains_key above, no reentrant mutation in between");
            let was_hidden = entry.frame.hidden;
            entry.frame = entry.frame.occluded(draw_order_index);
            entry.bounds = bounds;

            if !was_hidden {
                if let Err(error) = entry.item.set_position(HIDDEN_OFFSET, HIDDEN_OFFSET) {
                    eprintln!(
                        "hyprnux_ui::internal::subsurface: failed to hide occluded item \
                         {id}: {error}"
                    );
                }
            }
        });
    }
}

impl Registry {
    /// Drains [`PENDING_WINDOW`] (see its doc) into this thread-local
    /// registry's own `pending_handles` field. Called first thing every
    /// [`Self::ensure_host`] call — not only the first — so a second
    /// `attach()` call (e.g. a hypothetical re-attach after the window
    /// moves outputs) is picked up too, not just this window's very first
    /// one. The scale factor does not travel through this mailbox — see
    /// [`Registry::scale`]'s doc — only the raw Wayland handles do.
    ///
    /// This is the one place raw `usize` bits ever turn back into
    /// pointers: `NonNull::new` only checks for null, it never
    /// dereferences, so nothing unsafe happens here — the actual
    /// dereference is `ItemSurfaceHost::connect`'s, gated by its own
    /// `unsafe` block in [`Self::ensure_host`].
    fn take_pending_window(&mut self) {
        let Some((display_bits, parent_surface_bits)) = PENDING_WINDOW
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        else {
            return;
        };

        let display = NonNull::new(display_bits as *mut c_void);
        let parent_surface = NonNull::new(parent_surface_bits as *mut c_void);
        match (display, parent_surface) {
            (Some(display), Some(parent_surface)) => {
                if capability::debug_enabled() {
                    eprintln!("hyprnux_ui::subsurface: pending handles taken by the main thread");
                }
                self.pending_handles = Some((display, parent_surface));
            }
            // `attach()` only ever publishes non-null bits (see its own
            // `as_non_null_pair` check) — this degrades safely rather than
            // panicking if that invariant is ever violated, not because
            // it's expected to trigger.
            _ => eprintln!(
                "hyprnux_ui::internal::subsurface: attach() published a null Wayland handle — \
                 every glass_item in this window will stay on the in-app fallback"
            ),
        }
    }

    /// Connects the host lazily on first call — on a background thread
    /// (see [`ItemSurfaceHost::connect_in_background`]'s doc, and this
    /// module's own doc on `host.rs`'s "Fast initial resolution" section
    /// for why: relying only on this method's own *next* call, which
    /// happens only if something makes a `glass_item` draw again, means
    /// "resolves a frame or two later" can in practice mean "never" for a
    /// page that draws once and then sits idle) — then pumps its private
    /// queue on every call after that once connected, whether or not the
    /// background thread already finished — see [`ItemSurfaceHost::pump`]'s
    /// doc for why an already-connected host still needs work done here
    /// every frame (observing live `ext-background-effect-v1` capability
    /// changes), not just once at connect time.
    ///
    /// Always resolves and compares [`Handle::capable`]'s value against
    /// [`Self::last_known_capable`] before returning — on every code path,
    /// including the already-connected `pump()` one above, since a host's
    /// reported blur support can flip after connect too (the doc comment
    /// above) — and fires [`capability::notify_capability_changed`] exactly
    /// on a real flip. This is the one place that resolved value can
    /// change, so it's the one place that needs to know about it.
    fn ensure_host(&mut self, engine: &Engine) {
        self.take_pending_window();

        if let Some(host) = self.host.as_mut() {
            host.pump();
        } else if let Some(receiver) = self.connecting.as_ref() {
            // Never blocks: `try_recv` is a plain, non-blocking channel
            // check (a `Mutex` lock, not a Wayland call) — safe to call
            // from `draw()` regardless of whether the background thread
            // has finished yet.
            match receiver.try_recv() {
                Ok(Ok(host)) => {
                    if capability::debug_enabled() {
                        eprintln!(
                            "hyprnux_ui::subsurface: host connected, supports_blur={}",
                            host.supports_blur()
                        );
                    }
                    self.host = Some(host);
                    self.connecting = None;
                }
                Ok(Err(error)) => {
                    self.host_failed = true;
                    self.connecting = None;
                    eprintln!(
                        "hyprnux_ui::internal::subsurface: failed to connect compositor item \
                         host — falling back to in-app glass for every item: {error}"
                    );
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    // Still connecting — checked again next frame.
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    // The spawned thread panicked before sending anything —
                    // degrade the same way an ordinary connect failure does
                    // rather than retrying a thread that already died.
                    self.host_failed = true;
                    self.connecting = None;
                    eprintln!(
                        "hyprnux_ui::internal::subsurface: background host-connect thread \
                         vanished without a result — falling back to in-app glass for every item"
                    );
                }
            }
        } else if !self.host_failed {
            if let Some((display, parent_surface)) = self.pending_handles {
                // Safety: `publish_pending_window` (via `attach()`) only
                // ever publishes handle bits that satisfy
                // `ItemSurfaceHost::connect`'s own safety contract (see
                // `attach.rs`), and that contract holds for as long as this
                // process keeps drawing glass items.
                self.connecting = Some(unsafe {
                    ItemSurfaceHost::connect_in_background(display, parent_surface, engine)
                });
            }
        }

        let is_capable = self
            .host
            .as_ref()
            .is_some_and(ItemSurfaceHost::supports_blur);
        if is_capable != self.last_known_capable {
            self.last_known_capable = is_capable;
            capability::notify_capability_changed(is_capable);
        }
    }

    /// Creates `id`'s subsurface on first sight, recreates it on a size
    /// change, repositions it on a position-only change.
    ///
    /// `enable_background_effect` is always `true` here — `visible` only
    /// reaches this once `host.supports_blur()` is already known `true`,
    /// and every real glass item wants the effect (the probe's
    /// `--no-effect` control case is a low-level `Item`/`ItemSurfaceHost`
    /// API user, not a `glass_item` widget one).
    ///
    /// `hints` is forwarded to [`Item::sync_hints`] every time this
    /// runs — both the "unchanged size" branch (right after `set_crop`, the
    /// same "cheap, no-op when nothing changed" cadence that method already
    /// has) and the (re)create branch below (right after the fresh `Item`
    /// exists) — so hints stay in lockstep with the crop/blur-region updates
    /// already made at each of those two call sites.
    #[allow(clippy::too_many_arguments)]
    fn ensure_item(
        &mut self,
        id: &ItemId,
        bounds: Rectangle,
        visible: Rectangle,
        engine: &Engine,
        defaults: RendererDefaults,
        hints: Option<&ItemHints>,
    ) -> Option<()> {
        // Disjoint-field borrow of `self.host` alongside `self.items`
        // below — deliberately inlined here rather than taking
        // `host: &ItemSurfaceHost` as a parameter, which would force the
        // borrow checker to treat `self.host` and `self.items` as aliased
        // through `&mut self`, since `Handle::visible` (the only caller)
        // already needs its own borrow of `self.host` to check
        // `supports_blur` first.
        let host = self.host.as_ref()?;
        let geometry = item_geometry(bounds, self.scale);
        let crop = item_crop(bounds, visible, self.scale, geometry.physical_size());

        if let Some(entry) = self.items.get_mut(id) {
            let unchanged_size = entry.item.geometry().width == geometry.width
                && entry.item.geometry().height == geometry.height;
            if unchanged_size {
                // Also force a reposition on the frame this item
                // stops being hidden (`entry.frame.hidden`), even though
                // `bounds` itself may not have moved at all while it was
                // covered. While hidden, `Handle::occluded` parked its
                // subsurface at `HIDDEN_OFFSET` via this exact same
                // `Item::set_position` — which also overwrites `Item`'s own
                // recorded `geometry.x`/`.y` — so an unchanged-`bounds`
                // comparison alone would never notice its on-screen
                // position still needs restoring. `entry.frame.hidden`
                // itself is cleared moments later by the caller
                // (`Handle::visible`'s `entry.frame.visible(..)` call), not
                // here — see `FrameState::visible`'s doc.
                if entry.bounds.position() != bounds.position() || entry.frame.hidden {
                    if let Err(error) = entry.item.set_position(geometry.x, geometry.y) {
                        eprintln!(
                            "hyprnux_ui::internal::subsurface: failed to reposition item \
                             {id}: {error}"
                        );
                    }
                }
                // Unconditional, not gated on a change in `visible` alone:
                // `Item::set_crop` already no-ops (no Wayland requests) when
                // `crop` is unchanged, so this costs nothing on every
                // steady, non-scrolled frame while still picking up a
                // scroll-driven crop change the very next frame it happens.
                if let Err(error) = entry.item.set_crop(crop) {
                    eprintln!(
                        "hyprnux_ui::internal::subsurface: failed to crop item {id}: {error}"
                    );
                }
                entry.item.sync_hints(host, hints);
                entry.bounds = bounds;
                return Some(());
            }
        }

        // First sight, or a size change: (re)create. Removing the old
        // entry (if any) drops and tears its subsurface down before the
        // new one is created.
        self.items.remove(id);
        let mut item = match host.create_item(geometry, crop, true) {
            Ok(item) => item,
            Err(error) => {
                eprintln!("hyprnux_ui::internal::subsurface: failed to create item {id}: {error}");
                return None;
            }
        };
        item.sync_hints(host, hints);
        if !self.logged_first_item {
            self.logged_first_item = true;
            if capability::debug_enabled() {
                eprintln!("hyprnux_ui::subsurface: first item created ({id})");
            }
        }
        // `defaults` comes from the ambient renderer (see
        // `Handle::visible`'s doc) so default-styled content (e.g. a plain
        // `text(...)` with no explicit `.font()`/`.size()`) renders
        // identically whichever path — compositor or fallback shader — a
        // given frame happens to take, instead of silently switching to
        // iced's own built-in default the moment this branch runs.
        // Hyprnux patch — see
        // `vendor/iced_wgpu-0.14.0/PATCH.md`, "Item color pipeline fix":
        // opts this item's renderer into the manual unpremultiply/encode/
        // premultiply blit correction whenever its surface negotiated a
        // non-sRGB destination format (`Item::create`'s preference order) —
        // never set on the host window's own renderer, which stays on
        // the plain `Passthrough` blit.
        let mut wgpu_renderer =
            iced_wgpu::Renderer::new(engine.clone(), defaults.font, defaults.size);
        wgpu_renderer.set_item_color_fixup(true);
        let renderer = iced::Renderer::Primary(wgpu_renderer);
        self.items.insert(
            id.clone(),
            Entry {
                renderer: Some(renderer),
                item,
                bounds,
                // `FrameState::default()`: not yet seen, not hidden, no
                // draw order — all three set moments later, back in
                // `Handle::visible`'s `entry.frame.visible(..)` call, once
                // this frame's actual index is known.
                frame: FrameState::default(),
            },
        );
        Some(())
    }

    /// Presents every item marked `seen` this frame (clearing the flag for
    /// the next one) and drops every item that isn't — see the module
    /// doc's step 4. **Exception:** a `seen`-but-`hidden` entry (an
    /// item `Handle::occluded` kept alive this frame — see its doc) is kept
    /// exactly like any other `seen` entry, but skips render/present
    /// entirely; only a genuinely visible entry reaches the
    /// `iced_wgpu::window::compositor::present` call below. `engine` is
    /// unused (every item already carries
    /// its own engine-derived renderer — see `ensure_item`) but is threaded
    /// through from the presenter hook regardless, since a future
    /// multi-window registry (see the module doc's "single-window
    /// assumption") would need it to disambiguate which window's items
    /// this call is for.
    ///
    /// `scale` is the host renderer's own live `Viewport::scale_factor()`
    /// for the frame just presented — stored into [`Registry::scale`]
    /// before anything else below runs, so the *next* frame's
    /// [`Self::ensure_item`] calls build/position items against a
    /// currently-correct scale rather than whatever `attach()` saw once, at
    /// window-open time. See `vendor/iced_wgpu-0.14.0/PATCH.md`'s "Item
    /// scale fix".
    ///
    /// `entry.renderer` is `Some` for every item reached here: this runs
    /// from the *ambient* renderer's own `present()` (via the item-
    /// presenter hook), which is only ever reached after every widget in
    /// the tree — every `Handle::visible` call for this frame — has
    /// already returned its item's renderer (see that method's doc). The
    /// `None` arm below exists only to degrade safely if that invariant is
    /// ever violated, not because it's expected to trigger.
    ///
    /// Robustness contract: this must never let an item's failure escape as
    /// a process-wide panic. Two distinct hazards are handled differently:
    ///
    /// - A transient [`SurfaceError`] (`Timeout`/`Outdated`) means exactly
    ///   what it does for the host window's own surface — a resize race,
    ///   recoverable by simply trying again next frame — so the item is
    ///   kept and retried.
    /// - Anything worse (`Lost`/`OutOfMemory`/`Other`, or an unexpected
    ///   `wgpu` validation *panic* — `iced_wgpu::window::compositor::present`
    ///   calls into `wgpu` code that reports validation failures by
    ///   panicking through the device's uncaptured-error handler, not by
    ///   returning `Err`, see `vendor/iced_wgpu-0.14.0/PATCH.md`'s "Item
    ///   scene-target format fix") gets the item evicted (its subsurface
    ///   torn down by `Item`'s own `Drop`) and its id added to
    ///   [`Registry::failed_items`] so [`Handle::visible`] stops recreating
    ///   it — logged exactly once, right here, rather than every frame
    ///   forever.
    ///
    /// The `catch_unwind` below is a second line of defense, not the remedy
    /// for the format mismatch the doc above references (negotiating a
    /// matching format is what stops that from happening at all) — it
    /// exists for *other*, unanticipated `wgpu` validation panics this
    /// present call could someday hit on a driver/format combination
    /// nobody has tested yet. It cannot promise to catch every such panic
    /// cleanly: if a panic unwinds through a `Drop` that itself panics
    /// (as with an acquired-but-unpresented item `SurfaceTexture`'s own
    /// teardown), Rust aborts the process before any `catch_unwind` boundary
    /// runs, full stop. What it *does* reliably catch is every panic that
    /// does *not* have such a panicking destructor in its unwind path
    /// (logic bugs, `assert!`s, …), turning those into "this one item falls
    /// back" instead of "the whole process dies".
    fn present_all(&mut self, _engine: &Engine, scale: f32) {
        self.scale = scale;
        // Taken now (this frame's accumulated order), reconciled onto the
        // compositor by `restack` *after* the eviction loop below — see
        // that method's doc for why the ordering matters (an item this
        // same frame's present just evicted must already be gone from
        // `self.items` before `restack` looks at it).
        let frame_order = std::mem::take(&mut self.frame_order);
        // This frame's occluder marks become "last frame's" for the
        // *next* frame's `Handle::is_occluded` checks — the exact same
        // per-frame boundary `frame_order` itself is drained at, right
        // above. See `Registry::occluders_current`/`occluders_prev`'s docs.
        self.occluders_prev = std::mem::take(&mut self.occluders_current);
        self.items.retain(|id, entry| {
            if entry.frame.should_evict() {
                return false;
            }
            entry.frame = entry.frame.reset_for_next_frame();

            // An occluded item is kept (it was `seen`, above) but
            // neither rendered nor presented — its subsurface already sits
            // parked off-screen (`Handle::occluded`'s doc), so there is
            // nothing to paint or commit for it until it's visible again.
            // This is what prevents the flip-flop: the entry (and
            // its subsurface/`wgpu::Surface`) survives untouched for as
            // long as the item stays covered, instead of being evicted and
            // recreated on alternating frames.
            if entry.frame.hidden {
                return true;
            }

            let Some(iced::Renderer::Primary(wgpu_renderer)) = entry.renderer.as_mut() else {
                return true;
            };
            let geometry = entry.item.geometry();
            let (physical_width, physical_height) = geometry.physical_size();
            let viewport = Viewport::with_physical_size(
                iced::Size::new(physical_width, physical_height),
                geometry.scale as f32,
            );
            let surface = entry.item.surface_mut();

            let outcome = panic::catch_unwind(AssertUnwindSafe(|| {
                iced_wgpu::window::compositor::present(
                    wgpu_renderer,
                    surface,
                    &viewport,
                    Color::TRANSPARENT,
                    || {},
                )
            }));

            match outcome {
                Ok(Ok(())) => {
                    if !self.logged_first_present {
                        self.logged_first_present = true;
                        if capability::debug_enabled() {
                            eprintln!("hyprnux_ui::subsurface: first present succeeded");
                        }
                    }
                    true
                }
                // Transient — the parent's own resize handling already
                // reconfigures this item's surface on the next
                // `Handle::visible` call (see `Registry::ensure_item`'s
                // size-change branch); simply retrying is correct here,
                // matching how the host window's own event loop treats its
                // main surface.
                Ok(Err(error @ (SurfaceError::Timeout | SurfaceError::Outdated))) => {
                    eprintln!(
                        "hyprnux_ui::internal::subsurface: item {id} present hit a transient \
                         error, retrying next frame: {error:?}"
                    );
                    true
                }
                Ok(Err(error)) => {
                    eprintln!(
                        "hyprnux_ui::internal::subsurface: item {id} present failed \
                         unrecoverably, falling back to in-app glass for it from now on: {error:?}"
                    );
                    self.failed_items.insert(id.clone());
                    false
                }
                Err(panic) => {
                    let message = panic
                        .downcast_ref::<&str>()
                        .copied()
                        .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
                        .unwrap_or("<non-string panic payload>");
                    eprintln!(
                        "hyprnux_ui::internal::subsurface: item {id} present panicked, falling \
                         back to in-app glass for it from now on: {message}"
                    );
                    self.failed_items.insert(id.clone());
                    false
                }
            }
        });

        // Runs *after* the eviction loop above so an item this same frame's
        // present just evicted (a `false` return above) is already gone
        // from `self.items` — `restack` looks items up there and safely
        // skips an id it no longer finds.
        self.restack(&frame_order);
    }

    /// Reconciles compositor stacking order to `frame_order` (bottom to
    /// top) — see the module's z-order design doc for why the sequence of
    /// this frame's [`Handle::visible`] calls is already the correct order:
    /// iced's own draw model paints a widget drawn later on top of one
    /// drawn earlier, in the same region, and every `glass_item` calls
    /// `visible` exactly once per frame, in that same paint order —
    /// including a `Popover`'s overlay content, which iced draws in a
    /// separate, final pass after the base widget tree, so a `menu_button`
    /// panel opened over an already-drawn `glass_item` is always pushed
    /// after it and therefore always ends up on top, the same as opening it
    /// later would suggest.
    ///
    /// A no-op — no Wayland requests at all — when the order hasn't changed
    /// since the last call, the overwhelmingly common case (a stable frame,
    /// nothing opened/closed/reordered). When it has changed, walks
    /// adjacent pairs and re-issues `place_above` across the whole
    /// sequence rather than computing a minimal diff: correctness only
    /// requires ending in the right order, and a changed `frame_order`
    /// already means "a glass item appeared/disappeared/reordered this
    /// frame" — rare relative to steady 60fps frames, so the handful of
    /// extra `place_above` requests this costs is not worth a more
    /// elaborate diff. `WlSubsurface::place_above` state is part of a
    /// subsurface's own double-buffered pending state, promoted to visible
    /// on the parent's own next commit exactly like `set_position`/
    /// `set_crop` — see `item.rs`'s `Item::place_above` doc — so this needs
    /// no extra synchronization of its own.
    ///
    /// `frame_order` can contain a `hidden` item's id too
    /// (`Handle::occluded` pushes it exactly like `Handle::visible` does —
    /// see `FrameState`'s doc) — this needs no special-casing here. Its
    /// entry is still in `self.items` (occluded items are kept, not
    /// evicted), so it's found and `place_above`d like any other sibling;
    /// since it's parked off-screen, that `place_above` has no visible
    /// effect either way, and doesn't disturb the relative order of the two
    /// *visible* neighbors either side of it in the chain — `place_above`
    /// only ever states one pairwise relationship at a time.
    fn restack(&mut self, frame_order: &[ItemId]) {
        let Some(pairs) = restack_pairs(frame_order, &self.stack_order) else {
            return;
        };
        for (below_id, above_id) in pairs {
            if let (Some(below), Some(above)) = (self.items.get(below_id), self.items.get(above_id))
            {
                above.item.place_above(&below.item);
            }
        }
        // `Item::place_above` deliberately doesn't flush on its own (see its
        // doc) — this is the "once after the whole batch" flush it relies
        // on, so the queued `place_above` requests actually reach the
        // compositor even if no item's `render()`/`present()` happens to
        // run again before the next frame (e.g. every visible item stays
        // fully static after a pure z-order change).
        if let Some(host) = self.host.as_ref() {
            if let Err(error) = host.connection().flush() {
                eprintln!("hyprnux_ui::internal::subsurface: failed to flush restack: {error}");
            }
        }
        if capability::debug_enabled() {
            eprintln!(
                "hyprnux_ui::subsurface: z-order changed, restacked {} items",
                frame_order.len()
            );
        }
        self.stack_order = frame_order.to_vec();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- FrameState (occluded items survive eviction) --------------------
    //
    // `Entry` itself can't be built in a test (it owns a real `Item`, i.e.
    // live Wayland/wgpu resources), so these exercise `FrameState` directly
    // — the exact same state machine `Handle::visible`/`Handle::occluded`/
    // `Registry::present_all` call through on a real `Entry`, not a parallel
    // reimplementation of it (see `FrameState`'s doc).

    #[test]
    fn occluded_two_frames_in_a_row_is_never_evicted_and_keeps_advancing_its_order() {
        // Starts as an ordinary visible item (drawn 1st this frame, index 0).
        let mut state = FrameState::default().visible(0);
        assert!(!state.should_evict());

        // present_all's own per-frame epilogue for the frame it was visible.
        state = state.reset_for_next_frame();

        // Frame 1: occluded, at frame_order position 3.
        state = state.occluded(3);
        assert!(
            !state.should_evict(),
            "an occluded item must survive present_all's eviction loop — \
             this is the flip-flop bug itself if it doesn't"
        );
        assert!(state.hidden);
        assert_eq!(state.draw_order_index, Some(3));
        state = state.reset_for_next_frame();
        // `reset_for_next_frame` must not clear `hidden` — only a real
        // `visible()` unhide does.
        assert!(state.hidden);

        // Frame 2: occluded again, at a *different* frame_order position
        // (5) — an entry evicted after frame 1 would lose its
        // `draw_order_index` entirely, so frame 2 would see `None` here
        // instead of correctly advancing.
        state = state.occluded(5);
        assert!(!state.should_evict());
        assert!(state.hidden);
        assert_eq!(state.draw_order_index, Some(5));
    }

    #[test]
    fn unoccluded_after_a_hidden_stretch_goes_back_to_visible() {
        let mut state = FrameState::default().visible(0);
        state = state.reset_for_next_frame();
        state = state.occluded(2);
        state = state.reset_for_next_frame();
        state = state.occluded(4);
        state = state.reset_for_next_frame();
        assert!(state.hidden);

        // The overlay closes — `glass_item` takes the ordinary
        // `Handle::visible` path again.
        state = state.visible(7);
        assert!(!state.hidden);
        assert!(!state.should_evict());
        assert_eq!(state.draw_order_index, Some(7));
    }

    #[test]
    fn should_evict_is_true_only_when_never_marked_seen_this_frame() {
        let fresh = FrameState::default();
        assert!(fresh.should_evict());

        let drawn = fresh.visible(0);
        assert!(!drawn.should_evict());

        let after_present_all = drawn.reset_for_next_frame();
        assert!(
            after_present_all.should_evict(),
            "an item not re-drawn (nor re-occluded) the next frame must \
             still be evicted — occlusion only exempts a `hidden` entry, and \
             only for as long as `occluded()` keeps marking it `seen`"
        );
    }
}
