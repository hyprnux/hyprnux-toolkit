//! [`ItemSurfaceHost`]: binds a private Wayland connection onto the host
//! toolkit's existing `wl_display`, lazily resolves the globals a
//! "compositor item" (see `mod.rs`) needs, and owns the wgpu instance/
//! adapter/device items are rendered with.
//!
//! ## Never blocks
//!
//! [`ItemSurfaceHost::pump`] is called from a `glass_item` widget's
//! `draw()` (via `registry::Registry::ensure_host`), and the low-level
//! `examples/subsurface_probe` calls [`ItemSurfaceHost::connect`] from there
//! too — on the toolkit's main thread, against the *same* `wl_display`
//! winit's own event loop already owns (see `mod.rs`'s "Why a second
//! Wayland connection is safe here"). Neither may therefore issue a
//! blocking setup roundtrip (`wayland_client::globals::registry_queue_init`,
//! `EventQueue::roundtrip`) or an `EventQueue::prepare_read` +
//! `ReadEventsGuard::read` pair. That is the deadlock
//! `internal::shortcuts_inhibit`'s own "Never blocks" section documents in
//! full (see that module's doc for the complete `wl_display_read_events`
//! trace): once more than one reader has `prepare_read`-ed a display, a
//! reader whose read isn't the *last* one to reach the socket blocks until
//! every other prepared reader has also read; winit prepares its own read
//! on this exact thread as part of its ordinary event-loop pump —
//! continuously, not just once at startup — so a roundtrip, or a
//! `prepare_read`/`read` pair, issued from *inside* `draw()` can end up
//! waiting on a read that only completes once `draw()` itself returns and
//! control goes back to the event loop.
//!
//! So [`ItemSurfaceHost::connect`] only ever sends requests
//! (`wl_display.get_registry`) and flushes, then returns immediately — no
//! roundtrip of any kind, so **no global is bound yet** when it returns
//! (see [`ItemSurfaceHost::is_ready`]). `wl_compositor`/
//! `wl_subcompositor`/`wp_viewporter`/`ext_background_effect_manager_v1`'s
//! `Global` events are instead recorded (name + version only) by the
//! queue's own `Dispatch` impl ([`state::HostState`]), delivered whenever
//! winit reads the socket for its own purposes (which it does
//! continuously, elsewhere on this same thread — never from inside this
//! module's own call stack); [`ItemSurfaceHost::pump`] only ever calls
//! `EventQueue::dispatch_pending` — which replays events some *other*
//! reader has already read off the socket and queued up, never a syscall
//! itself, so it can never block — and binds each global via
//! `WlRegistry::bind` as soon as its `Global` event has been seen,
//! flushing the resulting bind requests.
//!
//! The `ext_background_effect_manager_v1` capability bitmask
//! ([`ItemSurfaceHost::supports_blur`]) is the same story one level deeper:
//! it only arrives as a `capabilities` event *after* the manager itself has
//! been bound, so it too fills in over a later frame or two rather than
//! being known synchronously the instant [`ItemSurfaceHost::connect`]
//! returns. The caller-visible effect is a documented one-or-few-frame
//! latency, not a correctness gap: `registry.rs`'s `Handle::visible`
//! treats "not capable yet" and "never capable" identically (both mean
//! "keep drawing the in-app fallback this frame"), and
//! `Registry::ensure_host` only ever notifies a real flip
//! (`last_known_capable`), never re-announcing the same value — so an item
//! simply keeps drawing its fallback for one or a few extra frames right
//! after its window opens, then switches once the compositor's answer has
//! actually arrived, with no flicker back and forth.
//!
//! ## Fast initial resolution, on a background thread
//!
//! "A frame or two" above assumes [`ItemSurfaceHost::pump`] gets called
//! again soon after connecting — which it only does when *something* makes
//! `glass_item` draw again (an animation, input, an unrelated redraw
//! elsewhere in the app). An application whose first frame is also close to
//! its *last* — a static page, or a screenshot/QA run that renders a
//! bounded, small number of frames before capturing — may never draw again
//! at all, in which case relying on incidental future frames means "a frame
//! or two" is actually **forever**: every `glass_item` would stay on the
//! in-app fallback for the rest of the run, even though hyprglass is right
//! there and working (light, translucent compositor glass would turn into a
//! noticeably darker in-app-shader look, because the compositor path never
//! got a chance to activate before the screenshot).
//!
//! So the *first-time* resolution happens off that thread entirely, which
//! keeps the "never block, never read" rule for *this* module's own
//! `connect`/`pump` (exactly as described above):
//! [`ItemSurfaceHost::connect_in_background`] spawns a dedicated OS thread
//! that connects and then calls [`ItemSurfaceHost::resolve_blocking`],
//! which *does* use ordinary blocking Wayland calls (`EventQueue::roundtrip`)
//! — safe here specifically because this thread is not the one driving
//! `draw()`/winit's event loop. This is not a workaround so much as the
//! library's own documented supported pattern for exactly this shape
//! (`wayland_client::EventQueue`'s own doc, "Multi-thread multi-queue app":
//! "each thread can use `EventQueue::blocking_dispatch()` on its own event
//! loop, and everything will 'Just Work'") — the hazard this whole module
//! exists to avoid is specifically *same-thread* reentrancy with winit's own
//! prepare-read/read pairing (a thread blocking on a read that can only be
//! satisfied once *that same thread* returns control to the code that would
//! issue it), not "any blocking Wayland call from any thread, ever".
//! `registry::Registry::ensure_host` polls the background thread's result
//! with a plain, non-blocking `Receiver::try_recv()` — itself just a
//! `Mutex` lock check, never a Wayland call — from `draw()`.
//!
//! [`ItemSurfaceHost::resolve_blocking`] is bounded, not a full replacement
//! for [`ItemSurfaceHost::pump`]'s own ongoing per-frame work: one
//! `roundtrip` to receive whatever the registry's initial `Global` burst
//! reveals (binding it immediately after), and a *second* one only if that
//! bound something worth waiting on an answer from
//! (`ext_background_effect_manager_v1`'s own `capabilities` event) — never
//! a third, and never a second when nothing was bound to answer it, since
//! waiting for a reply that will never come would block this thread
//! forever (harmless to the UI, since it's not the render thread, but still
//! a leaked thread doing nothing for the rest of the process). If a
//! particularly slow compositor doesn't finish within those two round
//! trips, [`ItemSurfaceHost::pump`]'s ordinary per-frame path (unaffected by
//! any of this) simply continues from wherever the background thread left
//! off — exactly as if this head start had never run at all.
//!
//! ## Waking an idle app to *pick up* the resolved host
//!
//! The background thread above only solves half the problem. A resolved
//! [`ItemSurfaceHost`] sits in `registry::Registry::connecting`'s channel
//! until something calls `registry::Registry::ensure_host` again — which
//! happens only when some `glass_item` draws again. A page whose theme
//! takes a while to build its first frame (observed: ~10s) but then goes
//! fully idle — no animation, no further input — draws exactly once, and
//! that one draw runs (and starts the background thread) *before* the
//! thread has a chance to finish; nothing ever draws again, so the ready
//! host would never be picked up, and the page would stay on the in-app
//! fallback for the rest of the run despite the background thread having
//! resolved everything in milliseconds. The background thread removes the
//! dependency of "resolution on incidental future frames to *make
//! progress*"; it does nothing for "promotion depends on incidental future
//! frames to *notice progress finished*" — a distinct gap, same root cause
//! (an idle app just never redraws), one level further down.
//!
//! The gap is closed by the one thing every application integrating this
//! crate already runs once, unconditionally, at window-open:
//! `subsurface::attach` (see `attach.rs`). Its `Task` resolves once the
//! window's raw handles are extracted and *also* waits — only on a Wayland
//! backend, where a host connection is ever attempted at all — for
//! [`host_resolved_signal`]'s future, fulfilled by
//! [`notify_host_resolved`] the moment [`ItemSurfaceHost::connect_in_background`]'s
//! spawned thread has a result. Once that future resolves, `attach`'s
//! `Task` produces its caller's `on_ready` message, which reaches
//! `update()` — and *any* message reaching `update()` makes iced redraw the
//! window (the same guarantee `attach.rs`'s own doc already relies on for a
//! different reason), which is what finally gives `Registry::ensure_host` a
//! reason to run again and `try_recv()` the already-waiting result. No
//! application code is needed beyond calling `attach`: every caller (the
//! showcase, `hyprnux-settings`, the droplet GUI) gets this automatically.
//!
//! [`host_resolved_signal`]/[`notify_host_resolved`] is a plain one-shot
//! latch behind a `static Mutex` (see [`HostResolved`]), the same shape as
//! `registry::PENDING_WINDOW`, for the same reason: producer (a background
//! thread) and consumer (whatever thread iced's async executor polls
//! `attach`'s `Task` on) share no other synchronization. It handles the
//! two races that matter: resolution finishing *before* `attach`'s `Task`
//! starts waiting (the state is already "fired", so a late
//! `host_resolved_signal` call resolves immediately instead of registering
//! a sender nothing will ever fire — see that function's doc), and no
//! `glass_item` ever drawing at all (no host connection is ever attempted,
//! so the signal never fires and `attach`'s future just stays pending
//! forever — harmless: it's one more never-resolving stream inside a
//! `Task::batch`/`Task::then` chain, which iced polls concurrently, not a
//! block on anything else in that batch).
//!
//! [`state::HostState`]: crate::internal::subsurface::state::HostState

