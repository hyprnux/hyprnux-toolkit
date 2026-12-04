//! Whether `glass_item` should even attempt the compositor-glass path this
//! run — the one check that's independent of a live host connection (see
//! `registry.rs` for the rest: a connected host that doesn't report blur
//! support falls back exactly the same way as this being `false`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

/// `HYPRNUX_ITEM_GLASS=off` forces every `glass_item` to the in-app
/// fallback path, regardless of what the compositor supports — an explicit
/// escape hatch, useful for A/B comparison and for ruling this subsystem
/// out while debugging something else.
pub(crate) fn env_disabled() -> bool {
    static DISABLED: OnceLock<bool> = OnceLock::new();
    *DISABLED.get_or_init(|| {
        std::env::var_os("HYPRNUX_ITEM_GLASS").as_deref() == Some(std::ffi::OsStr::new("off"))
    })
}

/// `HYPRNUX_ITEM_GLASS_DEBUG=1` turns on one-shot `eprintln!` tracing of
/// the compositor-glass attach/connect sequence: `attach.rs`'s resolved
/// handles, `registry.rs`'s `Registry::take_pending_window` (pending
/// handles taken by the main thread) / `ensure_host` (host connect result,
/// `supports_blur`) / first `ensure_item` (first item created), and
/// `glass_item.rs`'s renderer-backend check and first successful present —
/// every one of those already runs at most once per window/item, so this
/// never floods stderr the way logging inside `Handle::visible`'s
/// per-frame path would. Exists because that sequence crosses an
/// `iced::Task` boundary (and an OS-thread boundary — see `registry.rs`'s
/// `PENDING_WINDOW` mailbox) and a foreign Wayland connection,
/// all invisible to a debugger attached to the main thread, and its only
/// failure mode (an item silently staying on the fallback path)
/// prints nothing on its own — see each call site's use of this for which
/// milestone it marks.
pub(crate) fn debug_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var_os("HYPRNUX_ITEM_GLASS_DEBUG").as_deref() == Some(std::ffi::OsStr::new("1"))
    })
}

// ============================================================================
// Capability-change notification — lets a caller react when
// `registry::handle().capable()`'s resolved value flips, instead of only
// ever reading it once in `view()` before a host has had any chance to
// connect (the host connects lazily, from inside a `glass_item`'s own
// `draw()` — see `registry.rs`'s module doc — so a `view()` call that races
// the very first frame reads `false` even when the compositor path is about
// to become active a moment later, and nothing re-runs `view()` afterwards
// unless something tells it to). Without it a page such as the showcase's
// "Glass items" page would show a stale "in-app fallback" readout while the
// compositor path was, in fact, already active.
// ============================================================================

/// Generation counter *and* the last-resolved capability value, behind one
/// `Mutex` so a reader never observes a generation bump and the value it
/// belongs to as two separately-torn writes.
///
/// This is also, deliberately, the *only* way [`capability_stream`] (and the
/// background thread it spawns) ever learns the resolved capability value —
/// **not** `registry::handle().capable()` (see below for why). Bumped and updated only by
/// `registry::Registry::ensure_host`, only on a real flip of
/// `Handle::capable()`'s resolved value (see that method's doc — most
/// commonly this fires exactly once per process, the first frame a host
/// connects and reports blur support). The `Condvar` pairs with the
/// generation counter rather than gating on a bare `Mutex<bool>` so the
/// waiting thread below can tell "value changed since I last looked" apart
/// from "no change yet", even across two changes that happen to land on the
/// same boolean twice, and doubles as the wake source
/// [`CancelOnDrop`] uses to tear that same thread down.
///
/// **Why not just call `registry::handle().capable()` from here:**
/// `registry::Registry` is a `thread_local!` that only the winit render
/// thread ever touches (every `glass_item::draw()` call — see
/// `registry.rs`'s module doc in full, including the near-identical
/// `PENDING_WINDOW` hazard it documents for `attach()`'s `Task`
/// continuation). A `Subscription`'s stream body,
/// and the dedicated OS thread [`capability_stream`] spawns, both run on
/// whatever thread iced's async executor happens to poll/schedule them —
/// never that one. Calling `registry::handle().capable()` from either place
/// would silently read a different thread's freshly default-constructed
/// `Registry` (`host: None`) and resolve to `false` unconditionally, both
/// for the initial "send current value on subscribe" and for every notified
/// read afterwards — the exact opposite of this subscription's purpose.
/// Mirroring the resolved value into this thread-agnostic `Mutex` instead
/// of reaching for the thread-local avoids that.
struct CapabilityState {
    generation: u64,
    capable: bool,
}

static CAPABILITY_STATE: (Mutex<CapabilityState>, Condvar) = (
    Mutex::new(CapabilityState {
        generation: 0,
        capable: false,
    }),
    Condvar::new(),
);

/// Called only from `registry::Registry::ensure_host`, only on a real flip
/// of the resolved capability value — never unconditionally every frame.
/// `capable` is that freshly-resolved value, read on the one thread
/// (`ensure_host`'s own — see [`CAPABILITY_STATE`]'s doc) that can actually
/// resolve it correctly.
#[cfg(target_os = "linux")]
pub(crate) fn notify_capability_changed(capable: bool) {
    let (lock, cvar) = &CAPABILITY_STATE;
    if let Ok(mut state) = lock.lock() {
        state.generation = state.generation.wrapping_add(1);
        state.capable = capable;
    }
    cvar.notify_all();
}

