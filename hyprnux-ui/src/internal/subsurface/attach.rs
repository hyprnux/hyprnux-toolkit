//! [`attach`]: the per-window setup `Task` an application runs once, right
//! after opening its window, to make `glass_item` capable of the real
//! compositor-glass path in that window. Same shape as
//! `hyprland::signal_theme`/`signal_glass_preset` — a small `Task` an app
//! batches in alongside `window::open` — so an app that already tags its
//! window for hyprglass theme signaling has one more, identically-shaped
//! line to add, not a new integration pattern to learn.
//!
//! This only records the window's raw Wayland handles (see
//! `registry.rs`'s `PENDING_WINDOW`/`pending_handles`); it does *not*
//! connect [`ItemSurfaceHost`](super::ItemSurfaceHost) itself, because
//! doing that needs an [`iced_wgpu::Engine`], which is only reachable from
//! inside a widget's `draw()` (see `vendor/iced_wgpu-0.14.0/PATCH.md`'s
//! "Engine GPU-context accessors") — the registry connects lazily the
//! first time a `glass_item` widget in this window actually draws a frame.
//!
//! The handles are handed to `registry::publish_pending_window` as raw
//! `usize` bits, not stored directly — see that function's doc for why:
//! this module's `.then()` closure (below) runs wherever iced's async
//! executor polls it, not necessarily the same OS thread `registry.rs`'s
//! `thread_local!` lives on.
//!
//! ## Also wakes the app once the host resolves
//!
//! On a Wayland window, this `Task` does not resolve the instant the raw
//! handles are extracted: it also waits for
//! `host::host_resolved_signal()`'s future, fulfilled by
//! `host::notify_host_resolved()` from
//! [`ItemSurfaceHost::connect_in_background`](super::host::ItemSurfaceHost::connect_in_background)'s
//! background thread the moment it has an answer (ready or not). See
//! `host.rs`'s "Waking an idle app to *pick up* the resolved host" section
//! for why this exists: a resolved host that nothing ever asks about again
//! (an idle page, drawn once and never redrawn) would otherwise sit unread
//! in `registry::Registry::connecting` forever. Once that future resolves,
//! this `Task` produces its caller's `on_ready` message, which reaches
//! `update()` and — per the redraw guarantee in `attach`'s doc — makes
//! iced redraw, giving `Registry::ensure_host` a reason to run again and
//! actually pick up the result. Callers need nothing beyond `attach`'s
//! signature, and a non-Wayland window (where no host connection is ever
//! attempted) resolves immediately.

use std::ffi::c_void;
use std::ptr::NonNull;

use iced::window;
use iced::Task;

use super::capability;
use super::host;
use super::registry;

/// `(display, surface)` raw pointers, narrowed to `usize` bit patterns so
/// they can travel through `iced::Task`'s `Send` bound — a raw pointer is
/// `!Send`, an integer isn't. `examples/subsurface_probe` uses the same
/// trick.
type RawHandleBits = (usize, usize);

/// Runs once against the live window `id`, records its raw Wayland
/// display/surface handles for `glass_item`'s registry, and reports back
/// through `on_ready` whether this window is even a Wayland window at all
/// (`false` on X11/other backends — every `glass_item` in it will always
/// take the in-app fallback path, which needs no attachment).
///
/// It does not fetch the window's scale factor: `window::scale_factor`
/// right after `window::open` reads before the compositor's first configure
/// has necessarily round-tripped, so on a fractionally-scaled output it
/// reads back `1.0` (`vendor/iced_wgpu-0.14.0/PATCH.md`'s "Item scale
/// fix"). The registry reads the host renderer's own live, per-frame scale
/// instead (`registry.rs`'s doc on `Registry::scale`).
///
/// Call this once, right after `window::open`, the same way an app already
/// chains `hyprland::signal_theme`/`signal_glass_preset` — see
/// `examples/showcase/main.rs`.
///
/// `on_ready`'s resulting `Message` needs no special handling by the
/// caller's `update()` to make the freshly published handles actually get
/// used: a `glass_item` already on screen when this resolves picks up real
/// compositor glass on its *next* drawn frame with no extra plumbing,
/// because iced's own shell (`iced_winit::update`) unconditionally calls
/// `request_redraw()` on every open window after processing *any* message
/// — verified against `iced_winit` 0.14's event loop, not assumed — so
/// `update()` returning `Task::none()` for this message (as every caller
/// here does) is enough; nothing needs to force a redraw itself. This is
/// also exactly what the module doc's "Also wakes the app" section relies
/// on: the redraw this message triggers is what lets a later, background
/// host resolution actually get noticed on an otherwise-idle page.
pub fn attach<Message: Send + 'static>(
    id: window::Id,
    on_ready: impl Fn(bool) -> Message + Send + 'static,
) -> Task<Message> {
    window::run(id, extract_wayland_handles)
        .then(move |handles| {
            let is_wayland = handles.is_some();
            let non_null = handles.and_then(as_non_null_pair);
            if capability::debug_enabled() {
                eprintln!(
                    "hyprnux_ui::subsurface: attach resolved for {id:?}: is_wayland={is_wayland} \
                     handles_non_null={}",
                    non_null.is_some()
                );
            }
            let Some((display, surface)) = non_null else {
                // Non-Wayland backend: no host connection is ever going to
                // be attempted (see `host::host_resolved_signal`'s doc for
                // why waiting would hang this `Task` forever in that case)
                // — resolve immediately.
                return Task::done(is_wayland);
            };
            // Published as raw `usize` bit patterns (`Send`), not
            // stored directly into `registry.rs`'s thread-local
            // `REGISTRY`: this closure runs wherever iced's async
            // executor polls this `Task`'s continuation, which
            // is not guaranteed to be the OS thread `glass_item::draw()`
            // (and thus `Registry::ensure_host`, the only reader of
            // this data) runs on — see `registry::PENDING_WINDOW`'s
            // doc for why. Both pointers stay valid for
            // as long as this window is open — in practice this whole
            // process's lifetime, since no `glass_item` widget ever
            // draws for a window that has already closed — so no
            // `unsafe` is needed converting them to integers here; the
            // one dereference this data ever feeds
            // (`ItemSurfaceHost::connect`) stays exactly as `unsafe`
            // as it always was, on the thread that actually calls it.
            registry::publish_pending_window(display.as_ptr() as usize, surface.as_ptr() as usize);

            // See the module doc's "Also wakes the app" section: waits for
            // the background host-connect thread's first result (ready or
            // not) before resolving, so the `Message` this produces —
            // and the redraw processing it causes, per this fn's own doc
            // above — reaches the app right after there's something new
            // for `Registry::ensure_host` to pick up.
            let signal = host::host_resolved_signal();
            Task::future(async move {
                let _ = signal.await;
                is_wayland
            })
        })
        .map(on_ready)
}

fn as_non_null_pair(
    (display, surface): RawHandleBits,
) -> Option<(NonNull<c_void>, NonNull<c_void>)> {
    Some((
        NonNull::new(display as *mut c_void)?,
        NonNull::new(surface as *mut c_void)?,
    ))
}

/// Extracted from `&dyn window::Window` inside [`window::run`]'s closure —
/// see [`RawHandleBits`] for why this returns integers, not pointers.
/// `None` on any non-Wayland backend (X11, etc.).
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