use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::{Mutex, PoisonError};

use iced::futures::channel::oneshot;
use iced::wgpu;
use iced_wgpu::Engine;
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::{
    wl_compositor::WlCompositor, wl_subcompositor::WlSubcompositor, wl_surface::WlSurface,
};
use wayland_client::{
    backend::Backend, backend::ObjectId, Connection, Dispatch, EventQueue, Proxy, QueueHandle,
};
use wayland_protocols::ext::background_effect::v1::client::ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1;
use wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter;

use super::capability;
use super::error::SubsurfaceError;
use super::item::{Item, ItemCrop, ItemGeometry};
use super::protocol::hyprglass_item::hyprglass_item_manager_v1::HyprglassItemManagerV1;
use super::state::{GlobalInfo, HostState};

/// One-shot "the first background host resolution has finished" latch —
/// see [`host_resolved_signal`] (the consumer, `attach.rs`'s `attach()`)
/// and [`notify_host_resolved`] (the producer,
/// [`ItemSurfaceHost::connect_in_background`]'s spawned thread) for the
/// full mechanism this exists for: waking an otherwise-idle app so a
/// resolved-but-not-yet-picked-up host actually gets promoted — see the
/// module doc's "Fast initial resolution" section.
///
/// A plain `static Mutex`, not the thread-local `registry::Registry` —
/// both the producer (a background thread) and one possible consumer path
/// (whatever thread iced's async executor polls `attach()`'s `Task` on,
/// per that `Task`'s own doc) may run on neither the render thread nor
/// each other, the same reason `registry::PENDING_WINDOW` is a plain
/// `static` too.
enum HostResolved {
    /// Nothing has happened yet: no one is waiting, and resolution hasn't
    /// finished (or even started) either.
    Pending,
    /// `attach()`'s `Task` is parked on this sender, waiting.
    Waiting(oneshot::Sender<()>),
    /// Resolution has already finished — terminal: this whole mechanism
    /// models a *single* event per process (see the "single-window,
    /// process-lifetime" assumption `registry.rs`'s own module doc already
    /// makes throughout), not a repeating one, so nothing ever transitions
    /// out of this state.
    Fired,
}

static HOST_RESOLVED: Mutex<HostResolved> = Mutex::new(HostResolved::Pending);

