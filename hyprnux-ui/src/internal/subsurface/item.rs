//! [`Item`]: one compositor "glass item" — a `wl_subsurface` of the host
//! window, carrying an `ext_background_effect_v1` blur region, rendered
//! into with its own `wgpu::Surface`. See `mod.rs` for the mechanism this
//! implements.

use std::ptr::NonNull;

use iced::wgpu;
use raw_window_handle::{
    RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle,
};
use wayland_client::protocol::{
    wl_compositor::WlCompositor, wl_subsurface::WlSubsurface, wl_surface::WlSurface,
};
use wayland_client::{Connection, Proxy, QueueHandle};
use wayland_protocols::ext::background_effect::v1::client::ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1;
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;

use super::error::SubsurfaceError;
use super::hints::{shape_rect_for_crop, HintShape, ItemHints};
use super::host::ItemSurfaceHost;
use super::protocol::hyprglass_item::hyprglass_item_v1::HyprglassItemV1;
use super::state::HostState;

/// An item's logical position/size on its parent surface, plus the scale
/// factor to render its buffer at.
///
/// Position and size are in the parent's logical-pixel coordinate space —
/// exactly what `wl_subsurface.set_position` and `wp_viewport.set_destination`
/// take, mirroring how winit sizes the host window itself. `scale` sizes the actual wgpu
/// texture (`logical * scale`, rounded) so the item is pixel-exact at
/// fractional scale factors, same contract winit relies on for the parent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ItemGeometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
}

impl ItemGeometry {
    /// The wgpu texture size in physical pixels.
    pub(super) fn physical_size(&self) -> (u32, u32) {
        let w = ((self.width as f64) * self.scale).round().max(1.0) as u32;
        let h = ((self.height as f64) * self.scale).round().max(1.0) as u32;
        (w, h)
    }
}

/// The visible sub-rectangle of an item whose full [`ItemGeometry`] a
/// clipping ancestor (e.g. a `Scrollable`, or any `container().clip(true)`)
/// has partially cut — computed by `registry.rs`'s `item_crop` from the
/// widget's laid-out bounds intersected with the current draw viewport. All
/// fields are pre-resolved into the exact units each Wayland request below
/// needs, so `Item` itself never has to know about `iced::Rectangle` or
/// scale factors.
///
/// See this module's doc (`mod.rs`'s "Compositor item surfaces" section is
/// the mechanism overview; the clip design itself lives in this struct's
/// and [`Item::set_crop`]'s doc) for the protocol mechanics: cropping a
/// `wl_subsurface` has no dedicated primitive of its own, so this shrinks
/// the subsurface's `wp_viewport` destination/position to the visible rect
/// and narrows its source rect to match, in buffer-local (physical) pixels.
///
/// **hyprglass capsule radius**: hyprglass derives a compositor item's capsule
/// corner radius from its blur region's own bounding box
/// (`plugin:hyprglass:subsurfaces:radius`, default `-1` ⇒ `min(w, h)/2`).
/// A crop shrinks that bounding box, so a vertically-clipped capsule's
/// rounding shrinks/distorts proportionally to the crop instead of reading
/// as "the same pill, cut off flat at the clip line" — a visible
/// imperfection, but strictly better than letting glass paint outside the
/// clip (it never does). Fixing the rounding fully
/// needs a compositor-side primitive this client cannot add on its own: an
/// explicit shape/corner-radius hint on `ext_background_effect_surface_v1`
/// (or a hyprglass-specific extension) decoupled from the blur region's own
/// bounding rect — e.g. a `set_corner_radius(radius)` request — so a
/// cropped region still renders with the *original* capsule radius and
/// simply clips like `overflow: hidden` on a CSS rounded box. Adding that
/// later is additive; nothing here needs to change to pick it up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ItemCrop {
    /// Visible rect's offset from `ItemGeometry::x/y`, logical — added to
    /// them to get the subsurface's actual `set_position` target.
    pub offset_x: i32,
    pub offset_y: i32,
    /// Visible rect's logical size — fed to `wp_viewport.set_destination`
    /// and the blur region, in place of the full `ItemGeometry::width/height`.
    pub width: u32,
    pub height: u32,
    /// The same offset+size in buffer-local (physical) pixels, already
    /// clamped to the item's own buffer extent by `registry.rs`'s
    /// `item_crop` — fed to `wp_viewport.set_source`. A source rect even
    /// one pixel outside the buffer's real physical extent raises the
    /// protocol's `out_of_buffer` error, which is **connection-fatal**, not
    /// scoped to this item — see `item_crop`'s doc for where the clamp
    /// actually happens.
    pub src_x: f64,
    pub src_y: f64,
    pub src_width: f64,
    pub src_height: f64,
}

/// Tears down `surface`/`subsurface`/`viewport`/`background_effect` if
/// `Item::create` bails out with an error before they're safely owned by a
/// returned [`Item`] — see the guard's construction site in `Item::create`
/// for why this exists (a `Proxy`'s ordinary `Drop` never sends the
/// protocol `.destroy()` request these objects need).
///
/// All four fields are cheap clones of the same handles `Item::create`
/// keeps using locally (`Proxy: Clone` is just an id + a shared backend
/// handle, not a new protocol object) — destroying via a clone destroys the
/// one real underlying object either copy refers to, so there is no
/// double-destroy risk as long as at most one of "this guard" or "`Item`'s
/// own `Drop`" ever runs `destroy()` on a given object. `armed` is exactly
/// that switch: `true` until `Item::create` reaches its success path, where
/// it's flipped to `false` so this guard's own `Drop` becomes a no-op and
/// `Item`'s `Drop` (holding the non-cloned originals) takes over instead.
struct PendingObjects {
    surface: WlSurface,
    subsurface: WlSubsurface,
    viewport: WpViewport,
    background_effect: Option<ExtBackgroundEffectSurfaceV1>,
    connection: Connection,
    armed: bool,
}

