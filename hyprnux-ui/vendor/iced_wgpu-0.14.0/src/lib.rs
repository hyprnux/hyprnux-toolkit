//! A [`wgpu`] renderer for [Iced].
//!
//! ![The native path of the Iced ecosystem](https://github.com/iced-rs/iced/blob/0525d76ff94e828b7b21634fa94a747022001c83/docs/graphs/native.png?raw=true)
//!
//! [`wgpu`] supports most modern graphics backends: Vulkan, Metal, DX11, and
//! DX12 (OpenGL and WebGL are still WIP). Additionally, it will support the
//! incoming [WebGPU API].
//!
//! Currently, `iced_wgpu` supports the following primitives:
//! - Text, which is rendered using [`glyphon`].
//! - Quads or rectangles, with rounded borders and a solid background color.
//! - Clip areas, useful to implement scrollables or hide overflowing content.
//! - Images and SVG, loaded from memory or the file system.
//! - Meshes of triangles, useful to draw geometry freely.
//!
//! [Iced]: https://github.com/iced-rs/iced
//! [`wgpu`]: https://github.com/gfx-rs/wgpu-rs
//! [WebGPU API]: https://gpuweb.github.io/gpuweb/
//! [`glyphon`]: https://github.com/grovesNL/glyphon
#![doc(
    html_logo_url = "https://raw.githubusercontent.com/iced-rs/iced/9ab6923e943f784985e9ef9ca28b10278297225d/docs/logo.svg"
)]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![allow(missing_docs)]
pub mod layer;
pub mod primitive;
pub mod settings;
pub mod window;

#[cfg(feature = "geometry")]
pub mod geometry;

mod buffer;
mod color;
mod engine;
mod quad;
mod text;
mod triangle;

#[cfg(any(feature = "image", feature = "svg"))]
#[path = "image/mod.rs"]
mod image;

#[cfg(not(any(feature = "image", feature = "svg")))]
#[path = "image/null.rs"]
mod image;

use buffer::Buffer;

use iced_debug as debug;
pub use iced_graphics as graphics;
pub use iced_graphics::core;

pub use wgpu;

pub use engine::Engine;
pub use layer::Layer;
pub use primitive::Primitive;
pub use settings::Settings;

#[cfg(feature = "geometry")]
pub use geometry::Geometry;

use crate::core::renderer;
use crate::core::{
    Background, Color, Font, Pixels, Point, Rectangle, Size, Transformation,
};
use crate::graphics::mesh;
use crate::graphics::text::{Editor, Paragraph};
use crate::graphics::{Shell, Viewport};

/// A [`wgpu`] graphics renderer for [`iced`].
///
/// [`wgpu`]: https://github.com/gfx-rs/wgpu-rs
/// [`iced`]: https://github.com/iced-rs/iced
pub struct Renderer {
    engine: Engine,

    default_font: Font,
    default_text_size: Pixels,
    layers: layer::Stack,

    quad: quad::State,
    triangle: triangle::State,
    text: text::State,
    text_viewport: text::Viewport,

    #[cfg(any(feature = "svg", feature = "image"))]
    image: image::State,

    // TODO: Centralize all the image feature handling
    #[cfg(any(feature = "svg", feature = "image"))]
    image_cache: std::cell::RefCell<image::Cache>,

    staging_belt: wgpu::util::StagingBelt,

    // hyprnux patch — see PATCH.md. `present()` renders the whole frame into
    // this app-owned offscreen texture (which can declare `COPY_SRC`, unlike
    // the swapchain surface on at least one real driver — see
    // `window::compositor::configure_surface`'s doc) instead of directly
    // into the swapchain view, then blits it onto the swapchain with an
    // ordinary textured-quad draw (`blit`, `RENDER_ATTACHMENT`-only, which
    // every backend already grants). This is what lets a custom
    // `primitive::Primitive::render` receive a `&wgpu::Texture` it can
    // actually `copy_texture_to_texture` from. `screenshot()` doesn't need
    // this — it already renders into its own `COPY_SRC`-capable texture.
    scene_target: Option<SceneTarget>,
    blit: Option<Blit>,

    // hyprnux patch — see `PATCH.md`, "## Item presenter hook". Lets
    // `hyprnux_ui::internal::subsurface`'s registry piggyback on this
    // `Renderer`'s own `present()` call to render + present every visible
    // compositor "item" subsurface *before* `window::compositor::present`
    // (the free fn that calls `present()`, below) reaches the parent
    // window's own `frame.present()`. Ordering, not timing, is what
    // matters here: libwayland-client marshals every request from any
    // handle on one connection into a single wire buffer in call order,
    // independent of which `EventQueue` issued it — so it's enough that
    // the items' `wl_surface.commit()`s are marshalled (inside this
    // closure) before the parent's commit is marshalled, which this call
    // site guarantees regardless of flush timing.
    //
    // Installed lazily (set-if-absent) by the glass-item widget's `draw()`
    // the first time it runs against a given `Renderer` — see
    // `hyprnux_ui::components::glass_item`. Since `draw()` is only ever
    // called by `iced_runtime::UserInterface::draw` against the true
    // per-window main `Renderer` (an item's own `Renderer`, driven manually
    // by the registry, never passes through `UserInterface::draw`), there
    // is no risk of this hook recursing into itself, and multi-window
    // scoping falls out for free: each window's first glass-item draw
    // installs its own hook against its own registry.
    //
    // hyprnux patch — see `PATCH.md`, "Item scale fix": the
    // closure also receives this call's `viewport.scale_factor()`, the
    // host window's *live*, per-frame scale (iced_winit re-negotiates this
    // from the compositor's `wl_surface` configure events; it is never
    // stale the way a value captured once at `window::open` time can be —
    // see that section for the bug this replaced). The registry stores it
    // and uses it for every item it sizes/positions from then on, instead
    // of the one-shot value `attach()` used to hand it.
    item_presenter: Option<std::sync::Arc<dyn Fn(&Engine, f32) + Send + Sync>>,

