//! `zwp_keyboard_shortcuts_inhibit_manager_v1` — the Wayland protocol that
//! asks the compositor to stop intercepting its own keybinds (Hyprland's
//! `SUPER + …` binds) for this window's surface, so `components::
//! shortcut_field` can capture a bound combination itself instead of
//! Hyprland acting on it first.
//!
//! ## Why this is its own module, not a `subsurface` addition
//!
//! `internal::subsurface` (`registry`/`host`/`attach`) is the pattern to
//! reuse — and this module *does* reuse it, deliberately down to the exact
//! same shapes (`attach()`'s raw-handle `Task`, a `usize`-bit-pattern
//! mailbox for the `.map()` continuation's thread hazard, a
//! `thread_local!` registry connecting lazily) — but not
//! `subsurface`'s own connection. `ItemSurfaceHost::connect` requires an
//! `iced_wgpu::Engine`, only reachable from inside a `glass_item` widget's
//! `draw()` (see that module's doc): coupling a keyboard-only feature to
//! "some `glass_item` must already be on screen and have drawn a frame" is
//! exactly the kind of hidden cross-feature dependency this crate's own
//! module boundaries (single-purpose modules, no domain logic) argue
//! against. Instead this module opens its *own*
//! second `wayland_client::Connection`/`EventQueue`, wrapping the *same*
//! foreign `wl_display` via `Backend::from_foreign_display` — the exact
//! technique `subsurface::host`'s own module doc already establishes as
//! safe ("this does not fork the connection or open a second socket …
//! Wayland queues are a purely client-side grouping"). This is one more
//! such grouping on that one real connection, for a purpose that needs no
//! GPU context at all: bind `wl_seat` + the inhibit manager, and send
//! `inhibit_shortcuts`/`destroy` requests.
//!
//! ## Lifecycle
//!
//! 1. An application calls [`attach`] once, right after `window::open` —
//!    identical shape to `subsurface::attach`, including the "harmless to
//!    always run, even when no `shortcut_field` is on screen yet" property.
//! 2. Every `components::shortcut_field` widget instance calls [`sync`]
//!    from its own `draw()`, every frame, passing its own stable
//!    [`FieldId`] (assigned once, from a process-unique counter, when its
//!    `widget::Tree` state is created — see
//!    `shortcut_field::ShortcutFieldState::new`) and its current
//!    `recording` prop. `sync` connects the host lazily on the first call
//!    from *any* field — the same "one-frame latency after a prop flips"
//!    contract `subsurface::registry`'s own per-frame side effects
//!    document, and the same reason a raw `Widget::draw()` (immutable
//!    `&self`/`&Tree`) can still perform this side effect: it goes through
//!    a `thread_local!`, not `Tree` state — see `subsurface::registry`'s
//!    module doc for the identical reasoning, and `glass_item.rs`'s
//!    `draw()` for the crate's existing precedent of a `draw()` call
//!    driving Wayland requests this way.
//! 3. `sync` records every field's last-reported `recording` value in one
//!    set (see [`RecordingFields`]) and starts/stops exactly one
//!    `zwp_keyboard_shortcuts_inhibitor_v1` for this window's surface + the
//!    first `wl_seat` bound, based on whether *that set* is empty — never
//!    on any single field's own value in isolation. With several fields
//!    mounted, `draw()` calls arrive from each of them every frame in some
//!    order; a field that isn't recording still calls `sync(id, false)`
//!    that same frame, so comparing "did `recording` change since the last
//!    call" per field would alternate `true`/`false` within one frame and
//!    thrash the inhibitor create/destroy every frame a mix of
//!    recording/idle fields draws, instead of just once when the
//!    *aggregate* actually flips between "nobody recording" and "somebody
//!    recording". A field that's dropped
//!    while still recording (its `widget::Tree` node leaves the tree — e.g.
//!    a page change mid-recording) is removed from the set by
//!    `ShortcutFieldState`'s `Drop` impl calling [`forget`], so the
//!    inhibitor never outlives the field that asked for it.
//!
//! ## Never blocks
//!
//! Nothing in this module ever performs blocking Wayland I/O: no
//! `registry_queue_init` (which does its own blocking setup roundtrip), no
//! `EventQueue::roundtrip`, no `prepare_read`/`ReadEventsGuard::read`. This
//! is load-bearing, not a style preference. [`sync`] runs from a widget's
//! `draw()`, on the toolkit's main thread, against the *same* `wl_display`
//! winit's own event loop already owns (see the section above — this
//! module opens a second `Connection`/`EventQueue` wrapping that one
//! foreign display, never a second socket). libwayland's own
//! `wl_display_read_events` contract is: once more than one reader has
//! called `wl_display_prepare_read` on a display, a reader whose read
//! isn't the *last* one to actually reach the socket blocks until every
//! other prepared reader has also read (or cancelled its read). winit
//! prepares its own read on this exact thread as part of its ordinary
//! event-loop pump — continuously, not just once at startup — so a
//! `prepare_read`/`read` (or a `roundtrip`/`registry_queue_init`, both
//! built on that same pair) issued from *inside* `draw()` can end up
//! waiting on a read that can only complete once `draw()` itself returns
//! and control goes back to the event loop: a deadlock, not a stall or a
//! slow frame (a roundtrip inside the very first [`Host::connect`] call
//! froze the showcase right after `Registry::ensure_host`'s "host
//! connected" log). [`Host::connect`] therefore only ever sends requests
//! (`get_registry`, later `bind`/`inhibit_shortcuts`/`destroy`) and
//! flushes; [`Host::pump`] only ever calls `EventQueue::dispatch_pending`,
//! which only replays events some *other* reader (winit's own dispatch,
//! driven by the toolkit's real event-loop iteration — elsewhere on this
//! same thread, but never from inside this module's own call stack) has
//! already read off the socket and queued up — never a syscall itself, so
//! it can never wait on anything. The cost is exactly the one-frame-ish
//! latency already documented throughout this module (a global isn't
//! bound, or a request's effect isn't observed, until some *other* part of
//! the toolkit's own event pump happens to read the socket) — a latency
//! this module was already built to tolerate everywhere else, never a
//! correctness problem.
//!
//! ## Degrades silently
//!
//! Every failure path here — non-Wayland backend, no compositor support for
//! this protocol, no `wl_seat`, a failed connect — leaves `sync` a
//! permanent no-op (logged once, if `HYPRNUX_SHORTCUT_INHIBIT_DEBUG=1`) and
//! `shortcut_field` keeps working exactly as it does everywhere else: it
//! still captures keys via its own event handling regardless, it just won't
//! have first claim on a combination Hyprland's own bind table already owns
//! — the user sees their bound `SUPER + …` fire as normal instead of
//! landing in the field. This is expected, not a bug to chase: the
//! Wayland protocol's own spec is explicit that **a compositor may keep
//! some combos working even while inhibited** ("may keep some special key
//! combo for its own use … allowing the user to forcibly restore normal
//! keyboard events routing"), and Hyprland's own bind flags document a
//! `bypass_inhibitor` (Lua/CLI: `bypassCompositorGrab`/flag `i`) users can
//! set per-bind specifically so a chosen combo (e.g. `SUPER + ESCAPE`) keeps
//! working no matter what a client requests here — so even a fully working
//! inhibitor never guarantees *every* Hyprland bind stays silent, and
//! `shortcut_field` was never designed to depend on that guarantee: Escape/
//! Backspace are read directly by the widget itself, not routed through a
//! bind at all.