impl Drop for PendingObjects {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        // Same order as `Item`'s own `Drop`: the blur region and viewport
        // are logically "on top of" the subsurface/surface they were bound
        // to, so tear down top-down. No `wgpu::Surface` to worry about
        // here — this guard only ever exists before one is created (see
        // its construction site).
        if let Some(effect) = self.background_effect.take() {
            effect.destroy();
        }
        self.viewport.destroy();
        self.subsurface.destroy();
        self.surface.destroy();
        let _ = self.connection.flush();
    }
}

/// One compositor item: a `wl_subsurface` + `wl_surface` pair parented to
/// the host window, an (optional) `ext_background_effect_surface_v1` blur
/// region matching its bounds, and its own `wgpu::Surface` to paint into.
pub struct Item {
    // Dropped first — see `Drop` impl below for why order matters here.
    wgpu_surface: Option<wgpu::Surface<'static>>,
    // Cheap `Arc`-backed clones of the host's device/queue (wgpu's own
    // clone contract) — kept here so `render()` needs no arguments beyond
    // the paint callback, rather than leaking `ItemSurfaceHost`'s GPU
    // context accessors into this module's public API.
    device: wgpu::Device,
    gpu_queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    alpha_mode: wgpu::CompositeAlphaMode,
    background_effect: Option<ExtBackgroundEffectSurfaceV1>,
    viewport: WpViewport,
    subsurface: WlSubsurface,
    surface: WlSurface,
    connection: Connection,
    // Cheap clones kept purely so `set_crop` can build a fresh `wl_region`
    // for the blur region without borrowing back through
    // `ItemSurfaceHost` — same pattern already used for `device`/`gpu_queue`
    // above.
    compositor: WlCompositor,
    queue_handle: QueueHandle<HostState>,
    geometry: ItemGeometry,
    /// The active visible-rect crop, if any — see [`ItemCrop`] and
    /// [`Item::set_crop`]. `None` means the item shows its full `geometry`.
    crop: Option<ItemCrop>,
    /// This item's optional `hyprglass_item_v1` hint object. `None`
    /// until [`Self::sync_hints`] first creates one (immediately, on this
    /// item's very next `sync_hints` call, if a manager is already bound —
    /// otherwise the first call after one appears), and again whenever no
    /// manager is currently bound (a caller passed no hints at all, or the
    /// bound manager has gone away). See [`Self::sync_hints`]'s doc for the
    /// full mechanism.
    hint: Option<HyprglassItemV1>,
    /// The [`ItemSurfaceHost::item_hint_generation`] `hint` was created
    /// against — compared on every [`Self::sync_hints`] call
    /// ([`needs_hint_recreate`]) so a hyprglass reload (the manager global
    /// removed and later re-bound) recreates a fresh hint object instead of
    /// keeping one the protocol guarantees is now permanently inert. `0`
    /// (this item's own "never created" sentinel) can never equal a real
    /// generation, which starts at `1` on the very first bind — see
    /// [`ItemSurfaceHost::item_hint_generation`]'s doc.
    hint_generation: u32,
    /// Last preset hint actually sent on `hint` — `None` means "never sent"
    /// (distinct from `Some(None)`, "`unset_preset` was the last thing
    /// actually sent"), forcing an unconditional resend on the next
    /// [`Self::sync_hints`] call regardless of the requested value. Reset to
    /// `None` by [`Self::drop_hint`] — i.e. whenever `hint` itself is `None`,
    /// this is too.
    sent_preset: Option<Option<String>>,
    /// Last shape hint actually sent, already resolved to its literal wire
    /// values — same "never sent yet" `None` sentinel and reset rule as
    /// `sent_preset`.
    sent_shape: Option<ResolvedShape>,
}

