//! Hand-copied Wayland client protocol bindings this crate needs that
//! `wayland-protocols` doesn't (and never will) ship — see
//! [`hyprglass_item`]'s own module doc for the generation mechanism and why
//! it isn't built through that crate's `wayland_protocol!` macro.

pub(crate) mod hyprglass_item;