    // hyprnux patch — see `PATCH.md`, "Item color pipeline fix". `false` on
    // every `Renderer` that never calls `set_item_color_fixup` (in
    // particular the host window's own renderer, which never touches this
    // field — keeping its `blit_scene_to_frame` path byte-identical to
    // before this patch). Set `true` once by
    // `hyprnux_ui::internal::subsurface::registry::ensure_item` on every
    // compositor-item renderer it creates.
    item_color_fixup: bool,
}

/// The offscreen texture `present()` renders into. See the doc on
/// `Renderer::scene_target`.
struct SceneTarget {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    size: (u32, u32),
}

/// A single textured-quad draw that copies `SceneTarget` onto the real
/// swapchain view — the portable stand-in for a direct
/// `copy_texture_to_texture` onto a swapchain image, which is not
/// universally allowed (see `window::compositor::configure_surface`).
struct Blit {
    pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    format: wgpu::TextureFormat,
    mode: BlitMode,
}

/// Which fragment shader [`Blit`] compiles — see `PATCH.md`, "Item color
/// pipeline fix" and "Surface format modes" for the color-pipeline bug this
/// exists to work around.
///
/// `SceneTarget` is always built in `self.engine.format` — the *host
/// window's* negotiated format, shared by every `Renderer` cloned from the
/// same `Engine` (see `PATCH.md`'s "Item scene-target format fix") — never
/// the blit destination's own format. For the host window, the blit
/// destination is *always* that same `engine.format` by construction
/// (`window::compositor::present` passes `frame.texture.format()`, which —
/// for the one surface `Engine::new` was built against — is `engine.format`
/// itself), so a plain [`BlitMode::Passthrough`] sample-and-store
/// round-trips correctly no matter which format that shared one turns out
/// to be: sampling (auto-decode, if sRGB) then storing (auto-encode, if
/// sRGB) into an identically-formatted destination is always a lossless
/// no-op, and a non-sRGB destination has no hardware encode/decode step to
/// worry about either way. The host window's own renderer never sets
/// `item_color_fixup`, so it always takes this branch.
///
/// A compositor *item* (`internal::subsurface`) breaks the "always the same
/// format" half of that argument on purpose: it renders through a
/// `Renderer` cloned from the host's `Engine` (so its `SceneTarget` is still
/// built in the *host's* `engine.format`), but presents through its *own*,
/// independently negotiated `wgpu::Surface` — a non-sRGB 8-bit format when
/// the WSI offers one (`internal::subsurface::item::Item::create`'s
/// preference order). Which blit that item needs depends on what
/// `engine.format` actually is, i.e. which `HYPRNUX_SURFACE_FORMAT` mode the
/// host negotiated (`window::compositor::surface_format_mode`):
///
/// - **Host format is floating-point** (`fp16` mode, e.g.
///   `Rgba16Float` on this repo's HDR setup): `self.engine`'s quad/text/
///   triangle pipelines blend into it as *premultiplied* color + coverage
///   alpha (ordinary alpha-blend math, done in whatever numeric space the
///   render target uses — see `color::GAMMA_CORRECTION`'s doc for how that
///   space is chosen). Sampling that scene applies no decode (a float
///   format isn't sRGB-tagged) and writing straight to a non-sRGB 8-bit
///   item destination applies no encode either — a `Passthrough` blit there
///   would store those values completely unadjusted for the destination's
///   own display convention, which is the pale/washed-out-icon bug
///   [`BlitMode::UnpremultiplyEncodePremultiply`] exists to fix: it samples
///   the premultiplied scene color, divides out alpha to recover the
///   straight color, applies the sRGB OETF to *that*, then re-premultiplies
///   before storing — see `ITEM_BLIT_SHADER`. This is today's exact,
///   previously-only path, unchanged.
/// - **Host format is an 8-bit or 10-bit non-float, non-sRGB UNORM format**
///   (`8bit`/`10bit` mode, e.g. `Bgra8Unorm`/`Rgb10a2Unorm`): the scene
///   already holds values in the *same* numeric convention a non-sRGB item
///   destination expects — nothing about how they got there needs a manual
///   encode, only (for `10bit`) a precision/format conversion the sample+
///   store already performs. [`BlitMode::Passthrough`] is correct here,
///   the same way it already is for the host window's own blit.
///
/// `blit_scene_to_frame` picks between these using both `item_color_fixup`
/// (`true` only on a compositor item's own renderer) and whether the host's
/// `engine.format` is one of the floating-point formats above — never on
/// the destination's sRGB-ness alone, which by itself can't distinguish an
/// `8bit`/`10bit` host (needs `Passthrough`) from an `fp16` host (needs the
/// manual encode) once `Item::create`'s preference order has already ruled
/// out an sRGB *destination* in both cases. A destination that still came
/// back sRGB anyway (the WSI offered no non-sRGB 8-bit format at all — not
/// observed on any driver this was tested against) keeps
/// [`BlitMode::Passthrough`] regardless of host format, since automatic
/// hardware encode-on-write would otherwise double up with a manual one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlitMode {
    /// Sample and store verbatim — the only mode the host window's own
    /// blit ever uses, unchanged from before this patch.
    Passthrough,
    /// Manually unpremultiply, sRGB-encode, and re-premultiply — see this
    /// enum's own doc and `ITEM_BLIT_SHADER`.
    UnpremultiplyEncodePremultiply,
}