/// Returns a future that resolves the moment [`notify_host_resolved`] is
/// (or already was) called — awaited by `attach.rs`'s `attach()` before it
/// produces its caller's `on_ready` message, so that message (and the
/// guaranteed redraw processing any message causes) reaches the app right
/// after the background host thread has an answer, rather than depending
/// on some unrelated future redraw to ever happen at all.
///
/// Handles both orderings: if [`notify_host_resolved`] already ran by the
/// time this is called (the background thread was fast, or this is called
/// late), the state is already [`HostResolved::Fired`] and this resolves
/// immediately instead of registering a sender nothing will ever fire —
/// the "don't lose the signal" race `attach()`'s own doc calls out.
pub(super) fn host_resolved_signal() -> oneshot::Receiver<()> {
    let (sender, receiver) = oneshot::channel();
    let mut state = HOST_RESOLVED.lock().unwrap_or_else(PoisonError::into_inner);
    // `HostResolved::Fired` is just a cheap, payload-free placeholder
    // here — always immediately overwritten by `register_waiter`'s own
    // return value on the very next line — the same "take ownership via a
    // throwaway placeholder" shape `notify_host_resolved` below already
    // uses, needed because matching on `HostResolved` by value (to move
    // a non-`Copy` `oneshot::Sender` out of `Waiting`) requires owning it,
    // not just borrowing through the `MutexGuard`.
    let previous = std::mem::replace(&mut *state, HostResolved::Fired);
    *state = register_waiter(previous, sender);
    receiver
}

/// Fires [`host_resolved_signal`]'s future, if anything is currently
/// waiting on it, and permanently marks resolution as having happened —
/// called exactly once, from [`ItemSurfaceHost::connect_in_background`]'s
/// spawned thread, right after it has a result (success *or* failure: both
/// mean "stop waiting", not just success). A no-op beyond that state
/// transition when nothing is waiting yet ([`HostResolved::Pending`]) or
/// this already fired once ([`HostResolved::Fired`]) — either way, a
/// [`host_resolved_signal`] call that arrives later still resolves
/// immediately, per that function's own `Fired` arm.
pub(super) fn notify_host_resolved() {
    let mut state = HOST_RESOLVED.lock().unwrap_or_else(PoisonError::into_inner);
    let previous = std::mem::replace(&mut *state, HostResolved::Fired);
    *state = fire_waiter(previous);
}

/// Pure transition behind [`host_resolved_signal`]: registering a fresh
/// `sender` against the latch's current `state`. Fires `sender`
/// immediately (rather than storing it) when `state` was already
/// [`HostResolved::Fired`] — the "don't lose the signal" race
/// `host_resolved_signal`'s own doc calls out — and otherwise stores it,
/// overwriting a hypothetical previous [`HostResolved::Waiting`] sender (a
/// second `attach()` call on this same process — see `registry.rs`'s
/// "single-window assumption"): the old sender is simply dropped, which
/// resolves *its* receiver's future to `Err(Canceled)` — `attach()` treats
/// that identically to a real signal (it only ever discards the
/// `Result`), so an overwritten wait is harmless, not lost. Split out from
/// the `static`-locking wrapper above purely so this logic is unit-testable
/// without a process-wide global — see the `tests` module below.
fn register_waiter(state: HostResolved, sender: oneshot::Sender<()>) -> HostResolved {
    match state {
        HostResolved::Fired => {
            let _ = sender.send(());
            HostResolved::Fired
        }
        HostResolved::Pending | HostResolved::Waiting(_) => HostResolved::Waiting(sender),
    }
}

/// Pure transition behind [`notify_host_resolved`]: fires `state`'s sender
/// if it has one ([`HostResolved::Waiting`]), a no-op otherwise
/// ([`HostResolved::Pending`]/already [`HostResolved::Fired`]) — either
/// way, always returns the terminal `Fired` state. Split out for the same
/// reason as [`register_waiter`].
fn fire_waiter(state: HostResolved) -> HostResolved {
    if let HostResolved::Waiting(sender) = state {
        let _ = sender.send(());
    }
    HostResolved::Fired
}

/// A private Wayland connection + wgpu context, ready to create compositor
/// "item" subsurfaces (see the module doc in `mod.rs`) parented to one
/// host toplevel surface.
///
/// One `ItemSurfaceHost` per host window: it holds the *parent* surface
/// fixed at construction time. A consumer with several glass-bearing
/// windows creates one host per window (each is cheap — a handful of
/// `wl_registry.bind` requests and one wgpu adapter/device reuse, done
/// once at startup).
pub struct ItemSurfaceHost {
    /// Kept alive for as long as any bound global or item proxy needs the
    /// connection to exist; besides `flush()` calls, only ever read/
    /// dispatched from [`Self::pump`] (see `mod.rs` — never from anywhere
    /// outside this module).
    connection: Connection,
    queue: EventQueue<HostState>,
    state: HostState,
    /// Kept to bind [`Self::compositor`]/[`Self::subcompositor`]/
    /// [`Self::viewporter`]/[`Self::background_effect_manager`] once each
    /// one's `Global` event has been observed — see [`Self::pump`].
    registry: WlRegistry,
    /// `None` until [`Self::pump`] has seen and bound this global — see
    /// [`Self::is_ready`]. Every real item needs all three of
    /// `compositor`/`subcompositor`/`viewporter`, blur or not.
    compositor: Option<WlCompositor>,
    subcompositor: Option<WlSubcompositor>,
    viewporter: Option<WpViewporter>,
    /// `None` when the compositor doesn't advertise
    /// `ext_background_effect_manager_v1` at all (or hasn't yet, see the
    /// module doc's "Never blocks" section) — distinct from
    /// [`ItemSurfaceHost::supports_blur`] returning `false`, which also
    /// covers "bound, but without the `blur` capability bit" and "bound,
    /// but its `capabilities` event hasn't arrived yet".
    background_effect_manager: Option<ExtBackgroundEffectManagerV1>,
    /// Bound lazily exactly like `background_effect_manager` above
    /// (same queue, same non-blocking discipline — see `Self::bind_globals`).
    /// `None` when the compositor doesn't advertise
    /// `hyprglass_item_manager_v1` at all (a plugin without this protocol —
    /// everything hint-related stays inert, see `item::Item::sync_hints`),
    /// hasn't been bound yet, or was removed/finished
    /// (`HostState::hyprglass_item_manager_gone`, consumed by
    /// `Self::bind_globals`) and hasn't reappeared.
    item_hint_manager: Option<HyprglassItemManagerV1>,
    /// Bumped every time `item_hint_manager` is (re)bound, including the
    /// very first bind — `0` means "never bound". Compared by every live
    /// `item::Item::sync_hints` against its own recorded generation to
    /// detect a `hyprglass_item_v1` object left over from a manager that's
    /// since gone away and come back (a hyprglass reload): per the protocol
    /// XML's own doc, an object tied to a dead manager stays permanently
    /// inert, so the only way back is a fresh `get_item` against the *new*
    /// manager — see `Self::item_hint_generation`'s doc and
    /// `item::needs_hint_recreate`.
    item_hint_generation: u32,
    parent_surface: WlSurface,
    /// Kept for building each item's `RawDisplayHandle` — see
    /// `Item::create`.
    display_ptr: NonNull<c_void>,
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    gpu_queue: wgpu::Queue,
}