impl Item {
    pub(super) fn create(
        host: &ItemSurfaceHost,
        geometry: ItemGeometry,
        crop: Option<ItemCrop>,
        enable_background_effect: bool,
    ) -> Result<Self, SubsurfaceError> {
        let qh = host.queue_handle();

        let surface = host.compositor().create_surface(&qh, ());
        let subsurface =
            host.subcompositor()
                .get_subsurface(&surface, host.parent_surface(), &qh, ());

        // `crop`, when present, narrows the position/destination/blur-region
        // this item is created with to its visible sub-rect instead of its
        // full `geometry` — see [`ItemCrop`]'s doc for the protocol
        // mechanics. Resolved once, up front, so every request below that
        // needs a position or a size just reads `(x, y)`/`(w, h)` rather
        // than branching on `crop` itself — the same values [`Item::set_crop`]
        // computes for a crop change after creation.
        let (x, y) = crop
            .map(|c| (geometry.x + c.offset_x, geometry.y + c.offset_y))
            .unwrap_or((geometry.x, geometry.y));
        let (w, h) = crop
            .map(|c| (c.width, c.height))
            .unwrap_or((geometry.width, geometry.height));

        // Cached on the item's own `wl_surface` pending state; applied,
        // atomically with the parent's other pending state, on whatever
        // commit follows — here, the item's own first `frame.present()`
        // (see `render`). `set_sync` is a new subsurface's default per the
        // protocol; called explicitly anyway to keep that guarantee
        // independent of the default (a version bump could change it).
        subsurface.set_position(x, y);
        subsurface.set_sync();
        // Gives a brand-new item a valid, protocol-defined initial stacking
        // position (a subsurface's position among siblings is otherwise
        // undefined) before the very next `Registry::restack` call folds it
        // into the frame's actual draw-order-derived stack — see
        // `registry.rs`'s z-order design doc and [`Item::place_above`].
        subsurface.place_above(host.parent_surface());

        // An item must never steal pointer input from the host window —
        // per protocol, `set_input_region(None)` means *infinite* input
        // region, the opposite of what we want, so an explicit empty
        // `wl_region` is required (see `mod.rs` §"Input stays on the
        // parent").
        let empty_region = host.compositor().create_region(&qh, ());
        surface.set_input_region(Some(&empty_region));
        empty_region.destroy();

        let viewport = host.viewporter().get_viewport(&surface, &qh, ());
        viewport.set_destination(w as i32, h as i32);
        if let Some(c) = crop {
            viewport.set_source(c.src_x, c.src_y, c.src_width, c.src_height);
        }

        let background_effect = enable_background_effect
            .then(|| host.background_effect_manager())
            .flatten()
            .map(|manager| {
                let effect = manager.get_background_effect(&surface, &qh, ());
                let blur_region = host.compositor().create_region(&qh, ());
                blur_region.add(0, 0, w as i32, h as i32);
                effect.set_blur_region(Some(&blur_region));
                blur_region.destroy();
                effect
            });

        // Guards `surface`/`subsurface`/`viewport`/`background_effect`
        // against every fallible step still ahead (`flush`, the wgpu
        // surface/format negotiation below): these are `wayland-client`
        // `Proxy` handles, and dropping a `Proxy` does **not** send a
        // protocol `.destroy()` request — only an explicit `.destroy()`
        // call does, which otherwise happens solely in `Item`'s own `Drop`
        // impl, never reached if this function returns `Err` first. Without
        // this guard, a transient failure here (a momentary GPU/WSI error,
        // or a format-less surface) would leak these objects' ids on the
        // shared Wayland connection for the process's remaining lifetime.
        // Disarmed just before `Ok(Self { .. })` below, once these clones'
        // originals are safely owned by the `Item` being returned (whose
        // own `Drop` then takes over teardown).
        let mut pending = PendingObjects {
            surface: surface.clone(),
            subsurface: subsurface.clone(),
            viewport: viewport.clone(),
            background_effect: background_effect.clone(),
            connection: host.connection().clone(),
            armed: true,
        };

        // Push every request above to the socket now. Not required for
        // *ordering* — it's the same single-writer connection the item's
        // own `frame.present()` below will write its `wl_surface.commit`
        // through (see `mod.rs`) — but flushing explicitly keeps this
        // queue's state from sitting unflushed indefinitely if rendering
        // is ever delayed, and follows the rule that a queue nothing else
        // ever dispatches must be flushed explicitly after its requests.
        host.connection()
            .flush()
            .map_err(|error| SubsurfaceError::Flush(error.to_string()))?;

        let surface_ptr = surface.id().as_ptr();
        let raw_window_handle = RawWindowHandle::Wayland(WaylandWindowHandle::new(
            NonNull::new(surface_ptr.cast()).expect("wl_surface proxy pointer is never null"),
        ));
        let raw_display_handle =
            RawDisplayHandle::Wayland(WaylandDisplayHandle::new(host.display_ptr()));

        // Safety: `raw_window_handle`/`raw_display_handle` point at the
        // `wl_surface`/`wl_display` we just proved live above; both are
        // kept alive by `self` (the surface) and `host` (the display) for
        // at least as long as `wgpu_surface` — enforced by `Drop` tearing
        // `wgpu_surface` down before `surface`, and by `ItemSurfaceHost`
        // outliving every `Item` it creates.
        let wgpu_surface = unsafe {
            host.instance()
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                    raw_display_handle,
                    raw_window_handle,
                })
        }?;

        let capabilities = wgpu_surface.get_capabilities(host.adapter());
        // Which format and alpha mode an item prefers, and why: see
        // `choose_surface_format` and `choose_alpha_mode`.
        let format = choose_surface_format(&capabilities.formats).ok_or_else(|| {
            SubsurfaceError::Gpu("item surface advertises no texture format".into())
        })?;
        let alpha_mode = choose_alpha_mode(&capabilities.alpha_modes);

        let (width, height) = geometry.physical_size();
        wgpu_surface.configure(
            host.device(),
            &wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format,
                width,
                height,
                // A `sync`-mode subsurface's newly attached buffer only
                // becomes visible on the *parent's* next commit — it
                // can't "jump the queue" no matter how fast we present.
                // `Mailbox`/`Immediate` would let this surface present
                // ahead of its own cached state being promoted, which
                // buys nothing and works against the atomicity the whole
                // mechanism exists for; `Fifo` matches the parent and is
                // guaranteed available on every backend, so it stays the
                // default. `ICED_PRESENT_MODE` is honoured here only for
                // parity with the app window (which reads it through
                // `iced_wgpu`), e.g. a no-vsync bench: see
                // `choose_present_mode`, which falls back to `Fifo` when
                // the surface cannot present in the requested mode.
                present_mode: choose_present_mode(
                    iced_wgpu::settings::present_mode_from_env(),
                    &capabilities.present_modes,
                ),
                desired_maximum_frame_latency: 2,
                alpha_mode,
                view_formats: Vec::new(),
            },
        );

        // Every fallible step is behind us — `pending`'s clones are no
        // longer needed to guard anything; disarm so its `Drop` becomes a
        // no-op and the objects it was watching live on inside `Item`.
        pending.armed = false;

        Ok(Self {
            wgpu_surface: Some(wgpu_surface),
            device: host.device().clone(),
            gpu_queue: host.gpu_queue().clone(),
            format,
            alpha_mode,
            background_effect,
            viewport,
            subsurface,
            surface,
            connection: host.connection().clone(),
            compositor: host.compositor().clone(),
            queue_handle: qh,
            geometry,
            crop,
            hint: None,
            hint_generation: 0,
            sent_preset: None,
            sent_shape: None,
        })
    }

    pub fn geometry(&self) -> ItemGeometry {
        self.geometry
    }

    /// The item's own wgpu presentation surface, for a caller (the
    /// registry, see `registry.rs`) that wants to drive it through
    /// `iced_wgpu::window::compositor::present` — the exact same present
    /// path (offscreen scene texture + blit, see
    /// `vendor/iced_wgpu-0.14.0/PATCH.md`) the host window's own main
    /// surface uses — rather than [`Item::render`]'s lower-level manual
    /// paint callback (used by `examples/subsurface_probe`'s hand-rolled
    /// pipeline, which has no `iced_wgpu::Renderer` of its own to drive
    /// through that path).
    pub(super) fn surface_mut(&mut self) -> &mut wgpu::Surface<'static> {
        self.wgpu_surface
            .as_mut()
            .expect("wgpu_surface is only ever None during teardown (see Drop)")
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    pub fn alpha_mode(&self) -> wgpu::CompositeAlphaMode {
        self.alpha_mode
    }

    /// Whether the negotiated composite alpha mode blends this item's
    /// alpha channel against whatever is beneath it at all, rather than
    /// treating the whole surface as fully opaque.
    ///
    /// `false` means the WSI offered neither `PreMultiplied` nor
    /// `PostMultiplied` (only `Opaque`, or nothing better than `Auto`
    /// resolves to on this driver) — real liquid glass can never show
    /// through such a surface no matter how the paint callback shapes its
    /// alpha, so a caller should surface that to whoever's diagnosing a
    /// "no glass" report rather than let it look identical to a shader bug.
    pub fn supports_translucency(&self) -> bool {
        matches!(
            self.alpha_mode,
            wgpu::CompositeAlphaMode::PreMultiplied | wgpu::CompositeAlphaMode::PostMultiplied
        )
    }

    /// Whether a paint callback must premultiply its own straight-alpha
    /// output before returning it, to match this item's negotiated
    /// [`Item::alpha_mode`].
    ///
    /// Only `PreMultiplied` requires it: `PostMultiplied` is, by
    /// definition, the mode where the compositor performs that multiply
    /// itself (see the mode-selection comment in `Item::create`), and
    /// `Opaque`/`Auto` ignore the alpha channel entirely, so premultiplying
    /// for those would be harmless but pointless — `false` covers both.
    pub fn premultiply_output(&self) -> bool {
        self.alpha_mode == wgpu::CompositeAlphaMode::PreMultiplied
    }

    /// Moves the item on its parent surface. Cached like every other
    /// subsurface request — takes effect on the next [`Item::render`]'s
    /// commit, not immediately.
    ///
    /// Crop-aware: when a crop is active, the actual `wl_subsurface`
    /// position is `(x, y)` plus the crop's `offset_x`/`offset_y`, exactly
    /// as [`Item::set_crop`] itself would compute it. This matters because
    /// `set_crop` no-ops (no Wayland requests at all) whenever the
    /// requested [`ItemCrop`] is unchanged from last call — which is
    /// exactly the case when a cropped item's bounds move but the crop
    /// amount stays the same (e.g. clipped by a fixed inset on one edge
    /// while it scrolls along the other axis). Without this, that call
    /// would reposition the subsurface to its *uncropped* coordinates and
    /// nothing downstream would ever correct it, since `set_crop` only
    /// reissues the position once the crop amount itself next changes.
    pub fn set_position(&mut self, x: i32, y: i32) -> Result<(), SubsurfaceError> {
        self.geometry.x = x;
        self.geometry.y = y;
        let (subsurface_x, subsurface_y) = match self.crop {
            Some(crop) => (x + crop.offset_x, y + crop.offset_y),
            None => (x, y),
        };
        self.subsurface.set_position(subsurface_x, subsurface_y);
        self.connection
            .flush()
            .map_err(|error| SubsurfaceError::Flush(error.to_string()))
    }

    /// Updates the visible-rect crop — position, `wp_viewport`
    /// destination/source, and the blur region's size — or restores the
    /// full, uncropped `geometry` bounds when `crop` is `None`
    /// (`wp_viewport.set_source(-1.0, -1.0, -1.0, -1.0)` is the protocol's
    /// documented "unset" sentinel). See [`ItemCrop`]'s doc for the
    /// mechanism and the hyprglass capsule-radius caveat.
    ///
    /// No-ops (no Wayland requests at all) when `crop` is unchanged from
    /// last call — this is what makes it cheap for `registry.rs`'s
    /// `ensure_item` to call unconditionally every frame an item's
    /// `bounds`/`size` are otherwise unchanged (the common, steady-frame
    /// case, including every non-scrolled item forever). Cached,
    /// double-buffered subsurface/viewport state like every other request
    /// here; see [`Item::render`]'s doc for when a change like this
    /// actually becomes visible.
    pub(super) fn set_crop(&mut self, crop: Option<ItemCrop>) -> Result<(), SubsurfaceError> {
        if self.crop == crop {
            return Ok(());
        }

        let (x, y) = crop
            .map(|c| (self.geometry.x + c.offset_x, self.geometry.y + c.offset_y))
            .unwrap_or((self.geometry.x, self.geometry.y));
        let (w, h) = crop
            .map(|c| (c.width, c.height))
            .unwrap_or((self.geometry.width, self.geometry.height));

        self.subsurface.set_position(x, y);
        self.viewport.set_destination(w as i32, h as i32);
        match crop {
            Some(c) => self
                .viewport
                .set_source(c.src_x, c.src_y, c.src_width, c.src_height),
            None => self.viewport.set_source(-1.0, -1.0, -1.0, -1.0),
        }

        if let Some(effect) = &self.background_effect {
            let blur_region = self.compositor.create_region(&self.queue_handle, ());
            blur_region.add(0, 0, w as i32, h as i32);
            effect.set_blur_region(Some(&blur_region));
            blur_region.destroy();
        }

        self.crop = crop;
        self.connection
            .flush()
            .map_err(|error| SubsurfaceError::Flush(error.to_string()))
    }

    /// Creates, updates, or tears down this item's
    /// `hyprglass_item_v1` hint object to match `hints`. Called every frame
    /// from the same place `registry.rs`'s `Registry::ensure_item` already
    /// calls [`Self::set_crop`] (right after it), so hints stay in lockstep
    /// with the crop/blur-region updates the protocol's own double-buffering
    /// already batches into one commit — see `mod.rs`'s "Per-item glass
    /// hints" section.
    ///
    /// `hints: None` means this item was built through
    /// `components::glass_item::glass_item` (not `glass_item_with_hints`) —
    /// no hint object is ever created for it; this only tears one down if
    /// it somehow already had one (defensive — a caller doesn't flip between
    /// the two functions for the same id in practice) and returns.
    ///
    /// `host.item_hint_manager()`/`host.item_hint_generation()` decide
    /// whether a hint object can exist at all right now, and whether an
    /// existing one is stale (created against a manager that's since gone
    /// away and come back — a hyprglass reload): [`needs_hint_recreate`]'s
    /// doc has the exact rule. On a (re)create, every hint is unconditionally
    /// resent afterward regardless of what was sent to any *previous*
    /// object — [`plan_hint_sync`]'s `recreate` parameter is exactly this
    /// bit, so that rule lives in one pure, tested place rather than being
    /// re-derived here from `sent_preset`/`sent_shape`'s reset-to-`None`
    /// side effect alone.
    pub(super) fn sync_hints(&mut self, host: &ItemSurfaceHost, hints: Option<&ItemHints>) {
        let Some(hints) = hints else {
            self.drop_hint();
            return;
        };

        let Some(manager) = host.item_hint_manager() else {
            self.drop_hint();
            return;
        };

        let recreate = needs_hint_recreate(
            self.hint.is_some(),
            self.hint_generation,
            host.item_hint_generation(),
        );
        if recreate {
            self.drop_hint();
            self.hint = Some(manager.get_item(&self.surface, &self.queue_handle, ()));
            self.hint_generation = host.item_hint_generation();
        }

        let Some(hint) = self.hint.as_ref() else {
            return;
        };

        let resolved_shape = ResolvedShape::resolve(hints.shape, self.geometry, self.crop);
        let plan = plan_hint_sync(
            recreate,
            &self.sent_preset,
            &hints.preset,
            self.sent_shape,
            resolved_shape,
        );

        let mut sent_anything = false;

        if let Some(preset) = plan.preset {
            match &preset {
                Some(name) => hint.set_preset(name.clone()),
                None => hint.unset_preset(),
            }
            self.sent_preset = Some(preset);
            sent_anything = true;
        }
        if let Some(shape) = plan.shape {
            shape.send(hint);
            self.sent_shape = Some(shape);
            sent_anything = true;
        }

        if sent_anything {
            if let Err(error) = self.connection.flush() {
                eprintln!("hyprnux_ui::internal::subsurface: failed to flush item hints: {error}");
            }
        }
    }

    /// Tears down this item's `hyprglass_item_v1` hint object, if any, and
    /// resets `sent_preset`/`sent_shape` back to their "never sent" `None`
    /// sentinel — the one place either happens, called from every
    /// [`Self::sync_hints`] exit that leaves this item with no live hint
    /// object.
    fn drop_hint(&mut self) {
        if let Some(hint) = self.hint.take() {
            hint.destroy();
        }
        self.sent_preset = None;
        self.sent_shape = None;
    }

    /// Re-stacks this item directly above `sibling` in the compositor's
    /// subsurface stack — see `registry.rs`'s per-frame z-order
    /// reconciliation, `Registry::restack`. Cached, double-buffered
    /// subsurface state like `set_position`/`set_crop`; see
    /// [`Item::render`]'s doc for when a change like this actually becomes
    /// visible. Does not flush on its own — `restack` issues a handful of
    /// these back-to-back and flushes once after the whole batch.
    pub(super) fn place_above(&self, sibling: &Item) {
        self.subsurface.place_above(&sibling.surface);
    }

    /// Acquires the item's next frame, paints it with `paint`, and
    /// presents it. `paint` receives the device/queue/target view plus the
    /// texture's physical size in pixels.
    ///
    /// Presenting here issues the item's own `wl_surface.commit` (via
    /// wgpu-hal's WSI present, over the *same* connection every other
    /// request in this module goes through — see `mod.rs`), which
    /// promotes whatever subsurface state (`set_position`, the blur
    /// region, …) is cached from calls made since the last commit. That
    /// commit only *becomes visible* on the parent's own next commit
    /// (sync-mode semantics) — this probe relies on the caller requesting
    /// a parent redraw shortly after (see `examples/subsurface_probe`),
    /// accepting a possible one-frame lag rather than patching
    /// `iced_wgpu`'s present path to interleave the two.
    pub fn render(
        &self,
        paint: impl FnOnce(&wgpu::Device, &wgpu::Queue, &wgpu::TextureView, (u32, u32)),
    ) -> Result<(), SubsurfaceError> {
        let wgpu_surface = self
            .wgpu_surface
            .as_ref()
            .expect("wgpu_surface is only ever None during teardown (see Drop)");
        let frame = wgpu_surface.get_current_texture()?;
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        paint(
            &self.device,
            &self.gpu_queue,
            &view,
            self.geometry.physical_size(),
        );
        frame.present();
        Ok(())
    }
}

