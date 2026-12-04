//! `wayland-client` [`Dispatch`] plumbing for the private event queue
//! [`super::ItemSurfaceHost`] owns.
//!
//! This queue is never shared with winit's own — see `mod.rs` §"Why a
//! second connection is safe here". Every global we bind except
//! `ext_background_effect_manager_v1` emits events this module has no use
//! for, so they're wired up with [`wayland_client::delegate_noop`]; the
//! manager's `capabilities` event is the one piece of live server state
//! this module actually reads, via [`BackgroundEffectCapabilities`].
//!
//! ## Global bookkeeping
//!
//! [`super::ItemSurfaceHost::connect`] performs no blocking registry
//! roundtrip (see `host.rs`'s "Never blocks" section) and binds no global
//! synchronously via `wayland_client::globals::GlobalList` — that
//! mechanism requires the roundtrip. Every global
//! [`super::ItemSurfaceHost`] needs (`wl_compositor`,
//! `wl_subcompositor`, `wp_viewporter`, and the optional
//! `ext_background_effect_manager_v1`) is instead recorded here — name and
//! version only, via an ordinary `wl_registry::Event::Global` — as soon as
//! it's advertised, and bound lazily by [`super::ItemSurfaceHost::pump`]
//! once seen. This is the identical shape
//! `internal::shortcuts_inhibit::HostData` already uses for its own two
//! globals — see that module's doc for the full reasoning.

use std::sync::atomic::{AtomicU32, Ordering};

use wayland_client::protocol::{
    wl_compositor, wl_region, wl_registry, wl_subcompositor, wl_subsurface, wl_surface,
};
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols::ext::background_effect::v1::client::ext_background_effect_manager_v1::{
    self, ExtBackgroundEffectManagerV1,
};
use wayland_protocols::ext::background_effect::v1::client::ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1;
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;
use wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter;

use super::protocol::hyprglass_item::hyprglass_item_manager_v1::{self, HyprglassItemManagerV1};
use super::protocol::hyprglass_item::hyprglass_item_v1::HyprglassItemV1;

/// Mirrors `ext_background_effect_manager_v1`'s `capability` bitfield
/// (currently only `blur = 1`). Updated at most a handful of times over
/// the process's life (bind, plus the rare capability change the protocol
/// allows), so a relaxed atomic is all the synchronization this needs —
/// no reader ever depends on it being observed alongside another write.
#[derive(Debug, Default)]
pub(crate) struct BackgroundEffectCapabilities(AtomicU32);

impl BackgroundEffectCapabilities {
    pub(crate) fn supports_blur(&self) -> bool {
        let blur_bit = u32::from(ext_background_effect_manager_v1::Capability::Blur);
        self.0.load(Ordering::Relaxed) & blur_bit != 0
    }

    fn store(&self, flags: u32) {
        self.0.store(flags, Ordering::Relaxed);
    }
}

/// The name + version a `wl_registry::Event::Global` reported for one
/// global [`super::ItemSurfaceHost`] cares about — recorded by
/// [`HostState`]'s own `Dispatch` impl below, consumed (and turned into a
/// bound proxy) by [`super::ItemSurfaceHost::pump`], which is also where
/// the version-range check against what this module actually requires
/// happens (`host.rs`'s `bind_version`) — this struct only ever remembers
/// what the compositor advertised, unfiltered.
#[derive(Debug, Clone, Copy)]
pub(crate) struct GlobalInfo {
    pub(crate) name: u32,
    pub(crate) version: u32,
}

