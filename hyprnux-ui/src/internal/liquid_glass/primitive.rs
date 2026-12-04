use iced::wgpu;
use iced::widget::shader;
use iced::Rectangle;

use super::config::LiquidGlassConfig;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use super::pipeline::{CaptureState, GlassPipeline, GlassUniforms, SETTLE_FRAMES};
use crate::hyprland;
use crate::internal::screencopy;

#[derive(Debug, Clone)]
pub(crate) struct GlassPrimitive {
    pub config: LiquidGlassConfig,
    pub cursor_x: f32,
    pub cursor_y: f32,
    /// Raised here while a capture is pending, so the widget keeps asking
    /// for frames until it is done: the render side cannot.
    pub capturing: Arc<AtomicBool>,
}

impl shader::Primitive for GlassPrimitive {
    type Pipeline = GlassPipeline;

    fn prepare(
        &self,
        pipeline: &mut Self::Pipeline,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &shader::Viewport,
    ) {
        let w = bounds.width.ceil() as u32;
        let h = bounds.height.ceil() as u32;

        // iced passes logical bounds to prepare(), but in.position.xy in the
        // shader is in physical pixels. Compute scale and pass physical coords.
        let scale = viewport.scale_factor();

        let uniforms = GlassUniforms {
            full_size: [bounds.width * scale, bounds.height * scale],
            corner_radius: self.config.corner_radius * scale,
            edge_thickness: self.config.edge_thickness,
            refraction_strength: self.config.refraction_strength,
            chromatic_aberration: self.config.chromatic_aberration,
            fresnel_strength: self.config.fresnel_strength,
            specular_strength: self.config.specular_strength,
            glass_opacity: self.config.glass_opacity,
            lens_distortion: self.config.lens_distortion,
            brightness: self.config.brightness,
            contrast: self.config.contrast,
            saturation: self.config.saturation,
            vibrancy: self.config.vibrancy,
            vibrancy_darkness: self.config.vibrancy_darkness,
            adaptive_dim: self.config.adaptive_dim,
            tint_color: self.config.tint_color,
            tint_alpha: self.config.tint_alpha,
            rounding_power: self.config.rounding_power,
            adaptive_boost: self.config.adaptive_boost,
            cursor_reactive: if self.config.cursor_reactive {
                1.0
            } else {
                0.0
            },
            cursor_x: self.cursor_x,
            cursor_y: self.cursor_y,
            bounds_x: bounds.x * scale,
            bounds_y: bounds.y * scale,
            viewport_width: viewport.physical_width() as f32,
            viewport_height: viewport.physical_height() as f32,
            _pad0: 0.0,
            _pad1: 0.0,
            _pad2: 0.0,
        };

        queue.write_buffer(&pipeline.uniform_buffer, 0, bytemuck::bytes_of(&uniforms));

        // Droste-free capture state machine (see `CaptureState`):
        //   Initial        → hide the bubble, go PendingCapture
        //   Ready          → check position; if changed → hide bubble, go PendingCapture
        //   PendingCapture → after SETTLE_FRAMES hidden frames, capture the clean
        //                    screen → Ready
        let viewport_size = (viewport.physical_width(), viewport.physical_height());
        if viewport_size != pipeline.viewport_size {
            pipeline.viewport_size = viewport_size;
            hyprland::invalidate_window_position();
        }
        if let Some((win_x, win_y)) = hyprland::get_window_position() {
            let screen_x = win_x + bounds.x.round() as i32;
            let screen_y = win_y + bounds.y.round() as i32;

            match pipeline.capture_state {
                // The first frame too: the screen can still show what was
                // there before this bubble appeared (a page scrolled to it).
                CaptureState::Initial => {
                    pipeline.capture_state = CaptureState::PendingCapture {
                        frames_left: SETTLE_FRAMES,
                    };
                    pipeline.skip_render = true;
                }
                CaptureState::PendingCapture { frames_left } if frames_left > 0 => {
                    pipeline.capture_state = CaptureState::PendingCapture {
                        frames_left: frames_left - 1,
                    };
                }
                CaptureState::PendingCapture { .. } => {
                    // The bubble has been hidden for SETTLE_FRAMES frames: the
                    // screen shows what is under it. Capture now.
                    if let Some(capture) =
                        screencopy::capture_region(screen_x, screen_y, w as i32, h as i32)
                    {
                        pipeline.resize_background_if_needed(capture.width, capture.height);
                        queue.write_texture(
                            wgpu::TexelCopyTextureInfo {
                                texture: &pipeline.background_texture,
                                mip_level: 0,
                                origin: wgpu::Origin3d::ZERO,
                                aspect: wgpu::TextureAspect::default(),
                            },
                            &capture.pixels,
                            wgpu::TexelCopyBufferLayout {
                                offset: 0,
                                bytes_per_row: Some(capture.width * 4),
                                rows_per_image: None,
                            },
                            wgpu::Extent3d {
                                width: capture.width,
                                height: capture.height,
                                depth_or_array_layers: 1,
                            },
                        );
                    }
                    pipeline.capture_state = CaptureState::Ready { screen_x, screen_y };
                    pipeline.skip_render = false;
                }
                CaptureState::Ready {
                    screen_x: old_x,
                    screen_y: old_y,
                } => {
                    if screen_x != old_x || screen_y != old_y {
                        // Position changed → hide the bubble, capture once
                        // frames without it have reached the screen.
                        pipeline.capture_state = CaptureState::PendingCapture {
                            frames_left: SETTLE_FRAMES,
                        };
                        pipeline.skip_render = true;
                    }
                }
            }
        }

        self.capturing.store(
            matches!(pipeline.capture_state, CaptureState::PendingCapture { .. }),
            Ordering::Release,
        );
        pipeline.rebuild_glass_bind_group();
    }

    fn render(
        &self,
        pipeline: &Self::Pipeline,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        // hyprnux/iced_wgpu patch (vendor/iced_wgpu-0.14.0/PATCH.md): unused
        // here — this primitive samples a screencopy capture, not the frame
        // drawn so far. See `internal::glass_backdrop` for the primitive
        // that uses it.
        _target_texture: &wgpu::Texture,
        clip_bounds: &Rectangle<u32>,
    ) {
        // Hide bubble for 1 frame so screencopy can capture a clean screen
        if pipeline.skip_render {
            return;
        }

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("liquid_glass_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });

        pass.set_scissor_rect(
            clip_bounds.x,
            clip_bounds.y,
            clip_bounds.width,
            clip_bounds.height,
        );

        if let Some(bind_group) = &pipeline.bind_group {
            pass.set_pipeline(&pipeline.pipeline);
            pass.set_bind_group(0, bind_group, &[]);
            pass.draw(0..6, 0..1);
        }
    }
}