/// The exact wire values last sent via `set_shape`/
/// `set_inherit_shape`/`unset_shape`, used purely for change-detection (see
/// [`plan_hint_sync`]): [`Self::resolve`] is the pure conversion from a
/// caller's [`HintShape`] (plus this item's own geometry/crop) into this
/// wire-level form, and [`Self::send`] is the one place that actually issues
/// the corresponding request.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum ResolvedShape {
    Unset,
    Rounded {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        radii: [f64; 4],
    },
    InheritWindow,
}

impl ResolvedShape {
    pub(super) fn resolve(
        shape: HintShape,
        geometry: ItemGeometry,
        crop: Option<ItemCrop>,
    ) -> Self {
        match shape {
            HintShape::Unset => ResolvedShape::Unset,
            HintShape::InheritWindow => ResolvedShape::InheritWindow,
            HintShape::Rounded { radii } => {
                let crop_offset = crop.map(|c| (c.offset_x, c.offset_y));
                let (x, y, width, height) =
                    shape_rect_for_crop(geometry.width, geometry.height, crop_offset);
                ResolvedShape::Rounded {
                    x,
                    y,
                    width,
                    height,
                    radii: [
                        f64::from(radii[0]),
                        f64::from(radii[1]),
                        f64::from(radii[2]),
                        f64::from(radii[3]),
                    ],
                }
            }
        }
    }