use std::cell::RefCell;
use std::collections::HashSet;
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use iced::window;
use iced::Task;
use wayland_client::backend::{Backend, ObjectId};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use wayland_protocols::wp::keyboard_shortcuts_inhibit::zv1::client::zwp_keyboard_shortcuts_inhibit_manager_v1::ZwpKeyboardShortcutsInhibitManagerV1;
use wayland_protocols::wp::keyboard_shortcuts_inhibit::zv1::client::zwp_keyboard_shortcuts_inhibitor_v1::{
    self, ZwpKeyboardShortcutsInhibitorV1,
};

/// `HYPRNUX_SHORTCUT_INHIBIT_DEBUG=1` — one-shot `eprintln!` tracing of
/// connect/bind/inhibit/destroy milestones, same convention (and same
/// reason — a foreign Wayland connection invisible to a debugger on the
/// main thread) as `subsurface::capability::debug_enabled`, kept as this
/// module's own flag rather than shared: the two features connect
/// independently and a reader debugging one rarely wants the other's
/// tracing interleaved.
fn debug_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var_os("HYPRNUX_SHORTCUT_INHIBIT_DEBUG").as_deref()
            == Some(std::ffi::OsStr::new("1"))
    })
}

/// This window's raw `(display, surface)` handle bits — see
/// `subsurface::registry::PENDING_WINDOW`'s doc for why a `Task::then`/
/// `.map()` continuation can only hand these off as `usize` bit patterns,
/// not the `!Send` pointers themselves, and why they're drained into the
/// `thread_local!` registry below rather than written there directly.
static PENDING_WINDOW: Mutex<Option<(usize, usize)>> = Mutex::new(None);