/// hyprnux patch — see `BlitMode`'s doc and `PATCH.md`,
/// "Surface format modes". Whether `format` is one of the floating-point
/// render-target formats a WSI can negotiate for the main window — the case
/// [`BlitMode::UnpremultiplyEncodePremultiply`] was designed for. A UNORM
/// format (8-bit or 10-bit) already stores values in the numeric convention
/// a non-sRGB item destination expects, so it does *not* count here even
/// though it's also non-sRGB.
fn is_float_scene_format(format: wgpu::TextureFormat) -> bool {
    matches!(
        format,
        wgpu::TextureFormat::R16Float
            | wgpu::TextureFormat::Rg16Float
            | wgpu::TextureFormat::Rgba16Float
            | wgpu::TextureFormat::R32Float
            | wgpu::TextureFormat::Rg32Float
            | wgpu::TextureFormat::Rgba32Float
    )
}

const BLIT_SHADER: &str = "
@group(0) @binding(0) var blit_tex: texture_2d<f32>;
@group(0) @binding(1) var blit_sampler: sampler;

struct VOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> VOut {
    var pos = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
    );
    var uv = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 0.0),
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(1.0, 0.0),
    );
    var out: VOut;
    out.position = vec4<f32>(pos[i], 0.0, 1.0);
    out.uv = uv[i];
    return out;
}

@fragment
fn fs_main(in: VOut) -> @location(0) vec4<f32> {
    return textureSample(blit_tex, blit_sampler, in.uv);
}
";

/// hyprnux patch — see `PATCH.md`, "Item color pipeline fix" and
/// [`BlitMode::UnpremultiplyEncodePremultiply`]'s doc. Same vertex stage as
/// `BLIT_SHADER`; the fragment stage unpremultiplies the sampled (linear,
/// premultiplied) scene color, applies the sRGB OETF to the recovered
/// straight color, then re-premultiplies before storing — so a non-sRGB
/// (no further hardware encode) destination ends up holding correctly
/// gamma-encoded, correctly premultiplied bytes in one pass.
const ITEM_BLIT_SHADER: &str = "
@group(0) @binding(0) var blit_tex: texture_2d<f32>;
@group(0) @binding(1) var blit_sampler: sampler;

struct VOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> VOut {
    var pos = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
    );
    var uv = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 0.0),
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(1.0, 0.0),
    );
    var out: VOut;
    out.position = vec4<f32>(pos[i], 0.0, 1.0);
    out.uv = uv[i];
    return out;
}

// IEC 61966-2-1 sRGB OETF, applied per channel to an already-clamped
// straight (non-premultiplied) linear color.
fn srgb_encode(c: vec3<f32>) -> vec3<f32> {
    let low = c * 12.92;
    let high = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(high, low, c <= vec3<f32>(0.0031308));
}

@fragment
fn fs_main(in: VOut) -> @location(0) vec4<f32> {
    let sample = textureSample(blit_tex, blit_sampler, in.uv);
    let alpha = sample.a;
    if (alpha <= 0.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    let straight = clamp(sample.rgb / alpha, vec3<f32>(0.0), vec3<f32>(1.0));
    let encoded = srgb_encode(straight);
    return vec4<f32>(encoded * alpha, alpha);
}
";

impl Blit {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat, mode: BlitMode) -> Self {
        let source = match mode {
            BlitMode::Passthrough => BLIT_SHADER,
            BlitMode::UnpremultiplyEncodePremultiply => ITEM_BLIT_SHADER,
        };
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("iced_wgpu.scene_blit.shader"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });

        let bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("iced_wgpu.scene_blit.bind_group_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(
                            wgpu::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                ],
            });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("iced_wgpu.scene_blit.pipeline_layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("iced_wgpu.scene_blit.pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview: None,
            cache: None,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("iced_wgpu.scene_blit.sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        Self {
            pipeline,
            bind_group_layout,
            sampler,
            format,
            mode,
        }
    }
}

impl Renderer {
    pub fn new(
        engine: Engine,
        default_font: Font,
        default_text_size: Pixels,
    ) -> Self {
        Self {
            default_font,
            default_text_size,
            layers: layer::Stack::new(),

            quad: quad::State::new(),
            triangle: triangle::State::new(
                &engine.device,
                &engine.triangle_pipeline,
            ),
            text: text::State::new(),
            text_viewport: engine.text_pipeline.create_viewport(&engine.device),

            #[cfg(any(feature = "svg", feature = "image"))]
            image: image::State::new(),

            #[cfg(any(feature = "svg", feature = "image"))]
            image_cache: std::cell::RefCell::new(engine.create_image_cache()),

            // TODO: Resize belt smartly (?)
            // It would be great if the `StagingBelt` API exposed methods
            // for introspection to detect when a resize may be worth it.
            staging_belt: wgpu::util::StagingBelt::new(
                buffer::MAX_WRITE_SIZE as u64,
            ),

            scene_target: None,
            blit: None,
            item_presenter: None,
            item_color_fixup: false,

            engine,
        }
    }

    // hyprnux patch — see `PATCH.md`, "## Item presenter hook" and "##
    // Engine GPU-context accessors".

    /// A clone of this renderer's [`Engine`] — the pipelines, glyph atlas
    /// and GPU handles it draws with. Cheap: every field is `Arc`-backed or
    /// a plain wgpu handle (see [`Engine`]'s own doc).
    ///
    /// The one external consumer is
    /// `hyprnux_ui::internal::subsurface::registry`, which clones the main
    /// window's engine to create one `Renderer` per compositor "item" —
    /// reusing this crate's own one-`Renderer`-per-surface pattern (see
    /// [`window::compositor::Compositor::create_renderer`]) at item
    /// granularity instead of inventing a second rendering concept.
    pub fn engine(&self) -> Engine {
        self.engine.clone()
    }