/// Dispatch target for [`super::ItemSurfaceHost`]'s private queue.
///
/// Holds the background-effect capability flags plus every global's
/// [`GlobalInfo`] `pump` needs to bind lazily — every other event (from a
/// bound global, or from a per-item object such as `wl_surface`/
/// `wl_subsurface`/`wp_viewport`/`ext_background_effect_surface_v1`) is
/// handled by the `delegate_noop!` blocks below.
#[derive(Debug, Default)]
pub(crate) struct HostState {
    pub(crate) background_effect_caps: BackgroundEffectCapabilities,
    pub(crate) compositor_global: Option<GlobalInfo>,
    pub(crate) subcompositor_global: Option<GlobalInfo>,
    pub(crate) viewporter_global: Option<GlobalInfo>,
    pub(crate) background_effect_manager_global: Option<GlobalInfo>,
    /// `hyprglass_item_manager_v1`'s own `GlobalInfo`, same
    /// first-sight-latches convention as the other four fields above, but
    /// **also cleared back to `None`** by this module's `GlobalRemove`
    /// handling (see that arm's own doc) so a later re-`Global` for this
    /// one interface is recorded fresh instead of being silently dropped
    /// by the `is_none()` guard every other field relies on staying `Some`
    /// forever.
    pub(crate) hyprglass_item_manager_global: Option<GlobalInfo>,
    /// Set by *either* the registry's raw `GlobalRemove` naming
    /// this global, or the protocol's own courtesy `finished` event on the
    /// bound manager (both mean the same thing: stop trusting the bound
    /// proxy) — consumed and reset to `false` by
    /// [`super::ItemSurfaceHost::pump`]'s own `bind_globals`, the one place
    /// that actually owns the `HyprglassItemManagerV1` proxy to tear down.
    /// Plain `bool`, not an atomic like `background_effect_caps`: unlike
    /// that field, nothing ever reads this from a `&self` method — only
    /// `bind_globals`'s own `&mut self` path touches it, on whichever
    /// single thread is driving this queue at the time (see `mod.rs`'s
    /// "Never blocks"/"Fast initial resolution" sections for why that's
    /// never two threads at once).
    pub(crate) hyprglass_item_manager_gone: bool,
}

impl Dispatch<wl_registry::WlRegistry, ()> for HostState {
    fn event(
        state: &mut Self,
        _proxy: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } => {
                // Every arm keeps only the *first* `Global` event for its
                // interface — a well-behaved compositor never advertises
                // the same global name twice, but guarding on `.is_none()`
                // anyway costs nothing and matches
                // `internal::shortcuts_inhibit::HostData`'s identical
                // pattern. `hyprglass_item_manager_v1`'s own arm relies on
                // this same guard to pick a *later* re-`Global` back up
                // after its own `GlobalRemove` arm (below) has cleared the
                // field to `None` in between.
                match interface.as_str() {
                    "wl_compositor" if state.compositor_global.is_none() => {
                        state.compositor_global = Some(GlobalInfo { name, version });
                    }
                    "wl_subcompositor" if state.subcompositor_global.is_none() => {
                        state.subcompositor_global = Some(GlobalInfo { name, version });
                    }
                    "wp_viewporter" if state.viewporter_global.is_none() => {
                        state.viewporter_global = Some(GlobalInfo { name, version });
                    }
                    "ext_background_effect_manager_v1"
                        if state.background_effect_manager_global.is_none() =>
                    {
                        state.background_effect_manager_global = Some(GlobalInfo { name, version });
                    }
                    "hyprglass_item_manager_v1"
                        if state.hyprglass_item_manager_global.is_none() =>
                    {
                        state.hyprglass_item_manager_global = Some(GlobalInfo { name, version });
                    }
                    _ => {}
                }
            }
            // `GlobalRemove` is handled for exactly one global,
            // `hyprglass_item_manager_v1` — every other global here stays
            // deliberately unhandled, per this crate's single-window,
            // process-lifetime assumption (`registry.rs`'s module doc): a
            // compositor withdrawing `wl_compositor`/`wp_viewporter`/
            // `ext_background_effect_manager_v1` mid-session isn't a case
            // this module recovers from, and isn't expected to happen on any
            // real compositor. `hyprglass_item_manager_v1` is different by
            // the protocol's own design: its own XML doc's "Warning!
            // ...currently in the testing phase" and `finished` event both
            // exist specifically because a live hyprglass plugin
            // reload/unload — this global disappearing and (maybe) coming
            // back — is an expected, supported occurrence this crate must
            // stay correct through, not a degenerate case to ignore.
            wl_registry::Event::GlobalRemove { name }
                if state
                    .hyprglass_item_manager_global
                    .is_some_and(|global| global.name == name) =>
            {
                state.hyprglass_item_manager_global = None;
                state.hyprglass_item_manager_gone = true;
            }
            _ => {}
        }
    }
}

