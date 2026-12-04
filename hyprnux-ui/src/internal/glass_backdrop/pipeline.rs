use std::collections::HashMap;
use std::sync::Mutex;

use iced::wgpu;
use iced::widget::shader;

/// A glass instance's persistent scratch textures — the backdrop snapshot
/// ping-pong pair — cached across frames instead of allocated fresh every
/// `render()` call. Keyed by the widget instance's key (see
/// `BackdropGlassPrimitive::key`) in `BackdropGlassPipeline::scratch_cache`,
/// evicted once that widget is gone, and only recreated when the
/// widget's physical size actually changes (resize/rescale), which is rare
/// compared to "every frame".
pub(crate) struct CachedScratch {
    /// Kept alongside `view_a` because it's the `copy_texture_to_texture`
    /// destination on every frame (needs a `&wgpu::Texture`, not just a
    /// view). `texture_b` has no equivalent use — the blur ping-pong only
    /// ever renders *into* `view_b`, which needs no separate `Texture`
    /// handle, and (like any `wgpu::TextureView`) already keeps its parent
    /// texture alive internally.
    pub texture_a: wgpu::Texture,
    pub view_a: wgpu::TextureView,
    pub view_b: wgpu::TextureView,
    pub size: (u32, u32),
}

/// Uniform buffer layout for the blur pass — matches WGSL `BlurUniforms`.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct BlurUniforms {
    pub dir_x: f32,
    pub dir_y: f32,
    pub radius: f32,
    pub _pad: f32,
}

/// Uniform buffer layout for the glass composite pass — matches WGSL
/// `GlassUniforms` field-for-field (all scalar `f32`, declared in the exact
/// same order, so the two stay in lockstep without any vec2/vec3 alignment
/// gymnastics).
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct GlassUniforms {
    pub bounds_x: f32,
    pub bounds_y: f32,
    pub full_w: f32,
    pub full_h: f32,
    pub corner_radius: f32,
    pub rounding_power: f32,
    pub inv_rounding_power: f32,
    pub edge_thickness: f32,

    pub inv_bezel_width_px: f32,
    pub uv_pad_x: f32,
    pub uv_pad_y: f32,
    pub refraction_strength: f32,

    pub refraction_flow: f32,
    pub refraction_spread: f32,
    pub chromatic_aberration: f32,
    pub lens_distortion: f32,

    pub lens_max_px: f32,
    pub fresnel_strength: f32,
    pub fresnel_tint: f32,
    pub fresnel_color_r: f32,

    pub fresnel_color_g: f32,
    pub fresnel_color_b: f32,
    pub fresnel_color_alpha: f32,
    pub specular_strength: f32,

    pub specular_angle: f32,
    pub bevel_strength: f32,
    pub bevel_size_px: f32,
    pub bevel_tint: f32,

    pub bevel_color_r: f32,
    pub bevel_color_g: f32,
    pub bevel_color_b: f32,
    pub bevel_color_alpha: f32,

    pub bevel_angle: f32,
    pub bevel_shadow: f32,
    pub glass_opacity: f32,
    pub tint_color_r: f32,

    pub tint_color_g: f32,
    pub tint_color_b: f32,
    pub tint_alpha: f32,
    pub brightness: f32,

    pub contrast: f32,
    pub saturation: f32,
    pub vibrancy: f32,
    pub vibrancy_darkness: f32,

    pub adaptive_dim: f32,
    pub adaptive_boost: f32,
    /// `1.0` when the preset keeps the backdrop's alpha (`GlassPreset::keep_backdrop_alpha`),
    /// else `0.0`. Drawn through `glass_keep_alpha_pipelines` when `1.0`.
    pub keep_backdrop_alpha: f32,
    pub _pad1: f32,
}

/// Scales what is under the glass by `1 - coverage`, the alpha `fs_glass_erase` writes.
const ERASE_UNDER: wgpu::BlendComponent = wgpu::BlendComponent {
    src_factor: wgpu::BlendFactor::Zero,
    dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
    operation: wgpu::BlendOperation::Add,
};

/// Adds the source as it is (a premultiplied colour and its alpha).
const ADD: wgpu::BlendComponent = wgpu::BlendComponent {
    src_factor: wgpu::BlendFactor::One,
    dst_factor: wgpu::BlendFactor::One,
    operation: wgpu::BlendOperation::Add,
};

/// The glass pass of a preset that keeps the backdrop's alpha, as draws in order: each
/// fragment entry point with its blending. The glass replaces the frame it was made from, as
/// the default pass does where it is opaque: the first draw scales the frame under it by
/// `1 - coverage` (`fs_glass_erase` writes the coverage, `glass_opacity × corner_alpha`, as
/// alpha), the second adds the glass (`fs_glass` writes its colour premultiplied by the
/// backdrop's alpha times that coverage). One premultiplied "over" draw instead would leave
/// `1 - backdrop alpha` of the sharp frame on top of the glass wherever the window is
/// translucent: the page under a panel would show through it unblurred.
pub(crate) const KEEP_ALPHA_DRAWS: [(&str, wgpu::BlendState); 2] = [
    (
        "fs_glass_erase",
        wgpu::BlendState {
            color: ERASE_UNDER,
            alpha: ERASE_UNDER,
        },
    ),
    (
        "fs_glass",
        wgpu::BlendState {
            color: ADD,
            alpha: ADD,
        },
    ),
];