    /// Whether an item presenter is already installed on this renderer —
    /// lets a caller avoid reinstalling (and reallocating the `Arc`) one
    /// every frame.
    pub fn has_item_presenter(&self) -> bool {
        self.item_presenter.is_some()
    }

    /// Installs the closure `present()` calls, with this renderer's own
    /// [`Engine`] and this call's live `viewport.scale_factor()`,
    /// immediately after this renderer's own frame has been submitted and
    /// *before* the caller's swapchain `frame.present()` — see the field
    /// doc on `item_presenter` for why that ordering is what makes real
    /// compositor glass items work, and for why the scale factor is threaded
    /// through this way. Overwrites any previously installed presenter.
    pub fn set_item_presenter(
        &mut self,
        presenter: std::sync::Arc<dyn Fn(&Engine, f32) + Send + Sync>,
    ) {
        self.item_presenter = Some(presenter);
    }

    /// Opts this renderer's `present()`/blit into
    /// [`BlitMode::UnpremultiplyEncodePremultiply`] whenever its destination
    /// surface format turns out to be non-sRGB — see that mode's doc and
    /// `PATCH.md`, "Item color pipeline fix". `false` by default (every
    /// renderer that never calls this, in particular the host window's own,
    /// keeps today's exact `BlitMode::Passthrough` behavior).
    ///
    /// The one caller is
    /// `hyprnux_ui::internal::subsurface::registry::ensure_item`, once, right
    /// after creating each compositor item's own `Renderer`.
    pub fn set_item_color_fixup(&mut self, enabled: bool) {
        self.item_color_fixup = enabled;
    }

    /// (Re)creates `scene_target` to match `size`, if it doesn't already.
    /// See the doc on `Renderer::scene_target`.
    fn ensure_scene_target(&mut self, size: (u32, u32), format: wgpu::TextureFormat) {
        if let Some(target) = &self.scene_target {
            if target.size == size {
                return;
            }
        }

        let texture = self.engine.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("iced_wgpu.scene_target"),
            size: wgpu::Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        self.scene_target = Some(SceneTarget {
            texture,
            view,
            size,
        });
    }