// Safety: every field above is independently `Send` — `Connection`/
// `EventQueue`/every Wayland `Proxy` type here wraps a `wayland_backend`
// handle explicitly documented (and marked `unsafe impl Send`) as safe for
// exactly this: driving `blocking_dispatch`/`roundtrip` from a dedicated
// thread other than the one that owns the connection's "main" queue (see
// this module's doc, "Fast initial resolution"); every `wgpu` handle here
// is `Send + Sync` by wgpu's own design — except `display_ptr:
// NonNull<c_void>`, which is `!Send` only because a raw pointer carries no
// inherent thread-safety marker, not because this specific one isn't safe
// to move: it's a stable, process-lifetime handle (see `connect`'s safety
// contract) never dereferenced except under that same contract, regardless
// of which thread happens to call an accessor — the identical reasoning
// `registry::PENDING_WINDOW`'s doc already applies to this same pointer
// crossing a thread boundary via `attach()`'s `Task`, and
// `connect_in_background`'s own doc applies to it crossing one here.
unsafe impl Send for ItemSurfaceHost {}

impl ItemSurfaceHost {
    /// Connects to the Wayland display already backing `display` and
    /// reuses `engine`'s instance/adapter/device/queue to render items
    /// with. Sends `wl_display.get_registry` and flushes, then returns
    /// immediately — **no core global is bound yet** (see
    /// [`Self::is_ready`]/[`Self::pump`], and the module doc's "Never
    /// blocks" section for why a synchronous roundtrip here would be a
    /// deadlock if reached from inside a `glass_item` widget's `draw()` —
    /// which is where the low-level `examples/subsurface_probe` calls this
    /// directly, so it must never call anything that blocks;
    /// `registry::Registry::ensure_host` calls it only indirectly, from
    /// [`Self::connect_in_background`]'s spawned thread).
    ///
    /// `iced_wgpu` is patched (see `vendor/iced_wgpu-0.14.0/PATCH.md`,
    /// "Engine GPU-context accessors") so `engine` — obtained from
    /// `iced_wgpu::Renderer::engine()` inside a widget's `draw()`, see
    /// `registry.rs` — carries every handle needed here, rather than this
    /// host owning a private GPU context. That also means an item's
    /// surface is created against whatever backend iced's own compositor
    /// actually negotiated (including its graceful GL/EGL fallback when the
    /// Vulkan loader is misconfigured), rather than a second,
    /// independently-negotiated adapter that could disagree with it.
    ///
    /// # Safety
    ///
    /// - `display` must be a valid, live `wl_display*` for the Wayland
    ///   connection this process is already using (e.g. the pointer
    ///   `iced::window::run` hands back from `HasDisplayHandle`).
    /// - `parent_surface` must be a valid, live `wl_surface*` on that same
    ///   connection (e.g. from that same call's `HasWindowHandle`).
    /// - Both must remain valid for the entire lifetime of the returned
    ///   [`ItemSurfaceHost`] and every [`Item`] it creates — which in
    ///   practice means the host window must outlive them.
    pub unsafe fn connect(
        display: NonNull<c_void>,
        parent_surface: NonNull<c_void>,
        engine: &Engine,
    ) -> Result<Self, SubsurfaceError> {
        // ---- Wayland: attach to the existing connection ----------------
        //
        // `Backend::from_foreign_display` wraps the *same* C `wl_display`
        // winit already owns (it does not fork the connection or open a
        // second socket — see `mod.rs`). `Connection::from_backend` +
        // `new_event_queue` then give us a queue the server has no notion
        // of and winit's own dispatch never touches.
        let backend = unsafe { Backend::from_foreign_display(display.as_ptr().cast()) };
        let connection = Connection::from_backend(backend);

        let queue: EventQueue<HostState> = connection.new_event_queue();
        let qh: QueueHandle<HostState> = queue.handle();
        let registry = connection.display().get_registry(&qh, ());
        if let Err(error) = queue.flush() {
            return Err(SubsurfaceError::Connect(error.to_string()));
        }

        // Wrap the host window's own `wl_surface` pointer as a proxy on
        // *our* connection, purely so we can pass it as the `parent`
        // argument to `wl_subcompositor.get_subsurface` later (see
        // `item.rs`). This is a read-only reference — `ObjectId::from_ptr`
        // only inspects the proxy (checks its interface name, reads its
        // id) and installs no listener/user-data of its own, so winit's
        // own management of this exact object (input events, `enter`/
        // `leave`, …) is untouched, and it needs no roundtrip: the
        // connection's backend already knows this foreign object exists.
        // `Proxy::from_id` never sends anything either; it just makes the
        // id usable as a request argument.
        let parent_object_id =
            unsafe { ObjectId::from_ptr(WlSurface::interface(), parent_surface.as_ptr().cast()) }
                .map_err(|error| SubsurfaceError::Connect(error.to_string()))?;
        let parent_surface_proxy = WlSurface::from_id(&connection, parent_object_id)
            .map_err(|error| SubsurfaceError::Connect(error.to_string()))?;

        // ---- wgpu: reuse iced's own instance/adapter/device -------------
        //
        // See this fn's doc: these are `Arc`-backed handle clones, not a
        // second GPU context. `Engine::instance`/`adapter`/`device`/`queue`
        // come from the vendor patch (`PATCH.md`, "Engine GPU-context
        // accessors").
        let instance = engine.instance().clone();
        let adapter = engine.adapter().clone();
        let device = engine.device().clone();
        let gpu_queue = engine.queue().clone();

        Ok(Self {
            connection,
            queue,
            state: HostState::default(),
            registry,
            compositor: None,
            subcompositor: None,
            viewporter: None,
            background_effect_manager: None,
            item_hint_manager: None,
            item_hint_generation: 0,
            parent_surface: parent_surface_proxy,
            display_ptr: display,
            instance,
            adapter,
            device,
            gpu_queue,
        })
    }