    fn send(&self, hint: &HyprglassItemV1) {
        match *self {
            ResolvedShape::Unset => hint.unset_shape(),
            ResolvedShape::InheritWindow => hint.set_inherit_shape(),
            ResolvedShape::Rounded {
                x,
                y,
                width,
                height,
                radii,
            } => hint.set_shape(x, y, width, height, radii[0], radii[1], radii[2], radii[3]),
        }
    }
}

/// Pure recreate decision behind [`Item::sync_hints`]: whether the
/// item's current `hyprglass_item_v1` object (if any) must be destroyed and
/// a fresh one created before anything else can be sent. Split out (the same
/// reasoning `registry.rs`'s `item_crop`/`restack_pairs`/`occludes` already
/// give for being free functions) so the "re-send after a re-bind" rule
/// is unit-tested directly, without a live `Item` (which owns
/// real Wayland/wgpu resources a test can't construct at all).
///
/// `has_hint`: does this item currently hold a hint object at all.
/// `hint_generation`: the [`ItemSurfaceHost::item_hint_generation`] it was
/// created against (meaningless while `has_hint` is `false`).
/// `host_generation`: that same counter's *current* value.
pub(super) fn needs_hint_recreate(
    has_hint: bool,
    hint_generation: u32,
    host_generation: u32,
) -> bool {
    !has_hint || hint_generation != host_generation
}

