use crate::graphics::{Antialiasing, Shell};
use crate::primitive;
use crate::quad;
use crate::text;
use crate::triangle;

use std::sync::{Arc, RwLock};

#[derive(Clone)]
pub struct Engine {
    // hyprnux patch — see `vendor/iced_wgpu-0.14.0/PATCH.md`, "## Engine
    // GPU-context accessors". `instance`/`adapter` are new fields (`Engine`
    // previously only kept `device`/`queue`, both `pub(crate)`); everything
    // here is `Arc`-backed inside wgpu, so cloning `Engine` — already a
    // normal operation, see `Compositor::create_renderer` — copies a
    // handful of handles, not a GPU context.
    pub(crate) instance: wgpu::Instance,
    pub(crate) adapter: wgpu::Adapter,
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    pub(crate) format: wgpu::TextureFormat,

    pub(crate) quad_pipeline: quad::Pipeline,
    pub(crate) text_pipeline: text::Pipeline,
    pub(crate) triangle_pipeline: triangle::Pipeline,
    #[cfg(any(feature = "image", feature = "svg"))]
    pub(crate) image_pipeline: crate::image::Pipeline,
    pub(crate) primitive_storage: Arc<RwLock<primitive::Storage>>,
    _shell: Shell,
}

impl Engine {
    // hyprnux patch: gained `instance`/`adapter` parameters (previously
    // just `_adapter: &wgpu::Adapter`, borrowed only to read backend info
    // for the image pipeline and then dropped). Both are stored — see the
    // fields' doc — so callers that only ever see an `Engine` (any
    // `Renderer::engine()`, e.g. from inside a widget's `draw()`) can still
    // create their own wgpu surfaces on the *same* instance/adapter/device
    // the host window's own compositor uses, rather than needing a second,
    // independent GPU context. `window::compositor::Compositor::request`
    // (this crate's only real caller) already owns both by this point.
    pub fn new(
        instance: wgpu::Instance,
        adapter: wgpu::Adapter,
        device: wgpu::Device,
        queue: wgpu::Queue,
        format: wgpu::TextureFormat,
        antialiasing: Option<Antialiasing>, // TODO: Initialize AA pipelines lazily
        shell: Shell,
    ) -> Self {
        Self {
            format,

            quad_pipeline: quad::Pipeline::new(&device, format),
            text_pipeline: text::Pipeline::new(&device, &queue, format),
            triangle_pipeline: triangle::Pipeline::new(&device, format, antialiasing),

            #[cfg(any(feature = "image", feature = "svg"))]
            image_pipeline: {
                let backend = adapter.get_info().backend;

                crate::image::Pipeline::new(&device, format, backend)
            },

            primitive_storage: Arc::new(RwLock::new(primitive::Storage::default())),

            instance,
            adapter,
            device,
            queue,
            _shell: shell,
        }
    }

    #[cfg(any(feature = "image", feature = "svg"))]
    pub fn create_image_cache(&self) -> crate::image::Cache {
        self.image_pipeline
            .create_cache(&self.device, &self.queue, &self._shell)
    }

    pub fn trim(&mut self) {
        self.text_pipeline.trim();

        self.primitive_storage
            .write()
            .expect("primitive storage should be writable")
            .trim();
    }

    // hyprnux patch — see `PATCH.md`, "## Engine GPU-context accessors".
    // These four exist for exactly one external consumer:
    // `hyprnux_ui::internal::subsurface`, which creates a second
    // `wgpu::Surface` (a compositor "item" subsurface) that must share the
    // main window's instance/adapter/device rather than open a competing
    // GPU context — see that module's doc for why mixing instances across
    // surfaces sharing one `Device` is not a supported wgpu pattern.

    /// The [`wgpu::Instance`] this engine's device/queue were created from.
    /// A second wgpu surface meant to share that device must be created
    /// from this same instance.
    pub fn instance(&self) -> &wgpu::Instance {
        &self.instance
    }

    /// The adapter backing this engine's device — needed to query a second
    /// surface's `get_capabilities` (format/alpha-mode negotiation), since
    /// that call takes an adapter, not a device.
    pub fn adapter(&self) -> &wgpu::Adapter {
        &self.adapter
    }

    /// The device every pipeline in this engine (and any [`Renderer`]
    /// cloned from it) issues commands through.
    ///
    /// [`Renderer`]: crate::Renderer
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// The queue commands are submitted to.
    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// The swapchain-compatible texture format this engine's pipelines were
    /// built for.
    pub fn texture_format(&self) -> wgpu::TextureFormat {
        self.format
    }
}