    /// Spawns a dedicated OS thread that [`Self::connect`]s and then calls
    /// [`Self::resolve_blocking`] on it, returning immediately with a
    /// [`Receiver`](std::sync::mpsc::Receiver) `Registry::ensure_host`
    /// polls with a non-blocking `try_recv()` every frame — see the module
    /// doc's "Fast initial resolution" section for why this exists (without
    /// it, resolution depends entirely on incidental future redraws, which
    /// may never come) and why running the actual blocking calls on this
    /// separate thread is safe, unlike doing the same thing from `draw()`.
    ///
    /// # Safety
    /// Same contract as [`Self::connect`], upheld across the thread hand-off
    /// exactly like `super::registry::PENDING_WINDOW`'s identical
    /// raw-pointer-as-`usize` handoff for the same reason: `NonNull<c_void>`
    /// is `!Send`, an integer isn't, and nothing here ever dereferences one
    /// except [`Self::connect`] itself, under this same contract, on the
    /// spawned thread.
    pub(crate) unsafe fn connect_in_background(
        display: NonNull<c_void>,
        parent_surface: NonNull<c_void>,
        engine: &Engine,
    ) -> std::sync::mpsc::Receiver<Result<Self, SubsurfaceError>> {
        let (sender, receiver) = std::sync::mpsc::channel();
        let display_bits = display.as_ptr() as usize;
        let parent_surface_bits = parent_surface.as_ptr() as usize;
        let engine = engine.clone();
        std::thread::spawn(move || {
            let result = (|| {
                let display = NonNull::new(display_bits as *mut c_void)
                    .expect("non-null, checked by the caller before spawning this thread");
                let parent_surface = NonNull::new(parent_surface_bits as *mut c_void)
                    .expect("non-null, checked by the caller before spawning this thread");
                // Safety: forwarded from this fn's own caller-checked
                // contract (see its doc) — both pointers stay valid for the
                // process's lifetime once published, same as every other
                // consumer of `registry::PENDING_WINDOW`'s handles.
                let mut host = unsafe { Self::connect(display, parent_surface, &engine) }?;
                host.resolve_blocking();
                Ok(host)
            })();
            // A failed send only means `Registry` (and thus this channel's
            // receiver) was already dropped — the process is exiting, or
            // (single-window assumption) never going to check again —
            // nothing left to report to.
            let _ = sender.send(result);
            // Wakes `attach()`'s `Task`, if it's still waiting on
            // `host_resolved_signal()` — called *after* the send above, on
            // purpose: the `Mutex` lock this acquires is what gives a
            // thread woken by this signal a happens-before-guaranteed view
            // of the value that send just made visible on the `mpsc`
            // channel, so `Registry::ensure_host`'s own `try_recv()`, once
            // woken and re-run, can never observe `Empty` for a result
            // that was, in real time, already sent.
            notify_host_resolved();
        });
        receiver
    }

    /// Drives this host's initial global-binding and capability resolution
    /// to completion using ordinary *blocking* Wayland dispatch
    /// (`EventQueue::roundtrip`) — safe **only** because this is meant to
    /// run on the dedicated thread [`Self::connect_in_background`] spawns,
    /// never on the thread driving `draw()`/winit's event loop. See the
    /// module doc's "Fast initial resolution" section for the full
    /// reasoning and why this is bounded to at most two round trips.
    fn resolve_blocking(&mut self) {
        // Round 1: wait for (and fully receive — `roundtrip`, unlike a
        // single `blocking_dispatch`, loops until its own extra `sync`
        // request round-trips, so a burst spanning more than one socket
        // read is still received in full) the registry's initial `Global`
        // burst, then bind whatever it revealed.
        if let Err(error) = self.queue.roundtrip(&mut self.state) {
            eprintln!(
                "hyprnux_ui::internal::subsurface: background host setup round-trip failed: \
                 {error}"
            );
            return;
        }
        self.bind_globals();

        // Round 2: only worth attempting when round 1 just sent a bind
        // request the compositor will actually answer
        // (`ext_background_effect_manager_v1`'s own `capabilities` event) —
        // waiting on a second round-trip when nothing was bound to answer
        // it would block this thread forever on a connection with nothing
        // further to say.
        if self.background_effect_manager.is_some() {
            if let Err(error) = self.queue.roundtrip(&mut self.state) {
                eprintln!(
                    "hyprnux_ui::internal::subsurface: background host capability round-trip \
                     failed: {error}"
                );
            }
        }
    }

    /// Whether the three core globals every compositor item needs
    /// (`wl_compositor`, `wl_subcompositor`, `wp_viewporter`) have all been
    /// bound yet. `false` for one or a few frames right after
    /// [`Self::connect`] on every window (see the module doc's "Never
    /// blocks" section) — `connect()` returns before any global is bound,
    /// so callers must check. [`Self::create_item`] enforces this itself
    /// (returning [`SubsurfaceError::NotReady`]) rather than trusting every
    /// caller to check first; `registry.rs`'s `Handle::visible` never hits
    /// that path because it only calls `create_item` once
    /// [`Self::supports_blur`] is already `true`, which itself implies
    /// this.
    pub fn is_ready(&self) -> bool {
        core_globals_ready(
            self.compositor.is_some(),
            self.subcompositor.is_some(),
            self.viewporter.is_some(),
        )
    }