    /// Draws `SceneTarget` onto `frame` with an ordinary textured-quad draw
    /// — see the doc on `Renderer::scene_target` for why this exists instead
    /// of a plain `copy_texture_to_texture`.
    fn blit_scene_to_frame(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &wgpu::TextureView,
        format: wgpu::TextureFormat,
    ) {
        let scene = self
            .scene_target
            .as_ref()
            .expect("scene target ensured before blit_scene_to_frame");

        // hyprnux patch — see `PATCH.md`, "Item color pipeline fix" and
        // "Surface format modes", and `BlitMode`'s doc. `item_color_fixup`
        // is only ever `true` on a compositor item's own `Renderer` (see
        // `set_item_color_fixup`); even then, the manual-encode mode is only
        // needed when both (a) `format` (the blit *destination*, i.e.
        // `target_format`/`frame`'s own format — not `scene`'s) is non-sRGB
        // (a destination that still came back sRGB despite `Item::create`'s
        // preference — no non-sRGB 8-bit format offered — keeps
        // `Passthrough`, since automatic hardware encode-on-write would
        // otherwise double up with a manual one), and (b) `self.engine.format`
        // (the *host's* negotiated format an item's `SceneTarget` is always
        // built in) is a floating-point format: an `8bit`/`10bit`-mode host
        // already writes values in the item destination's own convention, so
        // it needs the same `Passthrough` blit the host window's own render
        // path uses, not the `fp16`-host manual encode. The host window's
        // renderer never sets `item_color_fixup`, so this is always
        // `Passthrough` for it — byte-identical to before this patch.
        let mode = if self.item_color_fixup
            && !format.is_srgb()
            && is_float_scene_format(self.engine.format)
        {
            BlitMode::UnpremultiplyEncodePremultiply
        } else {
            BlitMode::Passthrough
        };

        if self
            .blit
            .as_ref()
            .is_none_or(|blit| blit.format != format || blit.mode != mode)
        {
            self.blit = Some(Blit::new(&self.engine.device, format, mode));
        }
        let blit = self.blit.as_ref().expect("blit pipeline just ensured");

        let bind_group = self.engine.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("iced_wgpu.scene_blit.bind_group"),
            layout: &blit.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&scene.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&blit.sampler),
                },
            ],
        });

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("iced_wgpu.scene_blit.pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: frame,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&blit.pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.draw(0..6, 0..1);
    }

    fn draw(
        &mut self,
        clear_color: Option<Color>,
        target: &wgpu::TextureView,
        // hyprnux patch: threaded through to `render` so a custom primitive
        // can copy the frame-so-far beneath its own bounds. See primitive.rs.
        target_texture: &wgpu::Texture,
        viewport: &Viewport,
    ) -> wgpu::CommandEncoder {
        let mut encoder = self.engine.device.create_command_encoder(
            &wgpu::CommandEncoderDescriptor {
                label: Some("iced_wgpu encoder"),
            },
        );

        self.prepare(&mut encoder, viewport);
        self.render(&mut encoder, target, target_texture, clear_color, viewport);

        self.quad.trim();
        self.triangle.trim();
        self.text.trim();

        // TODO: Provide window id (?)
        self.engine.trim();

        #[cfg(any(feature = "svg", feature = "image"))]
        {
            self.image.trim();
            self.image_cache.borrow_mut().trim();
        }

        encoder
    }

    pub fn present(
        &mut self,
        clear_color: Option<Color>,
        target_format: wgpu::TextureFormat,
        frame: &wgpu::TextureView,
        viewport: &Viewport,
    ) -> wgpu::SubmissionIndex {
        // hyprnux patch: render into `scene_target` (which can declare
        // `COPY_SRC`) instead of `frame` directly, then blit — see the doc
        // on `scene_target`/PATCH.md.
        //
        // hyprnux patch: `scene_target`
        // is sized/formatted for `self.engine.format`, *not* the caller's
        // `target_format`. `self.engine`'s pipelines (`quad`/`text`/
        // `triangle`) are built once, in `Engine::new`, for one fixed
        // format — the format the *host window's* surface negotiated at
        // `Compositor::request` time. For the main window, `target_format`
        // (== `frame.texture.format()`, see `window::compositor::present`)
        // is always that same value by construction, so this made no
        // observable difference there. It stops being true the moment a
        // second surface renders through a `Renderer` cloned from that same
        // `Engine` but negotiated its *own*, independently-chosen format —
        // exactly what `internal::subsurface`'s compositor "items" do (see
        // `registry.rs`'s `present_all`): an item's `wgpu::Surface` picks
        // whatever sRGB format *its* capabilities offer (`Item::create`),
        // which need not match the engine's. Passing that mismatched
        // `target_format` straight into `ensure_scene_target` used to build
        // the scene texture in the *item's* format while `self.draw` still
        // recorded commands with pipelines fixed to the *engine's* format —
        // a `wgpu` validation panic ("Render pipeline targets are
        // incompatible with render pass") the moment any quad/text/triangle
        // drew, immediately followed by a second, unrecoverable panic
        // unwinding through the still-acquired, still-unpresented item
        // `SurfaceTexture`'s own `Drop` (a panic during a panic aborts the
        // process — see `registry.rs`'s `present_all` for the mitigation on
        // that side). The scene texture only ever needs to match the
        // pipelines that draw into it; the blit below is what's responsible
        // for landing on `target_format`, and already builds/caches a
        // pipeline for whatever format `frame` actually is.
        let physical_size = viewport.physical_size();
        self.ensure_scene_target((physical_size.width, physical_size.height), self.engine.format);
        let scene = self
            .scene_target
            .as_ref()
            .expect("scene target just ensured");
        let scene_view = scene.view.clone();
        let scene_texture = scene.texture.clone();

        let mut encoder = self.draw(clear_color, &scene_view, &scene_texture, viewport);
        self.blit_scene_to_frame(&mut encoder, frame, target_format);

        self.staging_belt.finish();
        let submission = self.engine.queue.submit([encoder.finish()]);
        self.staging_belt.recall();

        // hyprnux patch — see `item_presenter`'s field doc and PATCH.md.
        // Cloning the `Arc` (not calling through `&self.item_presenter`
        // directly) avoids holding a borrow of `self` across a call that
        // itself takes `&self.engine`.
        if let Some(presenter) = self.item_presenter.clone() {
            presenter(&self.engine, viewport.scale_factor());
        }

        submission
    }

    /// Renders the current surface to an offscreen buffer.
    ///
    /// Returns RGBA bytes of the texture data.
    pub fn screenshot(
        &mut self,
        viewport: &Viewport,
        background_color: Color,
    ) -> Vec<u8> {
        #[derive(Clone, Copy, Debug)]
        struct BufferDimensions {
            width: u32,
            height: u32,
            unpadded_bytes_per_row: usize,
            padded_bytes_per_row: usize,
        }

        impl BufferDimensions {
            fn new(size: Size<u32>) -> Self {
                let unpadded_bytes_per_row = size.width as usize * 4; //slice of buffer per row; always RGBA
                let alignment = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize; //256
                let padded_bytes_per_row_padding = (alignment
                    - unpadded_bytes_per_row % alignment)
                    % alignment;
                let padded_bytes_per_row =
                    unpadded_bytes_per_row + padded_bytes_per_row_padding;

                Self {
                    width: size.width,
                    height: size.height,
                    unpadded_bytes_per_row,
                    padded_bytes_per_row,
                }
            }
        }

        let dimensions = BufferDimensions::new(viewport.physical_size());

        let texture_extent = wgpu::Extent3d {
            width: dimensions.width,
            height: dimensions.height,
            depth_or_array_layers: 1,
        };

        let texture =
            self.engine.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("iced_wgpu.offscreen.source_texture"),
                size: texture_extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.engine.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self.draw(Some(background_color), &view, &texture, viewport);

        let texture = crate::color::convert(
            &self.engine.device,
            &mut encoder,
            texture,
            if graphics::color::GAMMA_CORRECTION {
                wgpu::TextureFormat::Rgba8UnormSrgb
            } else {
                wgpu::TextureFormat::Rgba8Unorm
            },
        );

        let output_buffer =
            self.engine.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("iced_wgpu.offscreen.output_texture_buffer"),
                size: (dimensions.padded_bytes_per_row
                    * dimensions.height as usize) as u64,
                usage: wgpu::BufferUsages::MAP_READ
                    | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });

        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &output_buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(dimensions.padded_bytes_per_row as u32),
                    rows_per_image: None,
                },
            },
            texture_extent,
        );

        self.staging_belt.finish();
        let index = self.engine.queue.submit([encoder.finish()]);
        self.staging_belt.recall();

        let slice = output_buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});

        let _ = self.engine.device.poll(wgpu::PollType::Wait {
            submission_index: Some(index),
            timeout: None,
        });

        let mapped_buffer = slice.get_mapped_range();

        mapped_buffer.chunks(dimensions.padded_bytes_per_row).fold(
            vec![],
            |mut acc, row| {
                acc.extend(&row[..dimensions.unpadded_bytes_per_row]);
                acc
            },
        )
    }

    fn prepare(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        viewport: &Viewport,
    ) {
        let scale_factor = viewport.scale_factor();

        self.text_viewport
            .update(&self.engine.queue, viewport.physical_size());

        let physical_bounds = Rectangle::<f32>::from(Rectangle::with_size(
            viewport.physical_size(),
        ));

        self.layers.merge();

        for layer in self.layers.iter() {
            let clip_bounds = layer.bounds * scale_factor;

            if physical_bounds
                .intersection(&clip_bounds)
                .and_then(Rectangle::snap)
                .is_none()
            {
                continue;
            }

            if !layer.quads.is_empty() {
                let prepare_span = debug::prepare(debug::Primitive::Quad);

                self.quad.prepare(
                    &self.engine.quad_pipeline,
                    &self.engine.device,
                    &mut self.staging_belt,
                    encoder,
                    &layer.quads,
                    viewport.projection(),
                    scale_factor,
                );

                prepare_span.finish();
            }

            if !layer.triangles.is_empty() {
                let prepare_span = debug::prepare(debug::Primitive::Triangle);

                self.triangle.prepare(
                    &self.engine.triangle_pipeline,
                    &self.engine.device,
                    &mut self.staging_belt,
                    encoder,
                    &layer.triangles,
                    Transformation::scale(scale_factor),
                    viewport.physical_size(),
                );

                prepare_span.finish();
            }

            if !layer.primitives.is_empty() {
                let prepare_span = debug::prepare(debug::Primitive::Shader);

                let mut primitive_storage = self
                    .engine
                    .primitive_storage
                    .write()
                    .expect("Write primitive storage");

                for instance in &layer.primitives {
                    instance.primitive.prepare(
                        &mut primitive_storage,
                        &self.engine.device,
                        &self.engine.queue,
                        self.engine.format,
                        &instance.bounds,
                        viewport,
                    );
                }

                prepare_span.finish();
            }

            #[cfg(any(feature = "svg", feature = "image"))]
            if !layer.images.is_empty() {
                let prepare_span = debug::prepare(debug::Primitive::Image);

                self.image.prepare(
                    &self.engine.image_pipeline,
                    &self.engine.device,
                    &mut self.staging_belt,
                    encoder,
                    &mut self.image_cache.borrow_mut(),
                    &layer.images,
                    viewport.projection(),
                    scale_factor,
                );

                prepare_span.finish();
            }

            if !layer.text.is_empty() {
                let prepare_span = debug::prepare(debug::Primitive::Text);

                self.text.prepare(
                    &self.engine.text_pipeline,
                    &self.engine.device,
                    &self.engine.queue,
                    &self.text_viewport,
                    encoder,
                    &layer.text,
                    layer.bounds,
                    Transformation::scale(scale_factor),
                );

                prepare_span.finish();
            }
        }
    }

    fn render(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &wgpu::TextureView,
        // hyprnux patch: see primitive.rs's `render` doc for why this is
        // needed alongside `frame`.
        frame_texture: &wgpu::Texture,
        clear_color: Option<Color>,
        viewport: &Viewport,
    ) {
        use std::mem::ManuallyDrop;

        let mut render_pass = ManuallyDrop::new(encoder.begin_render_pass(
            &wgpu::RenderPassDescriptor {
                label: Some("iced_wgpu render pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: frame,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: match clear_color {
                            Some(background_color) => wgpu::LoadOp::Clear({
                                let [r, g, b, a] =
                                    graphics::color::pack(background_color)
                                        .components();

                                wgpu::Color {
                                    r: f64::from(r),
                                    g: f64::from(g),
                                    b: f64::from(b),
                                    a: f64::from(a),
                                }
                            }),
                            None => wgpu::LoadOp::Load,
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            },
        ));

        let mut quad_layer = 0;
        let mut mesh_layer = 0;
        let mut text_layer = 0;

        #[cfg(any(feature = "svg", feature = "image"))]
        let mut image_layer = 0;

        let scale_factor = viewport.scale_factor();
        let physical_bounds = Rectangle::<f32>::from(Rectangle::with_size(
            viewport.physical_size(),
        ));

        let scale = Transformation::scale(scale_factor);

        for layer in self.layers.iter() {
            let Some(physical_bounds) =
                physical_bounds.intersection(&(layer.bounds * scale_factor))
            else {
                continue;
            };

            let Some(scissor_rect) = physical_bounds.snap() else {
                continue;
            };

            if !layer.quads.is_empty() {
                let render_span = debug::render(debug::Primitive::Quad);
                self.quad.render(
                    &self.engine.quad_pipeline,
                    quad_layer,
                    scissor_rect,
                    &layer.quads,
                    &mut render_pass,
                );
                render_span.finish();

                quad_layer += 1;
            }

            if !layer.triangles.is_empty() {
                let _ = ManuallyDrop::into_inner(render_pass);

                let render_span = debug::render(debug::Primitive::Triangle);
                mesh_layer += self.triangle.render(
                    &self.engine.triangle_pipeline,
                    encoder,
                    frame,
                    mesh_layer,
                    &layer.triangles,
                    physical_bounds,
                    scale,
                );
                render_span.finish();

                render_pass = ManuallyDrop::new(encoder.begin_render_pass(
                    &wgpu::RenderPassDescriptor {
                        label: Some("iced_wgpu render pass"),
                        color_attachments: &[Some(
                            wgpu::RenderPassColorAttachment {
                                view: frame,
                                depth_slice: None,
                                resolve_target: None,
                                ops: wgpu::Operations {
                                    load: wgpu::LoadOp::Load,
                                    store: wgpu::StoreOp::Store,
                                },
                            },
                        )],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    },
                ));
            }

            if !layer.primitives.is_empty() {
                let render_span = debug::render(debug::Primitive::Shader);

                let primitive_storage = self
                    .engine
                    .primitive_storage
                    .read()
                    .expect("Read primitive storage");

                let mut need_render = Vec::new();

                for instance in &layer.primitives {
                    let bounds = instance.bounds * scale;

                    if let Some(clip_bounds) = (instance.bounds * scale)
                        .intersection(&physical_bounds)
                        .and_then(Rectangle::snap)
                    {
                        render_pass.set_viewport(
                            bounds.x,
                            bounds.y,
                            bounds.width,
                            bounds.height,
                            0.0,
                            1.0,
                        );

                        render_pass.set_scissor_rect(
                            clip_bounds.x,
                            clip_bounds.y,
                            clip_bounds.width,
                            clip_bounds.height,
                        );

                        let drawn = instance
                            .primitive
                            .draw(&primitive_storage, &mut render_pass);

                        if !drawn {
                            need_render.push((instance, clip_bounds));
                        }
                    }
                }

                render_pass.set_viewport(
                    0.0,
                    0.0,
                    viewport.physical_width() as f32,
                    viewport.physical_height() as f32,
                    0.0,
                    1.0,
                );

                render_pass.set_scissor_rect(
                    0,
                    0,
                    viewport.physical_width(),
                    viewport.physical_height(),
                );

                if !need_render.is_empty() {
                    let _ = ManuallyDrop::into_inner(render_pass);

                    for (instance, clip_bounds) in need_render {
                        instance.primitive.render(
                            &primitive_storage,
                            encoder,
                            frame,
                            frame_texture,
                            &clip_bounds,
                        );
                    }

                    render_pass = ManuallyDrop::new(encoder.begin_render_pass(
                        &wgpu::RenderPassDescriptor {
                            label: Some("iced_wgpu render pass"),
                            color_attachments: &[Some(
                                wgpu::RenderPassColorAttachment {
                                    view: frame,
                                    depth_slice: None,
                                    resolve_target: None,
                                    ops: wgpu::Operations {
                                        load: wgpu::LoadOp::Load,
                                        store: wgpu::StoreOp::Store,
                                    },
                                },
                            )],
                            depth_stencil_attachment: None,
                            timestamp_writes: None,
                            occlusion_query_set: None,
                        },
                    ));
                }

                render_span.finish();
            }

            #[cfg(any(feature = "svg", feature = "image"))]
            if !layer.images.is_empty() {
                let render_span = debug::render(debug::Primitive::Image);
                self.image.render(
                    &self.engine.image_pipeline,
                    image_layer,
                    scissor_rect,
                    &mut render_pass,
                );
                render_span.finish();

                image_layer += 1;
            }

            if !layer.text.is_empty() {
                let render_span = debug::render(debug::Primitive::Text);
                text_layer += self.text.render(
                    &self.engine.text_pipeline,
                    &self.text_viewport,
                    text_layer,
                    &layer.text,
                    scissor_rect,
                    &mut render_pass,
                );
                render_span.finish();
            }
        }

        let _ = ManuallyDrop::into_inner(render_pass);

        debug::layers_rendered(|| {
            self.layers
                .iter()
                .filter(|layer| {
                    !layer.is_empty()
                        && physical_bounds
                            .intersection(&(layer.bounds * scale_factor))
                            .is_some_and(|viewport| viewport.snap().is_some())
                })
                .count()
        });
    }
}