/// Event-driven `Subscription` that emits the resolved compositor-glass
/// capability's *current* value immediately on subscribe (so a page that
/// only starts listening after the flip already happened — the showcase's
/// "Glass items" page included — isn't stuck on a stale first read), then
/// again every time [`notify_capability_changed`] fires afterwards.
///
/// No polling anywhere: the emitting side is one dedicated OS thread
/// parked on [`Condvar::wait_while`] — blocked, not spinning — until
/// `notify_capability_changed` wakes it, the same "background thread
/// blocks on a real event, forwards the result over the channel" shape
/// `appearance::watch::subscription`'s inotify thread also uses in this
/// crate; only the wake source differs (an in-process
/// `Condvar` instead of a filesystem event).
///
/// Torn down deterministically when iced cancels the subscription (e.g. the
/// owning page stops including it in `subscription()`): dropping the
/// returned stream's future drops [`CancelOnDrop`], which flips a per-subscription
/// cancellation flag and wakes [`CAPABILITY_STATE`]'s `Condvar`, so the
/// background thread notices on its very next wakeup and exits instead of
/// blocking forever.
pub fn capability_changed_subscription() -> iced::Subscription<bool> {
    iced::Subscription::run(capability_stream)
}

/// Drop guard owned by [`capability_stream`]'s async block: flips its
/// `Arc`-shared cancellation flag to `true` and wakes every thread parked on
/// [`CAPABILITY_STATE`]'s `Condvar` when the stream future holding it is
/// dropped — see [`capability_changed_subscription`]'s doc for why that is
/// what tears the matching background thread down.
struct CancelOnDrop(Arc<AtomicBool>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
        CAPABILITY_STATE.1.notify_all();
    }
}

/// **Missed-update race:** reading `initial` (the value sent immediately on
/// subscribe) under one lock acquisition, then having the spawned thread
/// below take a *second*, later lock acquisition to read the `generation`
/// it would treat as its own starting point, would be racy. If
/// [`notify_capability_changed`] fired in the gap between those two reads —
/// entirely possible, since it runs on whatever thread a `glass_item`
/// happens to draw on, racing this async stream's own executor thread — the
/// spawned thread's baseline `generation` would already match the post-flip
/// value, so its [`Condvar::wait_while`] predicate would never see a
/// mismatch and the thread would go straight to sleep, having sent nothing
/// but the stale pre-flip `initial`. Because a real compositor
/// connect/capability flip typically happens exactly once per process (see
/// [`notify_capability_changed`]'s doc), there is usually no *second* flip
/// ever coming to wake it — so the stream, and every consumer's cached
/// value downstream of it, would stay wrong for the rest of the run (a
/// status label stuck on "in-app fallback" while compositor glass is
/// active). So this function reads `capable` and `generation` together, in
/// the one lock acquisition that also produces `initial`, and hands that
/// same `generation` to the spawned thread as its starting point instead of
/// letting it re-read a possibly-newer one — so a flip that already
/// happened by the time the thread's first `wait_while` check runs is
/// caught immediately (`wait_while` evaluates its predicate before ever
/// blocking), not silently swallowed.
fn capability_stream() -> impl iced::futures::Stream<Item = bool> {
    iced::stream::channel(
        4,
        |mut output: iced::futures::channel::mpsc::Sender<bool>| async move {
            use iced::futures::SinkExt;

            // Read `capable` *and* `generation` under the same lock
            // acquisition, and hand that same `generation` to the spawned
            // thread below as its starting `seen_generation` — see this
            // function's doc for the missed-update race a second, later
            // re-read of `generation` on the spawned thread would open up.
            let (initial, mut seen_generation) = match CAPABILITY_STATE.0.lock() {
                Ok(state) => (state.capable, state.generation),
                Err(_) => (false, 0),
            };
            if output.send(initial).await.is_err() {
                return;
            }

            let cancelled = Arc::new(AtomicBool::new(false));
            // Kept alive for the rest of this async block: dropped exactly
            // when this stream is (subscription cancelled, or the owning
            // task otherwise torn down), which is what tears the background
            // thread below down in turn — see `CancelOnDrop`'s doc.
            let _cancel_on_drop = CancelOnDrop(Arc::clone(&cancelled));

            let mut sink = output.clone();
            std::thread::spawn(move || {
                let (lock, cvar) = &CAPABILITY_STATE;
                loop {
                    let guard = match lock.lock() {
                        Ok(guard) => guard,
                        Err(_) => return,
                    };
                    let guard = match cvar.wait_while(guard, |state| {
                        state.generation == seen_generation && !cancelled.load(Ordering::Acquire)
                    }) {
                        Ok(guard) => guard,
                        Err(_) => return,
                    };
                    if cancelled.load(Ordering::Acquire) {
                        return;
                    }
                    seen_generation = guard.generation;
                    let capable = guard.capable;
                    drop(guard);
                    if sink.try_send(capable).is_err() {
                        return;
                    }
                }
            });

            // Holds this stream open for as long as it's subscribed —
            // the background thread above is what actually delivers every
            // value, this task just needs to stay alive to keep receiving
            // them. Dropping this future (subscription cancelled) drops
            // `_cancel_on_drop` too, which is what wakes and stops that
            // thread — see `CancelOnDrop`'s doc.
            std::future::pending::<()>().await;
        },
    )
}
