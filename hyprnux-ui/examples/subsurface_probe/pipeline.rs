//! The item's own tiny wgpu pipeline: one draw call, `capsule.wgsl`, no
//! vertex buffer (a full-item quad generated in the vertex shader from
//! `vertex_index` alone — see the shader's doc). Rebuilt once per
//! [`CapsulePipeline::new`] call (item creation); driven every frame via
//! [`CapsulePipeline::draw`].

use iced::wgpu;

/// Must match `capsule.wgsl`'s `Uniforms` struct field-for-field (WGSL's
/// default uniform-buffer layout is `std140`-equivalent for these types,
/// which lines up with this struct's natural `repr(C)` layout since every
/// field is already 4- or 16-byte aligned).
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    size_px: [f32; 2],
    radius_px: f32,
    border_width_px: f32,
    fill_color: [f32; 4],
    border_color: [f32; 4],
    icon_color: [f32; 4],
    icon_layout: [f32; 4],
    /// x: 1.0/0.0 premultiply flag, yzw: padding — see `capsule.wgsl`'s
    /// matching field doc for why this is a whole `vec4` for one bool.
    flags: [f32; 4],
}

/// Straight (non-premultiplied) RGBA in `0.0..=1.0`, matching what
/// `capsule.wgsl` expects and how `Item` picked its alpha mode (see
/// `internal::subsurface::item`'s `PostMultiplied`-first preference).
#[derive(Debug, Clone, Copy)]
pub struct Rgba(pub f32, pub f32, pub f32, pub f32);

impl Rgba {
    fn to_array(self) -> [f32; 4] {
        [self.0, self.1, self.2, self.3]
    }
}

/// Everything the capsule's appearance can vary per draw: theme-driven
/// colors plus the physical-pixel geometry derived from the item's own
/// size and scale factor. Recomputed every frame in `main.rs` — cheap,
/// and keeps `CapsulePipeline` itself free of theme/geometry state.
#[derive(Debug, Clone, Copy)]
pub struct CapsuleParams {
    pub size_px: (f32, f32),
    pub fill: Rgba,
    pub border: Rgba,
    pub icon: Rgba,
    /// The three icons' center x-offsets from the capsule's own center,
    /// physical px, plus the shared icon radius as a fourth element.
    pub icon_layout: [f32; 4],
    /// Mirrors `hyprnux_ui::Item::premultiply_output()` for the item this
    /// draw targets — see `capsule.wgsl`'s header comment for why the
    /// shader can't just always premultiply (or never).
    pub premultiplied: bool,
}

pub struct CapsulePipeline {
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    uniform_buffer: wgpu::Buffer,
}

impl CapsulePipeline {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("subsurface_probe::capsule shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("capsule.wgsl").into()),
        });

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("subsurface_probe::capsule uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("subsurface_probe::capsule bind group layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("subsurface_probe::capsule bind group"),
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("subsurface_probe::capsule pipeline layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("subsurface_probe::capsule pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                // The shader itself computes the final composited straight-
                // alpha color (fill, border and icons all blended together
                // already) against a texture we clear to fully transparent
                // — so the pipeline just writes that color as-is rather
                // than blending it again on top.
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        Self {
            pipeline,
            bind_group,
            uniform_buffer,
        }
    }

    /// Clears `view` to fully transparent, then draws the capsule with
    /// `params`. Called from inside [`hyprnux_ui::Item::render`]'s paint
    /// callback, once per frame.
    pub fn draw(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        view: &wgpu::TextureView,
        params: CapsuleParams,
    ) {
        let uniforms = Uniforms {
            size_px: [params.size_px.0, params.size_px.1],
            radius_px: params.size_px.1 * 0.5,
            border_width_px: (params.size_px.1 / 52.0).max(1.0),
            fill_color: params.fill.to_array(),
            border_color: params.border.to_array(),
            icon_color: params.icon.to_array(),
            icon_layout: params.icon_layout,
            flags: [if params.premultiplied { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
        };
        queue.write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&uniforms));

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("subsurface_probe::capsule encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("subsurface_probe::capsule pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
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
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.draw(0..4, 0..1);
        }
        queue.submit(Some(encoder.finish()));
    }
}