impl core::Renderer for Renderer {
    fn start_layer(&mut self, bounds: Rectangle) {
        self.layers.push_clip(bounds);
    }

    fn end_layer(&mut self) {
        self.layers.pop_clip();
    }

    fn start_transformation(&mut self, transformation: Transformation) {
        self.layers.push_transformation(transformation);
    }

    fn end_transformation(&mut self) {
        self.layers.pop_transformation();
    }

    fn fill_quad(
        &mut self,
        quad: core::renderer::Quad,
        background: impl Into<Background>,
    ) {
        let (layer, transformation) = self.layers.current_mut();
        layer.draw_quad(quad, background.into(), transformation);
    }

    fn reset(&mut self, new_bounds: Rectangle) {
        self.layers.reset(new_bounds);
    }

    fn allocate_image(
        &mut self,
        _handle: &core::image::Handle,
        _callback: impl FnOnce(Result<core::image::Allocation, core::image::Error>)
        + Send
        + 'static,
    ) {
        #[cfg(feature = "image")]
        self.image_cache
            .get_mut()
            .allocate_image(_handle, _callback);
    }
}

impl core::text::Renderer for Renderer {
    type Font = Font;
    type Paragraph = Paragraph;
    type Editor = Editor;

    const ICON_FONT: Font = Font::with_name("Iced-Icons");
    const CHECKMARK_ICON: char = '\u{f00c}';
    const ARROW_DOWN_ICON: char = '\u{e800}';
    const ICED_LOGO: char = '\u{e801}';
    const SCROLL_UP_ICON: char = '\u{e802}';
    const SCROLL_DOWN_ICON: char = '\u{e803}';
    const SCROLL_LEFT_ICON: char = '\u{e804}';
    const SCROLL_RIGHT_ICON: char = '\u{e805}';