/// Runs once against the live window `id`, recording its raw Wayland
/// display/surface handles for [`sync`]'s lazy connect — same shape as
/// `subsurface::attach`; see this module's doc for why it opens its own
/// connection rather than sharing that module's. Harmless to always chain
/// alongside `subsurface::attach`/`hyprland::signal_theme` at window-open,
/// even in an app that never mounts a `shortcut_field` — nothing here
/// connects until [`sync`] is actually called.
pub fn attach<Message: Send + 'static>(
    id: window::Id,
    on_ready: impl Fn(bool) -> Message + Send + 'static,
) -> Task<Message> {
    window::run(id, extract_wayland_handles).map(move |handles| {
        let is_wayland = handles.is_some();
        if let Some((display, surface)) = handles.and_then(as_non_null_pair) {
            let mut pending = PENDING_WINDOW
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            *pending = Some((display.as_ptr() as usize, surface.as_ptr() as usize));
        }
        on_ready(is_wayland)
    })
}

type RawHandleBits = (usize, usize);

fn as_non_null_pair(
    (display, surface): RawHandleBits,
) -> Option<(NonNull<c_void>, NonNull<c_void>)> {
    Some((
        NonNull::new(display as *mut c_void)?,
        NonNull::new(surface as *mut c_void)?,
    ))
}

