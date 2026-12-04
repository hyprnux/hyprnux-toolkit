use iced::wgpu;
use iced::widget::shader;

/// Uniform buffer layout matching the WGSL `Uniforms` struct.
/// Must be 16-byte aligned per wgpu rules.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct GlassUniforms {
    pub full_size: [f32; 2],
    pub corner_radius: f32,
    pub edge_thickness: f32,

    pub refraction_strength: f32,
    pub chromatic_aberration: f32,
    pub fresnel_strength: f32,
    pub specular_strength: f32,

    pub glass_opacity: f32,
    pub lens_distortion: f32,
    pub brightness: f32,
    pub contrast: f32,

    pub saturation: f32,
    pub vibrancy: f32,
    pub vibrancy_darkness: f32,
    pub adaptive_dim: f32,

    pub tint_color: [f32; 3],
    pub tint_alpha: f32,

    pub rounding_power: f32,
    pub adaptive_boost: f32,
    pub cursor_reactive: f32,
    pub cursor_x: f32,

    pub cursor_y: f32,
    pub bounds_x: f32,
    pub bounds_y: f32,
    pub viewport_width: f32,

    pub viewport_height: f32,
    pub _pad0: f32,
    pub _pad1: f32,
    pub _pad2: f32,
}

/// Capture state machine for Droste-free screencopy.
///
/// Screencopy captures the compositor's final output, which includes our glass
/// bubble. To avoid the Droste effect (bubble capturing itself), the bubble
/// hides, waits for frames without it to reach the screen, then captures:
///   1. Hide bubble for [`SETTLE_FRAMES`] frames (render nothing)
///   2. Capture the clean screen on the frame after
///   3. Resume rendering bubble with fresh capture
///
/// One hidden frame is not enough: the compositor may still show
/// the frame before it, so a bubble that moved (a scroll) would capture the
/// content it had moved away from and keep it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum CaptureState {
    /// Never captured yet. It waits like a move does: the screen can still
    /// show what was there before the bubble appeared (a page
    /// scrolled to it).
    Initial,
    /// Have a valid capture, rendering normally.
    Ready { screen_x: i32, screen_y: i32 },
    /// First frame or position changed: the bubble stays hidden, and
    /// captures once `frames_left` more frames have been drawn without it.
    PendingCapture { frames_left: u8 },
}

/// How many frames the bubble stays hidden before it captures:
/// the compositor can still show the frame before a hidden one.
pub(crate) const SETTLE_FRAMES: u8 = 2;

pub(crate) struct GlassPipeline {
    pub device: wgpu::Device,
    pub pipeline: wgpu::RenderPipeline,
    pub uniform_buffer: wgpu::Buffer,
    pub bind_group_layout: wgpu::BindGroupLayout,
    pub bind_group: Option<wgpu::BindGroup>,
    pub background_texture: wgpu::Texture,
    pub background_size: [u32; 2],
    pub sampler: wgpu::Sampler,
    pub format: wgpu::TextureFormat,
    pub capture_state: CaptureState,
    /// When true, render() skips drawing the glass (hides bubble for clean capture).
    pub skip_render: bool,
    /// The window's physical size at the last `prepare`: a change means
    /// the window resized, which can move its corner with no Hyprland
    /// event, so the kept window position is asked again.
    pub viewport_size: (u32, u32),
}

impl shader::Pipeline for GlassPipeline {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("liquid_glass_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("liquid_glass_bind_group_layout"),
            entries: &[
                // Uniforms
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(
                            std::mem::size_of::<GlassUniforms>() as u64,
                        ),
                    },
                    count: None,
                },
                // Background texture
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // Sampler
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("liquid_glass_pipeline_layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });

        let primitive_state = wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            polygon_mode: wgpu::PolygonMode::Fill,
            unclipped_depth: false,
            conservative: false,
        };

        // Glass render pipeline: samples from background_texture, alpha blends onto target
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("liquid_glass_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader_module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: primitive_state,
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader_module,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview: None,
            cache: None,
        });

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("liquid_glass_uniforms"),
            size: std::mem::size_of::<GlassUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("liquid_glass_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        // Background capture texture — resized in prepare() to match widget bounds
        let background_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("liquid_glass_background"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: capture_format(format),
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        Self {
            device: device.clone(),
            pipeline,
            uniform_buffer,
            bind_group_layout,
            bind_group: None,
            background_texture,
            background_size: [1, 1],
            sampler,
            format,
            capture_state: CaptureState::Initial,
            skip_render: false,
            viewport_size: (0, 0),
        }
    }
}

/// The capture texture's format: RGBA, the byte order
/// `screencopy::capture_region` writes, with the render target's sRGB-ness
/// so the backdrop's brightness is unchanged. The render target's own format
/// is often BGRA, which would swap red and blue in the glass.
fn capture_format(target: wgpu::TextureFormat) -> wgpu::TextureFormat {
    if target.is_srgb() {
        wgpu::TextureFormat::Rgba8UnormSrgb
    } else {
        wgpu::TextureFormat::Rgba8Unorm
    }
}

impl GlassPipeline {
    /// Resize the background capture texture when widget bounds change.
    pub(crate) fn resize_background_if_needed(&mut self, width: u32, height: u32) {
        let w = width.max(1);
        let h = height.max(1);
        if self.background_size == [w, h] {
            return;
        }
        self.background_texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("liquid_glass_background"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: capture_format(self.format),
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.background_size = [w, h];
    }

    /// Rebuild the glass pass bind group (samples from background_texture).
    pub(crate) fn rebuild_glass_bind_group(&mut self) {
        let bg_view = self
            .background_texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        self.bind_group = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("liquid_glass_bind_group"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&bg_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_capture_texture_is_rgba_with_the_targets_srgb() {
        use wgpu::TextureFormat::*;
        assert_eq!(capture_format(Bgra8UnormSrgb), Rgba8UnormSrgb);
        assert_eq!(capture_format(Bgra8Unorm), Rgba8Unorm);
        assert_eq!(capture_format(Rgba8Unorm), Rgba8Unorm);
    }
}