    fn default_font(&self) -> Self::Font {
        self.default_font
    }

    fn default_size(&self) -> Pixels {
        self.default_text_size
    }

    fn fill_paragraph(
        &mut self,
        text: &Self::Paragraph,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
    ) {
        let (layer, transformation) = self.layers.current_mut();

        layer.draw_paragraph(
            text,
            position,
            color,
            clip_bounds,
            transformation,
        );
    }

    fn fill_editor(
        &mut self,
        editor: &Self::Editor,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
    ) {
        let (layer, transformation) = self.layers.current_mut();
        layer.draw_editor(editor, position, color, clip_bounds, transformation);
    }

    fn fill_text(
        &mut self,
        text: core::Text,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
    ) {
        let (layer, transformation) = self.layers.current_mut();
        layer.draw_text(text, position, color, clip_bounds, transformation);
    }
}

impl graphics::text::Renderer for Renderer {
    fn fill_raw(&mut self, raw: graphics::text::Raw) {
        let (layer, transformation) = self.layers.current_mut();
        layer.draw_text_raw(raw, transformation);
    }
}

#[cfg(feature = "image")]
impl core::image::Renderer for Renderer {
    type Handle = core::image::Handle;

    fn load_image(
        &self,
        handle: &Self::Handle,
    ) -> Result<core::image::Allocation, core::image::Error> {
        self.image_cache.borrow_mut().load_image(
            &self.engine.device,
            &self.engine.queue,
            handle,
        )
    }