/// Extracted the same way `subsurface::attach`'s own `extract_wayland_handles`
/// is — see that function's doc. Kept as its own small copy rather than a
/// shared import: see this module's doc for why these two features stay
/// decoupled.
fn extract_wayland_handles(window: &dyn window::Window) -> Option<RawHandleBits> {
    use raw_window_handle::{RawDisplayHandle, RawWindowHandle};

    let RawWindowHandle::Wayland(window_handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    let RawDisplayHandle::Wayland(display_handle) = window.display_handle().ok()?.as_raw() else {
        return None;
    };

    Some((
        display_handle.display.as_ptr() as usize,
        window_handle.surface.as_ptr() as usize,
    ))
}

/// Stable identity for one `components::shortcut_field` widget instance,
/// across frames — see the module doc's "Lifecycle" section (point 3) for
/// why [`sync`]'s aggregation needs one at all. Assigned once, from a
/// process-unique counter, when a field's `widget::Tree` state is created
/// (`shortcut_field::ShortcutFieldState::new`) — never reused, even by a
/// field that's dropped and immediately replaced by a fresh one at the
/// same tree position (a stale, since-forgotten id colliding with a live
/// one would wrongly keep — or wrongly drop — the inhibitor).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct FieldId(u64);

impl FieldId {
    /// A fresh id, distinct from every other `FieldId` this process has
    /// handed out so far.
    pub(crate) fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// Pure set-aggregation: which fields are currently recording, and whether
/// the inhibitor should therefore be live. Kept separate from `Registry`/
/// `Host` (which need a live Wayland connection) so this logic — what
/// prevents the inhibitor create/destroy thrash — can be unit-tested on
/// its own; see the `tests` module below.
#[derive(Debug, Default)]
struct RecordingFields(HashSet<FieldId>);

impl RecordingFields {
    /// Records `field_id`'s current `recording` value and returns whether
    /// the inhibitor should be live afterwards (this set non-empty).
    fn set(&mut self, field_id: FieldId, recording: bool) -> bool {
        if recording {
            self.0.insert(field_id);
        } else {
            self.0.remove(&field_id);
        }
        !self.0.is_empty()
    }

    /// Unconditionally drops `field_id` (see [`forget`] /
    /// `ShortcutFieldState`'s `Drop` impl) and returns whether the
    /// inhibitor should still be live afterwards.
    fn forget(&mut self, field_id: FieldId) -> bool {
        self.0.remove(&field_id);
        !self.0.is_empty()
    }
}

/// The name + version a `wl_registry::Event::Global` reported for one
/// global this module cares about — see [`HostData`]'s doc.
#[derive(Debug, Clone, Copy)]
struct GlobalInfo {
    name: u32,
    version: u32,
}

/// Dispatch target for this module's private queue. Remembers the *first*
/// `Global` event seen for each of the two globals [`Host`] needs — see the
/// module doc's "Never blocks" section for why binding happens later, in
/// [`Host::pump`], rather than synchronously here: this handler only ever
/// runs from inside `EventQueue::dispatch_pending`, so anything it does is
/// already non-blocking, but keeping it to "just remember what was seen"
/// keeps every actual protocol request (`bind`) in one place ([`Host::
/// pump`]), next to the `flush()` it requires.
#[derive(Debug, Default)]
struct HostData {
    manager_global: Option<GlobalInfo>,
    /// The *first* `wl_seat` advertised — matching `Host::start`'s own
    /// single-seat assumption.
    seat_global: Option<GlobalInfo>,
}

impl Dispatch<WlRegistry, ()> for HostData {
    fn event(
        state: &mut Self,
        _proxy: &WlRegistry,
        event: wl_registry::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        // `GlobalRemove` is intentionally not handled: this feature makes
        // the same "single-window, process-lifetime" assumption the
        // module doc's "Lifecycle" section already documents for the
        // inhibitor itself — a compositor withdrawing its own inhibit
        // manager or its last `wl_seat` mid-session isn't a case this
        // module needs to recover from.
        let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        else {
            return;
        };
        match interface.as_str() {
            "zwp_keyboard_shortcuts_inhibit_manager_v1" if state.manager_global.is_none() => {
                if debug_enabled() {
                    eprintln!(
                        "hyprnux_ui::shortcuts_inhibit: manager global seen (name={name}, \
                         version={version})"
                    );
                }
                state.manager_global = Some(GlobalInfo { name, version });
            }
            "wl_seat" if state.seat_global.is_none() => {
                if debug_enabled() {
                    eprintln!(
                        "hyprnux_ui::shortcuts_inhibit: seat global seen (name={name}, \
                         version={version})"
                    );
                }
                state.seat_global = Some(GlobalInfo { name, version });
            }
            _ => {}
        }
    }
}

impl Dispatch<ZwpKeyboardShortcutsInhibitorV1, ()> for HostData {
    fn event(
        _state: &mut Self,
        _proxy: &ZwpKeyboardShortcutsInhibitorV1,
        event: zwp_keyboard_shortcuts_inhibitor_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if debug_enabled() {
            eprintln!("hyprnux_ui::shortcuts_inhibit: inhibitor event {event:?}");
        }
    }
}

wayland_client::delegate_noop!(HostData: ignore WlSeat);
wayland_client::delegate_noop!(HostData: ignore ZwpKeyboardShortcutsInhibitManagerV1);

/// A connected private queue for this window's surface. [`Host::connect`]
/// only ever resolves `surface` synchronously (from the raw pointer);
/// `manager`/`seat` start `None` and are
/// bound lazily by [`Host::pump`] as soon as the registry has reported
/// each one's `Global` event — see the module doc's "Never blocks" section
/// for why binding can't happen inside `connect()` itself.
struct Host {
    /// Kept alive for as long as `queue`/every bound proxy needs the
    /// connection to exist — see `subsurface::host::ItemSurfaceHost`'s
    /// identical field for the same reasoning.
    _connection: Connection,
    queue: EventQueue<HostData>,
    data: HostData,
    /// Kept to bind [`Self::manager`]/[`Self::seat`] once their globals
    /// have been observed — see [`Self::pump`].
    registry: WlRegistry,
    manager: Option<ZwpKeyboardShortcutsInhibitManagerV1>,
    seat: Option<WlSeat>,
    surface: WlSurface,
    /// `Some` exactly while a `zwp_keyboard_shortcuts_inhibitor_v1` is live
    /// for this surface/seat — the protocol raises `already_inhibited` if
    /// `inhibit_shortcuts` is sent twice for the same pair, so this is also
    /// the guard against that.
    inhibitor: Option<ZwpKeyboardShortcutsInhibitorV1>,
}

impl Host {
    /// # Safety
    /// Same contract as `subsurface::host::ItemSurfaceHost::connect`:
    /// `display`/`parent_surface` must be valid, live Wayland handles for
    /// this process's own connection, for as long as this `Host` lives.
    ///
    /// Sends `wl_display.get_registry` and flushes, then returns
    /// immediately — no `registry_queue_init`, no roundtrip. See the
    /// module doc's "Never blocks" section for why: a synchronous roundtrip
    /// here, from inside `Registry::ensure_host` (itself only ever called
    /// from `draw()`), would be exactly the deadlock this module avoids.
    unsafe fn connect(
        display: NonNull<c_void>,
        parent_surface: NonNull<c_void>,
    ) -> Result<Self, String> {
        let backend = unsafe { Backend::from_foreign_display(display.as_ptr().cast()) };
        let connection = Connection::from_backend(backend);

        let queue: EventQueue<HostData> = connection.new_event_queue();
        let qh: QueueHandle<HostData> = queue.handle();
        let registry = connection.display().get_registry(&qh, ());
        if let Err(error) = queue.flush() {
            return Err(error.to_string());
        }

        let parent_object_id =
            unsafe { ObjectId::from_ptr(WlSurface::interface(), parent_surface.as_ptr().cast()) }
                .map_err(|error| error.to_string())?;
        let surface =
            WlSurface::from_id(&connection, parent_object_id).map_err(|error| error.to_string())?;

        Ok(Self {
            _connection: connection,
            queue,
            data: HostData::default(),
            registry,
            manager: None,
            seat: None,
            surface,
            inhibitor: None,
        })
    }

    fn start(&mut self) {
        if self.inhibitor.is_some() {
            return;
        }
        // Neither, or only one, global has been bound yet — a no-op;
        // [`sync`]'s caller keeps calling `sync` every frame while still
        // recording, so the next call (once `pump` has bound both) retries.
        let (Some(manager), Some(seat)) = (self.manager.as_ref(), self.seat.as_ref()) else {
            return;
        };
        let qh = self.queue.handle();
        let inhibitor = manager.inhibit_shortcuts(&self.surface, seat, &qh, ());
        if let Err(error) = self.queue.flush() {
            eprintln!(
                "hyprnux_ui::internal::shortcuts_inhibit: failed to flush inhibit request: \
                 {error}"
            );
        }
        if debug_enabled() {
            eprintln!("hyprnux_ui::shortcuts_inhibit: inhibitor created");
        }
        self.inhibitor = Some(inhibitor);
    }

    fn stop(&mut self) {
        let Some(inhibitor) = self.inhibitor.take() else {
            return;
        };
        inhibitor.destroy();
        if let Err(error) = self.queue.flush() {
            eprintln!(
                "hyprnux_ui::internal::shortcuts_inhibit: failed to flush destroy request: {error}"
            );
        }
        if debug_enabled() {
            eprintln!("hyprnux_ui::shortcuts_inhibit: inhibitor destroyed");
        }
    }

    /// Non-blocking opportunistic pump — see the module doc's "Never
    /// blocks" section. Unlike `subsurface::host::ItemSurfaceHost::pump`,
    /// this **never** calls `prepare_read`/`ReadEventsGuard::read`: it only
    /// dispatches whatever events some *other* reader on this connection
    /// (winit's own event-loop dispatch) has already read off the socket
    /// and queued up, which is enough — `dispatch_pending` is a pure
    /// in-process replay, never a syscall, so it can never block. Also
    /// binds [`Host::manager`]/[`Host::seat`] as soon as [`HostData`] has
    /// recorded each one's `Global` event (see [`HostData`]'s doc), and
    /// flushes those `bind` requests.
    fn pump(&mut self) {
        if let Err(error) = self.queue.dispatch_pending(&mut self.data) {
            eprintln!("hyprnux_ui::internal::shortcuts_inhibit: queue dispatch failed: {error}");
            return;
        }

        let qh = self.queue.handle();
        let mut bound_something = false;

        if self.manager.is_none() {
            if let Some(global) = self.data.manager_global {
                // `.min(1)`: never request more than version 1 — the only
                // version this module's own `inhibit_shortcuts`/`destroy`
                // calls need — even if `global.version` ever reports higher.
                self.manager = Some(
                    self.registry
                        .bind::<ZwpKeyboardShortcutsInhibitManagerV1, _, _>(
                            global.name,
                            global.version.min(1),
                            &qh,
                            (),
                        ),
                );
                bound_something = true;
            }
        }
        if self.seat.is_none() {
            if let Some(global) = self.data.seat_global {
                // Version 1 is enough: this module only ever passes the
                // seat object as an argument to `inhibit_shortcuts`, never
                // sends it a request of its own.
                self.seat = Some(self.registry.bind::<WlSeat, _, _>(
                    global.name,
                    global.version.min(1),
                    &qh,
                    (),
                ));
                bound_something = true;
            }
        }

        if bound_something {
            if debug_enabled() {
                eprintln!(
                    "hyprnux_ui::shortcuts_inhibit: bound (manager={}, seat={})",
                    self.manager.is_some(),
                    self.seat.is_some()
                );
            }
            if let Err(error) = self.queue.flush() {
                eprintln!(
                    "hyprnux_ui::internal::shortcuts_inhibit: failed to flush bind requests: \
                     {error}"
                );
            }
        }
    }
}

#[derive(Default)]
struct Registry {
    pending_handles: Option<(NonNull<c_void>, NonNull<c_void>)>,
    host: Option<Host>,
    connect_failed: bool,
    /// Every `FieldId` currently recording — see [`RecordingFields`] and
    /// the module doc's "Lifecycle" section (point 3).
    recording: RecordingFields,
}

thread_local! {
    /// Never dropped, for the same reason as
    /// `internal::subsurface::registry`'s own `REGISTRY`: [`Host`]'s
    /// `Connection`/queue/proxies sit on winit's display connection, which
    /// is already gone when TLS destructors run at process exit, so
    /// dropping them then is a SIGSEGV on close. The kernel and
    /// the compositor reclaim everything at exit.
    static REGISTRY: ManuallyDrop<RefCell<Registry>> =
        ManuallyDrop::new(RefCell::new(Registry::default()));
}

impl Registry {
    fn take_pending_window(&mut self) {
        let Some((display_bits, surface_bits)) = PENDING_WINDOW
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        else {
            return;
        };
        let display = NonNull::new(display_bits as *mut c_void);
        let surface = NonNull::new(surface_bits as *mut c_void);
        match (display, surface) {
            (Some(display), Some(surface)) => {
                self.pending_handles = Some((display, surface));
            }
            _ => eprintln!(
                "hyprnux_ui::internal::shortcuts_inhibit: attach() published a null Wayland \
                 handle — recording will never be able to inhibit compositor binds in this window"
            ),
        }
    }

    fn ensure_host(&mut self) {
        if self.host.is_some() || self.connect_failed {
            return;
        }
        self.take_pending_window();
        let Some((display, surface)) = self.pending_handles else {
            return;
        };
        // Safety: `publish_pending_window` (via `attach()`) only ever
        // publishes handle bits that satisfy `Host::connect`'s own safety
        // contract, and that contract holds for the lifetime of this
        // (single-window, process-lifetime) process — same reasoning as
        // `subsurface::registry::Registry::ensure_host`.
        match unsafe { Host::connect(display, surface) } {
            Ok(host) => {
                if debug_enabled() {
                    eprintln!("hyprnux_ui::shortcuts_inhibit: host connected");
                }
                self.host = Some(host);
            }
            Err(error) => {
                self.connect_failed = true;
                eprintln!(
                    "hyprnux_ui::internal::shortcuts_inhibit: failed to connect — recording \
                     will never inhibit compositor binds in this window: {error}"
                );
            }
        }
    }
}

/// Called from `components::shortcut_field`'s widget `draw()`, every frame,
/// with that field's own stable [`FieldId`] and its current `recording`
/// prop — see the module doc's "Lifecycle" section. Cheap to call
/// unconditionally on every drawn frame, from every mounted field: the
/// inhibitor is only ever actually created/destroyed when the aggregate
/// recording set (see [`RecordingFields`]) flips between empty and
/// non-empty, which [`Host::start`]/[`Host::stop`] each guard against
/// redundantly re-sending anyway.
///
/// If no host is connected yet (no `attach()` call has resolved, or the
/// connect failed, or the compositor doesn't advertise this protocol/
/// `wl_seat`) this only records the *intent* (this field's entry in the
/// recording set) and returns — harmless, since [`Host::start`]/
/// [`Host::stop`] are only ever reached once a host exists. A host that
/// connects (or finishes binding both globals) *after* a field started
/// recording does **not** retroactively start inhibiting on this call
/// alone: the next `sync` call (next drawn frame, while still recording)
/// does, once `ensure_host`/`pump` have had a chance to connect/bind — same
/// one-frame-latency contract as every other lazily-connected registry in
/// this crate.
pub(crate) fn sync(field_id: FieldId, recording: bool) {
    REGISTRY.with(|registry| {
        let mut registry = registry.borrow_mut();
        registry.ensure_host();
        if let Some(host) = registry.host.as_mut() {
            host.pump();
        }

        let should_inhibit = registry.recording.set(field_id, recording);
        if let Some(host) = registry.host.as_mut() {
            if should_inhibit {
                host.start();
            } else {
                host.stop();
            }
        }
    });
}

/// Unconditionally removes `field_id` from the recording set — called from
/// `shortcut_field::ShortcutFieldState`'s `Drop` impl when a field's
/// `widget::Tree` node leaves the tree (e.g. a page change), which may
/// happen while that field was still recording and without it ever
/// publishing a final `sync(field_id, false)` first. A no-op (besides the
/// set removal itself) unless this was the *last* recording field, in
/// which case the inhibitor is stopped — see the module doc's "Lifecycle"
/// section (point 3): without this, a dropped-while-recording field would
/// leak the inhibitor for the rest of the process.
///
/// Deliberately does not call `ensure_host`: a field being dropped has
/// nothing to connect for, only (possibly) something to stop.
pub(crate) fn forget(field_id: FieldId) {
    REGISTRY.with(|registry| {
        let mut registry = registry.borrow_mut();
        let should_inhibit = registry.recording.forget(field_id);
        if !should_inhibit {
            if let Some(host) = registry.host.as_mut() {
                host.stop();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    // -- `RecordingFields`: the pure aggregation that prevents the
    // inhibitor create/destroy thrash — see the module doc's "Lifecycle"
    // section (point 3) and `sync`'s doc.

    #[test]
    fn one_recording_among_many_idle_keeps_it_on() {
        let mut fields = RecordingFields::default();
        let recording = FieldId::next();
        let idle_a = FieldId::next();
        let idle_b = FieldId::next();

        assert!(fields.set(recording, true));
        // Idle fields calling `sync(id, false)` the same frame must never
        // turn the aggregate off while `recording` is still in the set.
        assert!(fields.set(idle_a, false));
        assert!(fields.set(idle_b, false));
        assert!(fields.set(idle_a, false));
    }

    #[test]
    fn last_one_stopping_turns_it_off() {
        let mut fields = RecordingFields::default();
        let a = FieldId::next();
        let b = FieldId::next();

        assert!(fields.set(a, true));
        assert!(fields.set(b, true));
        // `a` stops, but `b` is still recording.
        assert!(fields.set(a, false));
        // `b` stops too — now nobody is recording.
        assert!(!fields.set(b, false));
    }

    #[test]
    fn dropping_a_recording_field_turns_it_off() {
        let mut fields = RecordingFields::default();
        let a = FieldId::next();

        assert!(fields.set(a, true));
        assert!(!fields.forget(a));
    }

    #[test]
    fn forgetting_an_idle_field_keeps_others_recording_on() {
        let mut fields = RecordingFields::default();
        let recording = FieldId::next();
        let idle = FieldId::next();

        assert!(fields.set(recording, true));
        assert!(fields.set(idle, false));
        // `idle` was never in the set — forgetting it must not disturb
        // `recording`'s own entry.
        assert!(fields.forget(idle));
    }

    #[test]
    fn field_ids_are_distinct() {
        assert_ne!(FieldId::next(), FieldId::next());
    }
}