impl Dispatch<HyprglassItemManagerV1, ()> for HostState {
    fn event(
        state: &mut Self,
        _proxy: &HyprglassItemManagerV1,
        event: hyprglass_item_manager_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        // The protocol's own courtesy "the manager is going away"
        // signal — see the XML doc's `finished` event, this interface's
        // *only* event (an irrefutable pattern, so matched unconditionally
        // rather than via `if let`). Handled identically to `GlobalRemove`
        // above (same flag, same consumer in `host.rs`'s `bind_globals`): a
        // compositor might send one, the other, or (in practice) both for
        // the same reload — this crate reacts correctly either way rather
        // than depending on a specific ordering or on both arriving.
        let hyprglass_item_manager_v1::Event::Finished = event;
        state.hyprglass_item_manager_gone = true;
    }
}

impl Dispatch<ExtBackgroundEffectManagerV1, ()> for HostState {
    fn event(
        state: &mut Self,
        _proxy: &ExtBackgroundEffectManagerV1,
        event: ext_background_effect_manager_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let ext_background_effect_manager_v1::Event::Capabilities { flags } = event {
            let bits = match flags {
                wayland_client::WEnum::Value(capability) => u32::from(capability),
                wayland_client::WEnum::Unknown(bits) => bits,
            };
            state.background_effect_caps.store(bits);
        }
    }
}

wayland_client::delegate_noop!(HostState: ignore wl_compositor::WlCompositor);
wayland_client::delegate_noop!(HostState: ignore wl_subcompositor::WlSubcompositor);
wayland_client::delegate_noop!(HostState: ignore wl_surface::WlSurface);
wayland_client::delegate_noop!(HostState: ignore wl_subsurface::WlSubsurface);
wayland_client::delegate_noop!(HostState: ignore wl_region::WlRegion);
wayland_client::delegate_noop!(HostState: ignore WpViewporter);
wayland_client::delegate_noop!(HostState: ignore WpViewport);
wayland_client::delegate_noop!(HostState: ignore ExtBackgroundEffectSurfaceV1);
// `hyprglass_item_v1` (unlike its manager) has no events of its own
// at all — every request is a hint, nothing is ever reported back.
wayland_client::delegate_noop!(HostState: ignore HyprglassItemV1);

#[cfg(test)]
mod tests {
    use super::*;

    // -- `BackgroundEffectCapabilities`: pure state, no live Wayland
    // connection needed — the exact "capability state transitions"
    // `host.rs`'s `supports_blur`/`is_ready` depend on.

    #[test]
    fn no_blur_bit_before_any_capabilities_event() {
        let caps = BackgroundEffectCapabilities::default();
        // Matches `ItemSurfaceHost::supports_blur`'s "unknown reads as
        // false" contract: a freshly connected host (or one whose manager
        // isn't bound yet) must never read as blur-capable.
        assert!(!caps.supports_blur());
    }

    #[test]
    fn blur_bit_set_reports_supported() {
        let caps = BackgroundEffectCapabilities::default();
        let blur_bit = u32::from(ext_background_effect_manager_v1::Capability::Blur);
        caps.store(blur_bit);
        assert!(caps.supports_blur());
    }

    #[test]
    fn unrelated_bits_do_not_report_blur_support() {
        let caps = BackgroundEffectCapabilities::default();
        let blur_bit = u32::from(ext_background_effect_manager_v1::Capability::Blur);
        // Some hypothetical other capability bit, deliberately not `blur`.
        caps.store(!blur_bit & 0b10);
        assert!(!caps.supports_blur());
    }

    #[test]
    fn a_later_capabilities_event_can_turn_blur_support_off_again() {
        // The protocol explicitly allows `capabilities` to be re-sent "on
        // every change" — a live hyprglass unload while items are on
        // screen must be observed, not stick at whatever was first seen.
        let caps = BackgroundEffectCapabilities::default();
        let blur_bit = u32::from(ext_background_effect_manager_v1::Capability::Blur);
        caps.store(blur_bit);
        assert!(caps.supports_blur());
        caps.store(0);
        assert!(!caps.supports_blur());
    }
}