    /// Whether this host [`Self::is_ready`] *and* the compositor advertises
    /// `ext_background_effect_manager_v1` *with* the `blur` capability bit
    /// set. `false` means: not ready yet, no manager global at all (or not
    /// bound yet), or a manager that exists but currently reports no blur
    /// support (both cases the protocol allows) — callers should fall back
    /// to `internal::glass_backdrop` rather than create items that would
    /// render with no compositor-side glass under them.
    ///
    /// Per the module doc's "Never blocks" section, this can also read
    /// `false` for a one-or-few-frame window right after [`Self::connect`]
    /// purely because the compositor's answer hasn't arrived yet — not
    /// only when hyprglass genuinely isn't loaded. Callers that already
    /// treat "not capable" as "draw the fallback this frame" (every real
    /// one does — see `registry.rs`) need no other change to handle this
    /// correctly.
    pub fn supports_blur(&self) -> bool {
        blur_supported(
            self.is_ready(),
            self.background_effect_manager.is_some(),
            self.state.background_effect_caps.supports_blur(),
        )
    }

    /// Whether this host currently has a live `hyprglass_item_v1`
    /// hint object it can create for a compositor item: [`Self::is_ready`]
    /// *and* the compositor advertises `hyprglass_item_manager_v1` *and* it's
    /// bound. Independent of [`Self::supports_blur`] — a hint is meaningless
    /// without the effect itself, but the plugin advertises/tears down the
    /// two globals independently, so this checks its own rather than
    /// piggy-backing on blur support. `false` means every hint request a
    /// live item might otherwise send this frame is simply never sent (see
    /// `item::Item::sync_hints`) — never an error, per the protocol XML's
    /// own doc.
    pub fn supports_item_hints(&self) -> bool {
        self.is_ready() && self.item_hint_manager.is_some()
    }

    /// Opportunistically pumps this host's private queue: dispatches
    /// whatever events some *other* reader on this connection (winit's own
    /// event-loop dispatch) has already read off the socket and queued up,
    /// then binds any of `compositor`/`subcompositor`/`viewporter`/
    /// `background_effect_manager` whose `Global` event has been seen but
    /// not yet bound, flushing the resulting bind requests. Cheap and safe
    /// to call every frame.
    ///
    /// See the module doc's "Never blocks" section for why this never
    /// calls `EventQueue::prepare_read`/`ReadEventsGuard::read` — even
    /// though `read()` itself only ever performs one non-blocking `read(2)`,
    /// *preparing* it at all races winit's own `prepare_read`/`read`
    /// pairing on this same connection and freezes the app.
    /// `EventQueue::dispatch_pending` is a pure in-process replay of
    /// already-buffered events, never a syscall, so it truly can never
    /// block.
    ///
    /// Also what keeps [`Self::supports_blur`] live after the initial bind:
    /// without continuing to pump this queue every frame, a live hyprglass
    /// reload/unload while a window with active `glass_item`s is already
    /// open would never be observed — `ext_background_effect_manager_v1`
    /// explicitly allows re-sending `capabilities` "on every change" — so
    /// items would stay stuck on whichever path was true the first time
    /// they saw a resolved answer, until the process restarts.
    pub fn pump(&mut self) {
        if let Err(error) = self.queue.dispatch_pending(&mut self.state) {
            eprintln!("hyprnux_ui::internal::subsurface: item host queue dispatch failed: {error}");
            return;
        }
        self.bind_globals();
    }

    /// Binds any global whose `Global` event [`HostState`] has recorded but
    /// that isn't bound yet, flushing the resulting requests as a batch.
    /// Called only from [`Self::pump`], right after a `dispatch_pending`
    /// that may have just recorded one — see that method's doc.
    fn bind_globals(&mut self) {
        let qh = self.queue.handle();
        let mut bound_something = false;

        // Processed first, unconditionally: the manager going away
        // (registry `GlobalRemove` or the protocol's own `finished` event,
        // either way `HostState::hyprglass_item_manager_gone`) doesn't send
        // any request of its own, so it doesn't need `bound_something`/the
        // flush below — only dropping our local proxy handle. A live item
        // notices on its own very next `Item::sync_hints` call (`host.
        // item_hint_manager()` reading `None`) and tears its own
        // now-permanently-inert `hyprglass_item_v1` down; nothing here needs
        // to reach into the registry's items to do that itself.
        if std::mem::take(&mut self.state.hyprglass_item_manager_gone)
            && self.item_hint_manager.take().is_some()
            && capability::debug_enabled()
        {
            eprintln!(
                "hyprnux_ui::subsurface: hyprglass_item_manager_v1 finished or was removed — \
                 every glass item's hints go inert until (if) it reappears"
            );
        }

        let globals = &self.state;
        let bind = Binder {
            registry: &self.registry,
            qh: &qh,
        };
        bound_something |= bind.missing(&mut self.compositor, globals.compositor_global, 4, 6);
        bound_something |=
            bind.missing(&mut self.subcompositor, globals.subcompositor_global, 1, 1);
        bound_something |= bind.missing(&mut self.viewporter, globals.viewporter_global, 1, 1);
        bound_something |= bind.missing(
            &mut self.background_effect_manager,
            globals.background_effect_manager_global,
            1,
            1,
        );

        // Bound lazily exactly like `background_effect_manager`
        // above; see this struct's `item_hint_manager`/`item_hint_generation`
        // field docs for what re-binding (after a `GlobalRemove`/`finished`
        // cleared both `item_hint_manager` above and
        // `state.hyprglass_item_manager_global`, letting a later `Global`
        // for the same interface be recorded fresh) actually does for a live
        // item.
        if bind.missing(
            &mut self.item_hint_manager,
            globals.hyprglass_item_manager_global,
            1,
            1,
        ) {
            self.item_hint_generation = self.item_hint_generation.wrapping_add(1);
            bound_something = true;
            if capability::debug_enabled() {
                eprintln!(
                    "hyprnux_ui::subsurface: hyprglass_item_manager_v1 bound \
                     (generation {})",
                    self.item_hint_generation
                );
            }
        }

        if !bound_something {
            return;
        }
        if capability::debug_enabled() {
            eprintln!(
                "hyprnux_ui::subsurface: bound (compositor={}, subcompositor={}, viewporter={}, \
                 background_effect_manager={}, hyprglass_item_manager={})",
                self.compositor.is_some(),
                self.subcompositor.is_some(),
                self.viewporter.is_some(),
                self.background_effect_manager.is_some(),
                self.item_hint_manager.is_some()
            );
        }
        if let Err(error) = self.queue.flush() {
            eprintln!("hyprnux_ui::internal::subsurface: failed to flush bind requests: {error}");
        }
    }

