//! Generated `wayland-client` bindings for `hyprglass_item_v1` —
//! the client side of a hyprglass-plugin-specific extension protocol:
//! per-surface glass rendering hints (a preset name and a rounded clip
//! shape) for a compositor "item" carrying an `ext-background-effect-v1`
//! blur region (see `super::super`'s — i.e. `internal::subsurface`'s —
//! module doc for that mechanism). The plugin doesn't implement this
//! protocol yet: the global is never advertised, so
//! every code path built on this module is written to be inert with no
//! global present — see `host.rs`'s `bind_globals`/`item.rs`'s
//! `Item::sync_hints`.
//!
//! Source of truth: `protocols/hyprglass-item-v1.xml` (copied verbatim,
//! license header included, from the plugin's own DTD-valid
//! draft — this crate never touches that other repository, only reads a
//! copy of its XML).
//!
//! ## Why this isn't a `wayland_protocol!`-macro protocol
//!
//! Every protocol `wayland-protocols` bundles (`wp::viewporter`,
//! `ext::background_effect`, …) is generated through that crate's own
//! `wayland_protocol!` macro (`src/protocol_macro.rs`), which expands to
//! exactly the shape below: a `__interfaces` submodule built by
//! `wayland_scanner::generate_interfaces!`, then the client (and,
//! upstream, server) code built by `generate_client_code!`/
//! `generate_server_code!`, both reading the same protocol XML path.
//! `hyprglass_item_v1` is a hyprglass-plugin-specific extension that crate
//! will never ship, so this module reproduces that exact macro expansion
//! by hand for this one protocol — the library's own documented, supported
//! way to add a private protocol (`wayland_scanner::generate_client_code!`'s
//! own doc), not an improvised alternative — rather than depending on a
//! shared macro this crate has no way to reuse across a crate boundary.
//!
//! `wayland-scanner` is pinned in `Cargo.toml` to the exact version already
//! resolved transitively through `wayland-protocols`'s own dependency on it
//! (see `Cargo.lock`), so the code generated here never drifts from what
//! `wayland-protocols`'s own bundled bindings (`wp_viewport`,
//! `ext_background_effect_manager_v1`, …) were generated against — the two
//! sets of generated code share the exact same `wayland-backend`/
//! `wayland-client` API surface underneath.
//!
//! Client-side only (`generate_client_code!`, never `..._server_code!`):
//! this crate is a Wayland client, never a compositor.

#![allow(dead_code, non_camel_case_types, unused_unsafe, unused_variables)]
#![allow(non_upper_case_globals, non_snake_case, unused_imports)]
#![allow(missing_docs, clippy::all)]

use wayland_client;
use wayland_client::protocol::*;

pub(crate) mod __interfaces {
    use wayland_client::protocol::__interfaces::*;
    wayland_scanner::generate_interfaces!("./protocols/hyprglass-item-v1.xml");
}
use self::__interfaces::*;

wayland_scanner::generate_client_code!("./protocols/hyprglass-item-v1.xml");

#[cfg(test)]
mod tests {
    use super::*;
    use wayland_client::Proxy;

    /// Compile-level check that the generated bindings actually exist and
    /// carry the interface name/version this client negotiates against in
    /// `host.rs`'s `bind_globals` (`bind_version(global, 1, 1)` for both
    /// interfaces today) — a typo'd XML path or a scanner regression would
    /// otherwise only surface as a runtime bind failure against a *real*
    /// compositor, which this crate's test suite has no way to exercise.
    #[test]
    fn manager_interface_name_and_version_match_the_protocol_xml() {
        assert_eq!(
            hyprglass_item_manager_v1::HyprglassItemManagerV1::interface().name,
            "hyprglass_item_manager_v1"
        );
        assert_eq!(
            hyprglass_item_manager_v1::HyprglassItemManagerV1::interface().version,
            1
        );
    }

    #[test]
    fn item_interface_name_and_version_match_the_protocol_xml() {
        assert_eq!(
            hyprglass_item_v1::HyprglassItemV1::interface().name,
            "hyprglass_item_v1"
        );
        assert_eq!(hyprglass_item_v1::HyprglassItemV1::interface().version, 1);
    }
}