    fn measure_image(&self, handle: &Self::Handle) -> Option<core::Size<u32>> {
        self.image_cache.borrow_mut().measure_image(handle)
    }

    fn draw_image(
        &mut self,
        image: core::Image,
        bounds: Rectangle,
        clip_bounds: Rectangle,
    ) {
        let (layer, transformation) = self.layers.current_mut();
        layer.draw_raster(image, bounds, clip_bounds, transformation);
    }
}

#[cfg(feature = "svg")]
impl core::svg::Renderer for Renderer {
    fn measure_svg(&self, handle: &core::svg::Handle) -> core::Size<u32> {
        self.image_cache.borrow_mut().measure_svg(handle)
    }

    fn draw_svg(
        &mut self,
        svg: core::Svg,
        bounds: Rectangle,
        clip_bounds: Rectangle,
    ) {
        let (layer, transformation) = self.layers.current_mut();
        layer.draw_svg(svg, bounds, clip_bounds, transformation);
    }
}

impl graphics::mesh::Renderer for Renderer {
    fn draw_mesh(&mut self, mesh: graphics::Mesh) {
        debug_assert!(
            !mesh.indices().is_empty(),
            "Mesh must not have empty indices"
        );

        debug_assert!(
            mesh.indices().len().is_multiple_of(3),
            "Mesh indices length must be a multiple of 3"
        );

        let (layer, transformation) = self.layers.current_mut();
        layer.draw_mesh(mesh, transformation);
    }

    fn draw_mesh_cache(&mut self, cache: mesh::Cache) {
        let (layer, transformation) = self.layers.current_mut();
        layer.draw_mesh_cache(cache, transformation);
    }
}

#[cfg(feature = "geometry")]
impl graphics::geometry::Renderer for Renderer {
    type Geometry = Geometry;
    type Frame = geometry::Frame;

    fn new_frame(&self, bounds: Rectangle) -> Self::Frame {
        geometry::Frame::new(bounds)
    }

    fn draw_geometry(&mut self, geometry: Self::Geometry) {
        let (layer, transformation) = self.layers.current_mut();

        match geometry {
            Geometry::Live {
                meshes,
                images,
                text,
            } => {
                layer.draw_mesh_group(meshes, transformation);

                for image in images {
                    layer.draw_image(image, transformation);
                }

                layer.draw_text_group(text, transformation);
            }
            Geometry::Cached(cache) => {
                if let Some(meshes) = cache.meshes {
                    layer.draw_mesh_cache(meshes, transformation);
                }

                if let Some(images) = cache.images {
                    for image in images.iter().cloned() {
                        layer.draw_image(image, transformation);
                    }
                }

                if let Some(text) = cache.text {
                    layer.draw_text_cache(text, transformation);
                }
            }
        }
    }
}

impl primitive::Renderer for Renderer {
    fn draw_primitive(&mut self, bounds: Rectangle, primitive: impl Primitive) {
        let (layer, transformation) = self.layers.current_mut();
        layer.draw_primitive(bounds, primitive, transformation);
    }
}

impl graphics::compositor::Default for crate::Renderer {
    type Compositor = window::Compositor;
}

impl renderer::Headless for Renderer {
    async fn new(
        default_font: Font,
        default_text_size: Pixels,
        backend: Option<&str>,
    ) -> Option<Self> {
        if backend.is_some_and(|backend| backend != "wgpu") {
            return None;
        }

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::from_env()
                .unwrap_or(wgpu::Backends::PRIMARY),
            flags: wgpu::InstanceFlags::empty(),
            ..wgpu::InstanceDescriptor::default()
        });

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: false,
                compatible_surface: None,
            })
            .await
            .ok()?;

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("iced_wgpu [headless]"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits {
                    max_bind_groups: 2,
                    ..wgpu::Limits::default()
                },
                memory_hints: wgpu::MemoryHints::MemoryUsage,
                trace: wgpu::Trace::Off,
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
            })
            .await
            .ok()?;

        // hyprnux patch: `Engine::new` now also takes (and stores)
        // `instance`/`adapter` — see `engine.rs` and `PATCH.md`.
        let engine = Engine::new(
            instance.clone(),
            adapter.clone(),
            device,
            queue,
            if graphics::color::GAMMA_CORRECTION {
                wgpu::TextureFormat::Rgba8UnormSrgb
            } else {
                wgpu::TextureFormat::Rgba8Unorm
            },
            Some(graphics::Antialiasing::MSAAx4),
            Shell::headless(),
        );

        Some(Self::new(engine, default_font, default_text_size))
    }

    fn name(&self) -> String {
        "wgpu".to_owned()
    }

    fn screenshot(
        &mut self,
        size: Size<u32>,
        scale_factor: f32,
        background_color: Color,
    ) -> Vec<u8> {
        self.screenshot(
            &Viewport::with_physical_size(size, scale_factor),
            background_color,
        )
    }
}