    /// Creates one compositor item at `geometry`, parented to this host's
    /// surface. See [`Item`] for its lifecycle (`set_position`, `render`,
    /// teardown on drop).
    ///
    /// Returns [`SubsurfaceError::NotReady`] rather than attempting
    /// anything when [`Self::is_ready`] is still `false` — see that
    /// method's doc. `registry.rs`'s `Handle::visible` never triggers this
    /// (it only calls this once [`Self::supports_blur`] is already `true`,
    /// which implies `is_ready()`); a low-level API consumer driving its
    /// own host (`examples/subsurface_probe`) must pump the host until
    /// `is_ready()` before its first call here.
    ///
    /// `crop`, when `Some`, creates the item already narrowed to a visible
    /// sub-rectangle of `geometry` — see [`ItemCrop`]'s doc; `None` is the
    /// common, uncropped case.
    ///
    /// `enable_background_effect` lets a caller opt an item out of the
    /// blur region even when [`ItemSurfaceHost::supports_blur`] is `true`
    /// — the control case for an A/B comparison
    /// (`examples/subsurface_probe`'s `--no-effect`).
    pub fn create_item(
        &self,
        geometry: ItemGeometry,
        crop: Option<ItemCrop>,
        enable_background_effect: bool,
    ) -> Result<Item, SubsurfaceError> {
        if !self.is_ready() {
            return Err(SubsurfaceError::NotReady);
        }
        Item::create(self, geometry, crop, enable_background_effect)
    }

    pub(super) fn queue_handle(&self) -> QueueHandle<HostState> {
        self.queue.handle()
    }

    /// # Panics
    /// If [`Self::is_ready`] is `false` — every caller reaches this only
    /// through [`Self::create_item`], which already guards on it.
    pub(super) fn compositor(&self) -> &WlCompositor {
        self.compositor
            .as_ref()
            .expect("create_item guards on is_ready() before Item::create runs")
    }

    /// # Panics
    /// If [`Self::is_ready`] is `false` — see [`Self::compositor`]'s doc.
    pub(super) fn subcompositor(&self) -> &WlSubcompositor {
        self.subcompositor
            .as_ref()
            .expect("create_item guards on is_ready() before Item::create runs")
    }

    /// # Panics
    /// If [`Self::is_ready`] is `false` — see [`Self::compositor`]'s doc.
    pub(super) fn viewporter(&self) -> &WpViewporter {
        self.viewporter
            .as_ref()
            .expect("create_item guards on is_ready() before Item::create runs")
    }

    pub(super) fn background_effect_manager(&self) -> Option<&ExtBackgroundEffectManagerV1> {
        self.background_effect_manager.as_ref()
    }

    /// The bound manager, if any (see [`Self::supports_item_hints`]),
    /// for `item::Item::sync_hints` to call `get_item` on.
    pub(super) fn item_hint_manager(&self) -> Option<&HyprglassItemManagerV1> {
        self.item_hint_manager.as_ref()
    }

    /// The current hint-manager bind generation (see this struct's
    /// `item_hint_generation` field doc) for `item::Item::sync_hints` to
    /// compare its own recorded generation against.
    pub(super) fn item_hint_generation(&self) -> u32 {
        self.item_hint_generation
    }

    pub(super) fn parent_surface(&self) -> &WlSurface {
        &self.parent_surface
    }

    pub(super) fn display_ptr(&self) -> NonNull<c_void> {
        self.display_ptr
    }

    pub(super) fn connection(&self) -> &Connection {
        &self.connection
    }

    pub(super) fn instance(&self) -> &wgpu::Instance {
        &self.instance
    }

    pub(super) fn adapter(&self) -> &wgpu::Adapter {
        &self.adapter
    }

    /// The wgpu device every [`Item`] this host creates renders through.
    /// Public so a caller can build its own render pipeline (bind group
    /// layouts, shader modules, …) against the exact same device an
    /// item's `render()` will hand back to its paint callback — see
    /// `examples/subsurface_probe/pipeline.rs`'s `CapsulePipeline::new`.
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub(super) fn gpu_queue(&self) -> &wgpu::Queue {
        &self.gpu_queue
    }
}

/// Resolves a global's advertised version against `[min, max]`: `Some` of
/// the version to actually request (never higher than `max`, even if the
/// compositor advertises more) when the advertised version is at least
/// `min`, `None` otherwise.
///
/// A `None` here means "never bind this global" — permanently, for the
/// rest of this host's life, since nothing re-checks a version that has
/// already failed this test — the same outcome as the global never having
/// been advertised at all. Because binding is lazy and `connect()` doesn't
/// wait for any global to be seen, there is no synchronous point to fail
/// at — a version below `min` just leaves [`ItemSurfaceHost::is_ready`]
/// permanently `false`, the same degrade-to-fallback outcome
/// [`ItemSurfaceHost::supports_blur`] already has for a compositor with no
/// `ext_background_effect_manager_v1` at all. Not known to be reachable on
/// any real Wayland compositor tested against — `wl_compositor` v4+,
/// `wl_subcompositor` v1 and `wp_viewporter` v1 are effectively universal.
fn bind_version(global: GlobalInfo, min: u32, max: u32) -> Option<u32> {
    (global.version >= min).then(|| global.version.min(max))
}

/// What [`ItemSurfaceHost::bind_globals`] binds globals with.
struct Binder<'a> {
    registry: &'a WlRegistry,
    qh: &'a QueueHandle<HostState>,
}