/// Shared wgpu resources for every backdrop-glass widget instance in the
/// app. Unlike `internal::liquid_glass::GlassPipeline`, this pipeline holds
/// **no per-instance uniform buffer or bind group** — iced calls
/// `prepare()` for *every* primitive instance before calling `render()` for
/// *any* of them (see `Renderer::prepare`/`Renderer::render` in
/// iced_wgpu's `lib.rs`), so a single shared uniform buffer would be
/// overwritten by the last instance before the first one's `render()` ever
/// runs; those (and the tiny blur/glass uniform buffers, both under 200
/// bytes) stay per-frame allocations in `primitive.rs`, cheap enough that
/// caching them isn't worth the complexity of proving no
/// write-before-read hazard across the multiple sequential passes one
/// `render()` call issues into the same not-yet-submitted encoder.
///
/// `scratch_cache` is the one exception, and the expensive one:
/// per-instance backdrop-snapshot textures (up to a few hundred KB each),
/// keyed by each widget instance's `internal::glass_key::ScratchKey`,
/// evicted once that widget is gone, and reused across frames — see `CachedScratch`
/// and `primitive.rs`. `render()` only receives `&Self`, so this needs
/// interior mutability; `Mutex` (not `RefCell`) because `Pipeline: Any +
/// MaybeSend + MaybeSync` requires `Sync` on native targets, and the lock
/// is uncontended in practice (rendering is single-threaded here).
pub(crate) struct BackdropGlassPipeline {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub format: wgpu::TextureFormat,

    pub blur_pipeline: wgpu::RenderPipeline,
    pub blur_bind_group_layout: wgpu::BindGroupLayout,

    pub glass_pipeline: wgpu::RenderPipeline,
    /// The glass pass for a preset that keeps the backdrop's alpha: one pipeline per draw of
    /// [`KEEP_ALPHA_DRAWS`], in its order.
    pub glass_keep_alpha_pipelines: [wgpu::RenderPipeline; 2],
    pub glass_bind_group_layout: wgpu::BindGroupLayout,

    pub sampler: wgpu::Sampler,

    pub scratch_cache: Mutex<HashMap<u64, CachedScratch>>,

    /// `HYPRNUX_GLASS_PERF` is set: `render()` logs each glass widget's
    /// scratch size and blur passes to stderr. Read once, here, when the
    /// pipeline is created.
    pub perf_log: bool,
}