/// One frame's fully-resolved hint-sync decision for
/// [`Item::sync_hints`], returned by [`plan_hint_sync`]. `preset`/`shape`
/// are `Some` exactly when that half needs a fresh request sent this frame
/// (either the resolved value changed, or `recreate` forced an
/// unconditional resend); `Item::sync_hints` is the only caller, and turns
/// each into the one matching Wayland request before updating its own
/// `sent_preset`/`sent_shape` to match.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct HintSyncPlan {
    pub(super) recreate: bool,
    pub(super) preset: Option<Option<String>>,
    pub(super) shape: Option<ResolvedShape>,
}

/// Pure diffing decision behind [`Item::sync_hints`]: "send only on
/// change, or after a re-bind", split out
/// for the same reason [`needs_hint_recreate`] is. `sent_preset`/`sent_shape`
/// are the item's own last-actually-sent values (`None` = never sent);
/// `wanted_preset`/`wanted_shape` are this frame's resolved target values.
pub(super) fn plan_hint_sync(
    recreate: bool,
    sent_preset: &Option<Option<String>>,
    wanted_preset: &Option<String>,
    sent_shape: Option<ResolvedShape>,
    wanted_shape: ResolvedShape,
) -> HintSyncPlan {
    let preset = if recreate || sent_preset.as_ref() != Some(wanted_preset) {
        Some(wanted_preset.clone())
    } else {
        None
    };
    let shape = if recreate || sent_shape != Some(wanted_shape) {
        Some(wanted_shape)
    } else {
        None
    };
    HintSyncPlan {
        recreate,
        preset,
        shape,
    }
}

/// The texture format an item's own surface is configured with, from the
/// formats its WSI advertises: the first non-sRGB 8-bit format
/// (`Bgra8Unorm`/`Rgba8Unorm`), else the first sRGB one, else the first
/// advertised; `None` when nothing is advertised.
///
/// An item's `Renderer` shares its `Engine` with the host window, and so
/// its `SceneTarget` format (always the *host window's* negotiated format —
/// see `BlitMode`), but presents through this independently negotiated
/// surface. A non-sRGB destination never triggers an automatic hardware
/// sRGB encode-on-write, so `blit_scene_to_frame` can pick the `BlitMode`
/// from the *host's* format alone (`HYPRNUX_SURFACE_FORMAT`, see
/// `window::compositor::surface_format_mode`): an `fp16` host writes
/// premultiplied floating-point color, and
/// `BlitMode::UnpremultiplyEncodePremultiply` does the sRGB encode once,
/// manually; an `8bit`/`10bit` host already writes this non-sRGB UNORM
/// convention, and `BlitMode::Passthrough` fits it. An sRGB destination fed
/// a linear premultiplied scene would make every translucent or
/// antialiased pixel lighter than it should be (dark icons over glass
/// reading thin). See `vendor/iced_wgpu-0.14.0/PATCH.md`, "Item color
/// pipeline fix" and "Surface format modes".
///
/// The sRGB fallback applies only when the WSI offers no non-sRGB 8-bit
/// format: `blit_scene_to_frame`'s own `format.is_srgb()` check then keeps
/// `BlitMode::Passthrough` rather than encoding a second time on top of the
/// hardware's automatic encode — a known limitation in that case.
fn choose_surface_format(formats: &[wgpu::TextureFormat]) -> Option<wgpu::TextureFormat> {
    formats
        .iter()
        .copied()
        .find(|format| {
            matches!(
                format,
                wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
            )
        })
        .or_else(|| formats.iter().copied().find(|format| format.is_srgb()))
        .or_else(|| formats.first().copied())
}

/// The composite alpha mode an item's surface is configured with:
/// `PostMultiplied` when advertised, else `PreMultiplied`, else `Auto` —
/// the same preference order as the vendored `iced_wgpu`'s own
/// `Compositor::request`.
///
/// Which modes a Wayland Vulkan/GL WSI advertises is driver-dependent.
/// Wayland's own buffer formats (`wl_shm`'s `ARGB8888`, dmabuf with alpha)
/// are premultiplied by convention, so drivers tend to offer
/// `PreMultiplied`, but `PostMultiplied` can be chosen too. Callers must
/// premultiply their own straight-alpha output when [`Item::alpha_mode`] is
/// `PreMultiplied` — see [`Item::premultiply_output`], and
/// `examples/subsurface_probe`'s `capsule.wgsl` for the shader side. A
/// `PreMultiplied` surface fed straight color composites as
/// `straight_rgb + dst * (1 - alpha)`: a near-white fill clamps to opaque
/// white almost everywhere, with a hard, unblended edge.
fn choose_alpha_mode(alpha_modes: &[wgpu::CompositeAlphaMode]) -> wgpu::CompositeAlphaMode {
    if alpha_modes.contains(&wgpu::CompositeAlphaMode::PostMultiplied) {
        wgpu::CompositeAlphaMode::PostMultiplied
    } else if alpha_modes.contains(&wgpu::CompositeAlphaMode::PreMultiplied) {
        wgpu::CompositeAlphaMode::PreMultiplied
    } else {
        wgpu::CompositeAlphaMode::Auto
    }
}