impl Binder<'_> {
    /// Binds `global` into `slot` when `slot` is still empty and the
    /// compositor offers it at a version from `min` (see [`bind_version`],
    /// capped at `max`); true when it bound, so the caller flushes.
    fn missing<I>(
        &self,
        slot: &mut Option<I>,
        global: Option<GlobalInfo>,
        min: u32,
        max: u32,
    ) -> bool
    where
        I: Proxy + 'static,
        HostState: Dispatch<I, ()>,
    {
        if slot.is_some() {
            return false;
        }
        let Some(global) = global else {
            return false;
        };
        let Some(version) = bind_version(global, min, max) else {
            return false;
        };
        *slot = Some(
            self.registry
                .bind::<I, _, _>(global.name, version, self.qh, ()),
        );
        true
    }
}

/// Pure logic behind [`ItemSurfaceHost::is_ready`] — split out so it's
/// unit-testable without a live Wayland connection (constructing a real
/// `Option<WlCompositor>` etc. needs one); see the `tests` module below.
fn core_globals_ready(compositor: bool, subcompositor: bool, viewporter: bool) -> bool {
    compositor && subcompositor && viewporter
}

/// Pure logic behind [`ItemSurfaceHost::supports_blur`] — same reason as
/// [`core_globals_ready`].
fn blur_supported(ready: bool, background_effect_manager: bool, caps_report_blur: bool) -> bool {
    ready && background_effect_manager && caps_report_blur
}

#[cfg(test)]
mod tests {
    use super::*;

    // -- `ItemSurfaceHost: Send` regression guard -------------------------
    //
    // `connect_in_background` moves a fully-constructed `ItemSurfaceHost`
    // across a thread boundary through an `mpsc` channel, which only
    // compiles at all because of this crate's own `unsafe impl Send`
    // above — a `#[test]` can't exercise that unsafe impl's actual safety
    // (it can't fabricate a live Wayland connection), but this at least
    // catches the impl being accidentally deleted, or a newly-added field
    // silently making the type `!Send` again in a way `unsafe impl Send`
    // would then be built on faulty assumptions about.
    #[test]
    fn item_surface_host_is_send() {
        fn assert_send<T: Send>() {}
        assert_send::<ItemSurfaceHost>();
    }

    // -- `HostResolved` latch: `register_waiter`/`fire_waiter` ------------
    //
    // Exercised directly on local `HostResolved` values/fresh `oneshot`
    // channels, never through the process-wide `HOST_RESOLVED` static —
    // `cargo test` runs tests in the same process, often in parallel,
    // and that static is a *terminal*, one-shot-per-process latch, so
    // testing through it would make one test's result leak into every
    // other test that touches it.

    #[test]
    fn register_waiter_stores_the_sender_while_pending() {
        let (sender, mut receiver) = oneshot::channel();
        let state = register_waiter(HostResolved::Pending, sender);
        assert!(matches!(state, HostResolved::Waiting(_)));
        // Not fired yet — nothing sent.
        assert_eq!(receiver.try_recv(), Ok(None));
    }

    #[test]
    fn register_waiter_fires_immediately_when_already_fired() {
        // The "don't lose the signal" race: resolution already happened
        // before anyone registered a waiter.
        let (sender, mut receiver) = oneshot::channel();
        let state = register_waiter(HostResolved::Fired, sender);
        assert!(matches!(state, HostResolved::Fired));
        assert_eq!(receiver.try_recv(), Ok(Some(())));
    }

    #[test]
    fn register_waiter_overwrites_a_previous_waiting_sender() {
        let (stale_sender, mut stale_receiver) = oneshot::channel();
        let (sender, mut receiver) = oneshot::channel();
        let state = register_waiter(HostResolved::Waiting(stale_sender), sender);
        assert!(matches!(state, HostResolved::Waiting(_)));
        // The overwritten sender was simply dropped — its receiver reads
        // as cancelled, never as fired.
        assert_eq!(stale_receiver.try_recv(), Err(oneshot::Canceled));
        assert_eq!(receiver.try_recv(), Ok(None));
    }

    #[test]
    fn fire_waiter_wakes_a_waiting_sender() {
        let (sender, mut receiver) = oneshot::channel();
        let state = fire_waiter(HostResolved::Waiting(sender));
        assert!(matches!(state, HostResolved::Fired));
        assert_eq!(receiver.try_recv(), Ok(Some(())));
    }

    #[test]
    fn fire_waiter_is_a_harmless_no_op_when_nothing_was_waiting() {
        assert!(matches!(
            fire_waiter(HostResolved::Pending),
            HostResolved::Fired
        ));
    }

    #[test]
    fn fire_waiter_stays_fired_when_called_again() {
        assert!(matches!(
            fire_waiter(HostResolved::Fired),
            HostResolved::Fired
        ));
    }

    // -- `bind_version` ---------------------------------------------------

    #[test]
    fn bind_version_accepts_exact_minimum() {
        let global = GlobalInfo {
            name: 1,
            version: 1,
        };
        assert_eq!(bind_version(global, 1, 1), Some(1));
    }

    #[test]
    fn bind_version_clamps_to_max() {
        let global = GlobalInfo {
            name: 1,
            version: 6,
        };
        assert_eq!(bind_version(global, 4, 6), Some(6));
        let global = GlobalInfo {
            name: 1,
            version: 99,
        };
        assert_eq!(bind_version(global, 4, 6), Some(6));
    }

    #[test]
    fn bind_version_rejects_below_minimum() {
        let global = GlobalInfo {
            name: 1,
            version: 3,
        };
        assert_eq!(bind_version(global, 4, 6), None);
    }

    #[test]
    fn bind_version_min_equals_max() {
        let global = GlobalInfo {
            name: 1,
            version: 2,
        };
        assert_eq!(bind_version(global, 1, 1), Some(1));
    }

    // -- `core_globals_ready` / `blur_supported` --------------------------

    #[test]
    fn not_ready_unless_all_three_core_globals_are_bound() {
        assert!(!core_globals_ready(false, false, false));
        assert!(!core_globals_ready(true, false, false));
        assert!(!core_globals_ready(true, true, false));
        assert!(core_globals_ready(true, true, true));
    }

    #[test]
    fn blur_not_supported_unless_ready_and_manager_and_caps() {
        assert!(!blur_supported(false, true, true));
        assert!(!blur_supported(true, false, true));
        assert!(!blur_supported(true, true, false));
        assert!(blur_supported(true, true, true));
    }
}