impl shader::Pipeline for BackdropGlassPipeline {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("glass_backdrop_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("glass_backdrop_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let texture_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let sampler_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let uniform_entry = |binding: u32, size: u64| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: wgpu::BufferSize::new(size),
            },
            count: None,
        };

        let blur_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("glass_backdrop_blur_bgl"),
                entries: &[
                    uniform_entry(0, std::mem::size_of::<BlurUniforms>() as u64),
                    texture_entry(1),
                    sampler_entry(2),
                ],
            });

        let glass_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("glass_backdrop_glass_bgl"),
                entries: &[
                    uniform_entry(0, std::mem::size_of::<GlassUniforms>() as u64),
                    texture_entry(1),
                    sampler_entry(2),
                ],
            });

        let make_pipeline = |label: &str,
                             layout: &wgpu::BindGroupLayout,
                             fs_entry: &str,
                             blend: Option<wgpu::BlendState>| {
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[layout],
                push_constant_ranges: &[],
            });

            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader_module,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader_module,
                    entry_point: Some(fs_entry),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                multiview: None,
                cache: None,
            })
        };

        // Blur passes fully overwrite their target (no existing content to
        // blend with) — no blending needed.
        let blur_pipeline = make_pipeline(
            "glass_backdrop_blur_pipeline",
            &blur_bind_group_layout,
            "fs_blur",
            None,
        );
        // The glass pass draws over the app's own already-rendered frame.
        let glass_pipeline = make_pipeline(
            "glass_backdrop_glass_pipeline",
            &glass_bind_group_layout,
            "fs_glass",
            Some(wgpu::BlendState::ALPHA_BLENDING),
        );
        // The same pass keeping the backdrop's alpha, so the frame keeps a translucent
        // window's transparency: see `KEEP_ALPHA_DRAWS`.
        let glass_keep_alpha_pipelines = KEEP_ALPHA_DRAWS.map(|(entry, blend)| {
            make_pipeline(
                "glass_backdrop_glass_keep_alpha_pipeline",
                &glass_bind_group_layout,
                entry,
                Some(blend),
            )
        });

        Self {
            device: device.clone(),
            queue: queue.clone(),
            format,
            blur_pipeline,
            blur_bind_group_layout,
            glass_pipeline,
            glass_keep_alpha_pipelines,
            glass_bind_group_layout,
            sampler,
            scratch_cache: Mutex::new(HashMap::new()),
            perf_log: std::env::var_os("HYPRNUX_GLASS_PERF").is_some(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{GlassUniforms, KEEP_ALPHA_DRAWS};
    use iced::wgpu;

    /// One blend of `src` over `dst`, per channel, as the GPU does it for the factors used here.
    fn blend(state: wgpu::BlendState, src: [f32; 4], dst: [f32; 4]) -> [f32; 4] {
        let factor = |factor: wgpu::BlendFactor| match factor {
            wgpu::BlendFactor::Zero => 0.0,
            wgpu::BlendFactor::One => 1.0,
            wgpu::BlendFactor::SrcAlpha => src[3],
            wgpu::BlendFactor::OneMinusSrcAlpha => 1.0 - src[3],
            other => panic!("unmodelled factor {other:?}"),
        };
        let apply = |component: wgpu::BlendComponent, s: f32, d: f32| {
            assert_eq!(component.operation, wgpu::BlendOperation::Add);
            s * factor(component.src_factor) + d * factor(component.dst_factor)
        };
        let mut out = [0.0; 4];
        for i in 0..3 {
            out[i] = apply(state.color, src[i], dst[i]);
        }
        out[3] = apply(state.alpha, src[3], dst[3]);
        out
    }

    /// What each keep-alpha entry point writes, as `shader.wgsl` computes it: `fs_glass_erase`
    /// the coverage as alpha, `fs_glass` the glass colour premultiplied by the backdrop's alpha
    /// times that coverage.
    fn output(entry: &str, colour: f32, backdrop_alpha: f32, coverage: f32) -> [f32; 4] {
        match entry {
            "fs_glass_erase" => [0.0, 0.0, 0.0, coverage],
            "fs_glass" => {
                let kept = backdrop_alpha * coverage;
                [colour * kept, colour * kept, colour * kept, kept]
            }
            other => panic!("unknown entry {other}"),
        }
    }

    /// Keeping the backdrop's alpha, the glass replaces the frame under it where it covers it
    /// fully, whatever that frame is: sharp text under a panel over a translucent window must
    /// not show through the blurred glass. Where it covers it partly (its rim, a
    /// `glass_opacity` below one) the frame shows at `1 - coverage`.
    #[test]
    fn keeping_the_backdrop_alpha_replaces_the_frame_under_the_glass() {
        let (colour, backdrop_alpha) = (0.8, 0.6);
        let frames = [
            [0.1, 0.1, 0.1, 1.0],    // opaque text ink
            [0.12, 0.12, 0.18, 0.6], // the translucent page around it
            [0.0, 0.0, 0.0, 0.0],    // nothing drawn
        ];
        for coverage in [1.0, 0.5] {
            for frame in frames {
                let drawn = KEEP_ALPHA_DRAWS.iter().fold(frame, |dst, (entry, state)| {
                    blend(*state, output(entry, colour, backdrop_alpha, coverage), dst)
                });
                let glass = colour * backdrop_alpha * coverage;
                let expected = [
                    glass + frame[0] * (1.0 - coverage),
                    glass + frame[1] * (1.0 - coverage),
                    glass + frame[2] * (1.0 - coverage),
                    backdrop_alpha * coverage + frame[3] * (1.0 - coverage),
                ];
                for i in 0..4 {
                    assert!(
                        (drawn[i] - expected[i]).abs() < 1e-6,
                        "coverage {coverage}, frame {frame:?}: {drawn:?} vs {expected:?}"
                    );
                }
            }
        }
    }

    /// `shader.wgsl` parses and validates with no GPU, and its `GlassUniforms` is exactly as
    /// large as the Rust struct it is filled from.
    #[test]
    fn the_shader_validates_and_its_uniforms_match() {
        let module = naga::front::wgsl::parse_str(include_str!("shader.wgsl"))
            .unwrap_or_else(|err| panic!("shader.wgsl: {err}"));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .unwrap_or_else(|err| panic!("shader.wgsl: {err:?}"));

        let glass = module
            .types
            .iter()
            .find(|(_, ty)| ty.name.as_deref() == Some("GlassUniforms"))
            .map(|(_, ty)| ty.inner.size(module.to_ctx()))
            .expect("GlassUniforms is declared");
        assert_eq!(glass as usize, std::mem::size_of::<GlassUniforms>());
        let keep_alpha_entries = super::KEEP_ALPHA_DRAWS.map(|(entry, _)| entry);
        for entry in ["vs_main", "fs_blur", "fs_glass"]
            .into_iter()
            .chain(keep_alpha_entries)
        {
            assert!(
                module.entry_points.iter().any(|point| point.name == entry),
                "{entry}"
            );
        }
    }
}