/// The present mode an item's surface is configured with: `Fifo` unless
/// `ICED_PRESENT_MODE` asked for something else *and* the surface can do it.
///
/// `requested` is what `iced_wgpu::settings::present_mode_from_env` returned
/// for the app window's own variable, `None` when it is unset or holds a
/// value `iced_wgpu` does not know, so a plain run keeps `Fifo`, which the
/// `sync`-mode item surfaces want (see the comment in `Item::create`).
///
/// `supported` is the surface's advertised `present_modes`. A concrete mode
/// missing from it (`Mailbox` on a driver without it, say) falls back to
/// `Fifo`, the one mode every backend has, where `wgpu` would instead
/// refuse to configure the surface. The two automatic modes, `AutoVsync` and
/// `AutoNoVsync`, are never in that list (no backend advertises them) yet
/// are always accepted: `wgpu` resolves them itself at configure time, with
/// its own fallback chain that ends in `Fifo`. Checking them against the
/// list would turn `ICED_PRESENT_MODE=no_vsync` into `Fifo` on every machine.
fn choose_present_mode(
    requested: Option<wgpu::PresentMode>,
    supported: &[wgpu::PresentMode],
) -> wgpu::PresentMode {
    match requested {
        Some(mode @ (wgpu::PresentMode::AutoVsync | wgpu::PresentMode::AutoNoVsync)) => mode,
        Some(mode) if supported.contains(&mode) => mode,
        _ => wgpu::PresentMode::Fifo,
    }
}

impl Drop for Item {
    fn drop(&mut self) {
        // Tear down the wgpu/Vulkan surface *before* destroying the
        // Wayland objects it was built from: the platform surface
        // (`VkSurfaceKHR` on the Vulkan backend) holds a live reference to
        // `self.surface`'s raw `wl_proxy*`, and destroying that proxy out
        // from under a still-alive platform surface is undefined behavior
        // on the driver side. Declaring `wgpu_surface: Option<_>` (rather
        // than relying on Rust's declaration-order field drop) makes this
        // ordering explicit instead of incidental.
        self.wgpu_surface.take();

        // The hint object also references this item's surface — see
        // `Self::create`'s `get_item(&self.surface, ..)` — so it's torn down
        // in the same top-down order as `background_effect`/`viewport`
        // below, before `self.surface` itself.
        if let Some(hint) = self.hint.take() {
            hint.destroy();
        }

        if let Some(effect) = self.background_effect.take() {
            effect.destroy();
        }
        self.viewport.destroy();
        self.subsurface.destroy();
        self.surface.destroy();
        let _ = self.connection.flush();
    }
}

#[cfg(test)]
mod hint_tests {
    use super::*;

    fn geometry(width: u32, height: u32) -> ItemGeometry {
        ItemGeometry {
            x: 0,
            y: 0,
            width,
            height,
            scale: 1.0,
        }
    }

    fn crop(offset_x: i32, offset_y: i32) -> ItemCrop {
        ItemCrop {
            offset_x,
            offset_y,
            width: 10,
            height: 10,
            src_x: 0.0,
            src_y: 0.0,
            src_width: 10.0,
            src_height: 10.0,
        }
    }

    // -- ResolvedShape::resolve --------------------------------------------

    #[test]
    fn resolved_shape_unset_ignores_geometry_and_crop() {
        assert_eq!(
            ResolvedShape::resolve(HintShape::Unset, geometry(200, 80), Some(crop(8, 0))),
            ResolvedShape::Unset
        );
    }

    #[test]
    fn resolved_shape_inherit_window_ignores_geometry_and_crop() {
        assert_eq!(
            ResolvedShape::resolve(HintShape::InheritWindow, geometry(200, 80), None),
            ResolvedShape::InheritWindow
        );
    }

    #[test]
    fn resolved_shape_rounded_uncropped_is_the_full_box_at_its_own_origin() {
        let shape = HintShape::uniform_rounded(12.0);
        assert_eq!(
            ResolvedShape::resolve(shape, geometry(200, 80), None),
            ResolvedShape::Rounded {
                x: 0.0,
                y: 0.0,
                width: 200.0,
                height: 80.0,
                radii: [12.0, 12.0, 12.0, 12.0],
            }
        );
    }

    #[test]
    fn resolved_shape_rounded_cropped_top_left_reports_the_full_box_shifted_negative() {
        let shape = HintShape::Rounded {
            radii: [1.0, 2.0, 3.0, 4.0],
        };
        assert_eq!(
            ResolvedShape::resolve(shape, geometry(200, 80), Some(crop(8, 12))),
            ResolvedShape::Rounded {
                x: -8.0,
                y: -12.0,
                width: 200.0,
                height: 80.0,
                radii: [1.0, 2.0, 3.0, 4.0],
            }
        );
    }

    // -- needs_hint_recreate ------------------------------------------------

    #[test]
    fn recreate_when_there_is_no_hint_yet() {
        assert!(needs_hint_recreate(false, 0, 1));
    }

    #[test]
    fn recreate_when_generations_differ() {
        assert!(needs_hint_recreate(true, 1, 2));
    }

    #[test]
    fn no_recreate_when_hint_exists_at_the_current_generation() {
        assert!(!needs_hint_recreate(true, 3, 3));
    }

    // -- plan_hint_sync -----------------------------------------------------

