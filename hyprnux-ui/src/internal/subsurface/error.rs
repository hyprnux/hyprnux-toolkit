//! Error type for the compositor "item surface" subsystem
//! (`internal::subsurface`). See `mod.rs` for the module overview.

/// Failure modes for [`super::ItemSurfaceHost`] setup and
/// [`super::Item`] creation.
///
/// [`SubsurfaceError::Unsupported`] is the one variant callers are expected
/// to catch and react to by falling back to the existing in-app
/// `internal::glass_backdrop` shader path (see `mod.rs`'s "Fallback"
/// section) — every other variant means something unexpected enough
/// (a missing core global, a dead connection, no GPU) that silently
/// falling back would hide a real bug instead of a normal "hyprglass isn't
/// loaded" condition.
#[derive(Debug, thiserror::Error)]
pub enum SubsurfaceError {
    /// Wrapping the foreign `wl_display`/`wl_surface` pointers into our
    /// own connection and registry failed.
    #[error("failed to attach to the host Wayland connection: {0}")]
    Connect(String),

    /// [`super::ItemSurfaceHost::create_item`] was called before
    /// [`super::ItemSurfaceHost::is_ready`] — the three core globals
    /// (`wl_compositor`/`wl_subcompositor`/`wp_viewporter`) haven't all been
    /// bound yet. Not reachable through `registry.rs`'s `Handle::visible`
    /// (it only ever calls `create_item` once `supports_blur()` is already
    /// `true`, which itself implies `is_ready()`) — only a low-level API
    /// consumer driving its own [`super::ItemSurfaceHost`]
    /// (`examples/subsurface_probe`) can hit this, by calling `create_item`
    /// before pumping the host at least once: `connect()` itself does not
    /// block until every core global is bound (no synchronous registry
    /// roundtrip) — see `host.rs`'s "Never blocks" section for why, and for
    /// what replaces that guarantee.
    #[error("compositor item host has not finished binding required globals yet")]
    NotReady,

    /// The compositor has no `ext_background_effect_manager_v1` global, or
    /// advertised it without the `blur` capability. Not a hard error:
    /// callers should fall back to the in-app backdrop-glass shader
    /// (`internal::glass_backdrop`) instead of surfacing this.
    #[error("compositor does not support ext-background-effect-v1 blur")]
    Unsupported,

    /// wgpu adapter or device acquisition failed.
    #[error("no compatible wgpu adapter/device: {0}")]
    Gpu(String),

    /// Creating an item's `wgpu::Surface` from its raw Wayland handles
    /// failed.
    #[error("failed to create the item's wgpu surface: {0}")]
    Surface(#[from] iced::wgpu::CreateSurfaceError),

    /// `wgpu::Surface::get_current_texture` failed (surface lost/outdated,
    /// out of memory, …).
    #[error("failed to acquire the item's next frame: {0}")]
    Frame(#[from] iced::wgpu::SurfaceError),

    /// Flushing a request batch to the Wayland socket failed — the
    /// connection is almost certainly dead (compositor exited, etc.).
    #[error("failed to flush the Wayland connection: {0}")]
    Flush(String),
}