    #[test]
    fn plan_sends_nothing_when_nothing_changed_and_not_recreating() {
        let plan = plan_hint_sync(
            false,
            &Some(Some("hx-hyprnux-menu".to_string())),
            &Some("hx-hyprnux-menu".to_string()),
            Some(ResolvedShape::Unset),
            ResolvedShape::Unset,
        );
        assert_eq!(plan.preset, None);
        assert_eq!(plan.shape, None);
    }

    #[test]
    fn plan_sends_preset_only_when_only_the_preset_changed() {
        let plan = plan_hint_sync(
            false,
            &Some(Some("hx-hyprnux-menu".to_string())),
            &Some("hx-frosted-menu".to_string()),
            Some(ResolvedShape::Unset),
            ResolvedShape::Unset,
        );
        assert_eq!(plan.preset, Some(Some("hx-frosted-menu".to_string())));
        assert_eq!(plan.shape, None);
    }

    #[test]
    fn plan_sends_shape_only_when_only_the_shape_changed() {
        let plan = plan_hint_sync(
            false,
            &Some(None),
            &None,
            Some(ResolvedShape::Unset),
            ResolvedShape::InheritWindow,
        );
        assert_eq!(plan.preset, None);
        assert_eq!(plan.shape, Some(ResolvedShape::InheritWindow));
    }

    #[test]
    fn plan_resends_both_unconditionally_after_a_recreate_even_if_unchanged() {
        let plan = plan_hint_sync(
            true,
            &Some(Some("hx-hyprnux-menu".to_string())),
            &Some("hx-hyprnux-menu".to_string()),
            Some(ResolvedShape::InheritWindow),
            ResolvedShape::InheritWindow,
        );
        assert_eq!(plan.preset, Some(Some("hx-hyprnux-menu".to_string())));
        assert_eq!(plan.shape, Some(ResolvedShape::InheritWindow));
    }

    #[test]
    fn plan_always_sends_on_a_never_sent_sentinel() {
        let plan = plan_hint_sync(false, &None, &None, None, ResolvedShape::Unset);
        assert_eq!(plan.preset, Some(None));
        assert_eq!(plan.shape, Some(ResolvedShape::Unset));
    }
}

#[cfg(test)]
mod surface_choice_tests {
    use super::*;
    use wgpu::CompositeAlphaMode as Alpha;
    use wgpu::PresentMode as Present;
    use wgpu::TextureFormat as Format;

    #[test]
    fn a_non_srgb_8bit_format_wins_over_srgb_and_float() {
        let formats = [
            Format::Rgba16Float,
            Format::Bgra8UnormSrgb,
            Format::Bgra8Unorm,
        ];
        assert_eq!(choose_surface_format(&formats), Some(Format::Bgra8Unorm));
    }

    #[test]
    fn the_first_advertised_non_srgb_8bit_format_wins() {
        let formats = [Format::Rgba8Unorm, Format::Bgra8Unorm];
        assert_eq!(choose_surface_format(&formats), Some(Format::Rgba8Unorm));
    }

    #[test]
    fn without_one_the_first_srgb_format_wins() {
        let formats = [
            Format::Rgba16Float,
            Format::Rgba8UnormSrgb,
            Format::Bgra8UnormSrgb,
        ];
        assert_eq!(
            choose_surface_format(&formats),
            Some(Format::Rgba8UnormSrgb)
        );
    }

    #[test]
    fn without_either_the_first_advertised_format_wins() {
        let formats = [Format::Rgba16Float, Format::Rgb10a2Unorm];
        assert_eq!(choose_surface_format(&formats), Some(Format::Rgba16Float));
    }

    #[test]
    fn no_advertised_format_chooses_none() {
        assert_eq!(choose_surface_format(&[]), None);
    }

    #[test]
    fn post_multiplied_wins_wherever_it_is_listed() {
        assert_eq!(
            choose_alpha_mode(&[Alpha::PreMultiplied, Alpha::Opaque, Alpha::PostMultiplied]),
            Alpha::PostMultiplied
        );
    }

    #[test]
    fn pre_multiplied_is_chosen_without_post_multiplied() {
        assert_eq!(
            choose_alpha_mode(&[Alpha::Opaque, Alpha::PreMultiplied]),
            Alpha::PreMultiplied
        );
    }

    #[test]
    fn neither_chooses_auto() {
        assert_eq!(
            choose_alpha_mode(&[Alpha::Opaque, Alpha::Inherit]),
            Alpha::Auto
        );
        assert_eq!(choose_alpha_mode(&[]), Alpha::Auto);
    }

    // -- choose_present_mode --------------------------------------------------

    #[test]
    fn no_request_keeps_fifo_whatever_the_surface_offers() {
        let supported = [Present::Mailbox, Present::Immediate, Present::Fifo];
        assert_eq!(choose_present_mode(None, &supported), Present::Fifo);
        assert_eq!(choose_present_mode(None, &[]), Present::Fifo);
    }

    #[test]
    fn a_supported_request_is_honoured() {
        let supported = [Present::Fifo, Present::Mailbox, Present::Immediate];
        assert_eq!(
            choose_present_mode(Some(Present::Immediate), &supported),
            Present::Immediate
        );
        assert_eq!(
            choose_present_mode(Some(Present::Mailbox), &supported),
            Present::Mailbox
        );
    }

    #[test]
    fn an_unsupported_request_falls_back_to_fifo() {
        let supported = [Present::Fifo, Present::FifoRelaxed];
        assert_eq!(
            choose_present_mode(Some(Present::Mailbox), &supported),
            Present::Fifo
        );
        assert_eq!(
            choose_present_mode(Some(Present::Immediate), &[]),
            Present::Fifo
        );
    }

    #[test]
    fn the_automatic_modes_are_kept_though_no_surface_lists_them() {
        let supported = [Present::Fifo];
        assert_eq!(
            choose_present_mode(Some(Present::AutoNoVsync), &supported),
            Present::AutoNoVsync
        );
        assert_eq!(
            choose_present_mode(Some(Present::AutoVsync), &supported),
            Present::AutoVsync
        );
    }
}
