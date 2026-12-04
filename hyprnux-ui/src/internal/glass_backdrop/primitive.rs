use iced::wgpu;
use iced::widget::shader;
use iced::Rectangle;

use super::pipeline::{BackdropGlassPipeline, BlurUniforms, CachedScratch, GlassUniforms};
use super::preset::GlassPreset;

/// A `shader::Primitive` that samples the app's own frame content already
/// drawn beneath its bounds this frame — real `backdrop-filter`-style glass,
/// no screencopy. See `vendor/iced_wgpu-0.14.0/PATCH.md`
/// for the mechanism this depends on, and `internal::glass_backdrop::mod`
/// for the module-level design note.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BackdropGlassPrimitive {
    pub preset: GlassPreset,
    /// The caller's name for this surface, for the perf log only.
    pub label: &'static str,
    /// This widget instance's key into `BackdropGlassPipeline::scratch_cache`
    /// (`internal::glass_key::ScratchKey`): stable across frames, never
    /// shared with another instance, and evicted once the widget is gone.
    pub key: u64,
}

/// Physical-pixel padding around the widget's own bounds that gets copied
/// into the backdrop snapshot. Gives the blur kernel and the edge-refraction
/// pull room to sample *slightly* outside the widget's own box (still only
/// ever from what this frame already painted underneath it — never beyond
/// the frame texture's own edges, which `copy_rect_within` clamps to).
fn padding_px(preset: &GlassPreset) -> u32 {
    let blur_radius = blur_radius_px(preset);
    ((blur_radius * 1.5 + 8.0).round() as u32).clamp(8, 64)
}

/// Maps `GlassPreset::blur_strength` (hyprglass units, tuned for a
/// `SAMPLE_PADDING_PX = 60` full-window blur) to a pixel gaussian radius
/// sized for small in-app elements. Not a faithful unit conversion —
/// hyprglass's own radius-to-pixel mapping is compositor-internal — just a
/// scale picked by looking at the result.
fn blur_radius_px(preset: &GlassPreset) -> f32 {
    (preset.blur_strength * 9.0).clamp(0.0, 24.0)
}

/// One `(x, y, width, height)` copy rectangle, already clamped so the
/// source side stays inside the frame texture and the destination side
/// stays inside the scratch texture.
struct ClampedCopy {
    src_x: u32,
    src_y: u32,
    dst_x: u32,
    dst_y: u32,
    width: u32,
    height: u32,
}

fn clamp_copy(bounds: Rectangle<u32>, pad: u32, frame_w: u32, frame_h: u32) -> ClampedCopy {
    let raw_src_x = bounds.x as i64 - pad as i64;
    let raw_src_y = bounds.y as i64 - pad as i64;
    let raw_src_x1 = bounds.x as i64 + bounds.width as i64 + pad as i64;
    let raw_src_y1 = bounds.y as i64 + bounds.height as i64 + pad as i64;

    let src_x = raw_src_x.clamp(0, frame_w as i64) as u32;
    let src_y = raw_src_y.clamp(0, frame_h as i64) as u32;
    let src_x1 = raw_src_x1.clamp(0, frame_w as i64) as u32;
    let src_y1 = raw_src_y1.clamp(0, frame_h as i64) as u32;

    let dst_x = (src_x as i64 - raw_src_x).max(0) as u32;
    let dst_y = (src_y as i64 - raw_src_y).max(0) as u32;

    ClampedCopy {
        src_x,
        src_y,
        dst_x,
        dst_y,
        width: src_x1.saturating_sub(src_x),
        height: src_y1.saturating_sub(src_y),
    }
}

fn make_scratch_texture(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    label: &str,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    })
}

/// Clears a texture to fully transparent via an empty render pass — needed
/// because `clamp_copy` may not cover the whole padded scratch texture (a
/// widget near the window edge), and an uninitialized GPU texture is
/// otherwise undefined content, not transparent black.
fn clear_texture(encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, label: &str) {
    let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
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
}

fn run_blur_pass(
    pipeline: &BackdropGlassPipeline,
    encoder: &mut wgpu::CommandEncoder,
    src_view: &wgpu::TextureView,
    dst_view: &wgpu::TextureView,
    direction: (f32, f32),
    radius: f32,
) {
    let uniforms = BlurUniforms {
        dir_x: direction.0,
        dir_y: direction.1,
        radius,
        _pad: 0.0,
    };
    let buffer = pipeline.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("glass_backdrop_blur_uniforms"),
        size: std::mem::size_of::<BlurUniforms>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    pipeline
        .queue
        .write_buffer(&buffer, 0, bytemuck::bytes_of(&uniforms));

    let bind_group = pipeline
        .device
        .create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass_backdrop_blur_bind_group"),
            layout: &pipeline.blur_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(src_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&pipeline.sampler),
                },
            ],
        });

    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("glass_backdrop_blur_pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: dst_view,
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
    pass.set_pipeline(&pipeline.blur_pipeline);
    pass.set_bind_group(0, &bind_group, &[]);
    pass.draw(0..6, 0..1);
}

/// The glass pass's uniforms for `preset` drawn over `clip_bounds`, whose
/// backdrop snapshot is padded by `pad` on every side into a
/// `scratch_w`×`scratch_h` texture. Pure: no GPU, so it is tested on its
/// own.
fn glass_uniforms(
    preset: &GlassPreset,
    clip_bounds: Rectangle<u32>,
    pad: u32,
    scratch_w: u32,
    scratch_h: u32,
) -> GlassUniforms {
    let (fresnel_r, fresnel_g, fresnel_b) = (
        preset.fresnel_color[0],
        preset.fresnel_color[1],
        preset.fresnel_color[2],
    );
    let (bevel_r, bevel_g, bevel_b) = (
        preset.bevel_color[0],
        preset.bevel_color[1],
        preset.bevel_color[2],
    );
    let (tint_r, tint_g, tint_b) = (
        preset.tint_color[0],
        preset.tint_color[1],
        preset.tint_color[2],
    );
    let min_dim = clip_bounds.width.min(clip_bounds.height).max(1) as f32;
    let bezel_width_px = (preset.edge_thickness * min_dim).max(1e-4);
    GlassUniforms {
        bounds_x: clip_bounds.x as f32,
        bounds_y: clip_bounds.y as f32,
        full_w: clip_bounds.width as f32,
        full_h: clip_bounds.height as f32,
        corner_radius: preset.corner_radius,
        rounding_power: preset.rounding_power.max(1.0),
        inv_rounding_power: 1.0 / preset.rounding_power.max(1.0),
        edge_thickness: preset.edge_thickness,

        inv_bezel_width_px: 1.0 / bezel_width_px,
        uv_pad_x: pad as f32 / scratch_w as f32,
        uv_pad_y: pad as f32 / scratch_h as f32,
        refraction_strength: preset.refraction_strength,

        refraction_flow: preset.refraction_flow,
        refraction_spread: preset.refraction_spread,
        chromatic_aberration: preset.chromatic_aberration,
        lens_distortion: preset.lens_distortion,

        lens_max_px: preset.lens_distortion * min_dim * 0.03,
        fresnel_strength: preset.fresnel_strength,
        fresnel_tint: preset.fresnel_tint,
        fresnel_color_r: fresnel_r,

        fresnel_color_g: fresnel_g,
        fresnel_color_b: fresnel_b,
        fresnel_color_alpha: preset.fresnel_color_alpha,
        specular_strength: preset.specular_strength,

        specular_angle: preset.specular_angle,
        bevel_strength: preset.bevel_strength,
        bevel_size_px: preset.bevel_size,
        bevel_tint: preset.bevel_tint,

        bevel_color_r: bevel_r,
        bevel_color_g: bevel_g,
        bevel_color_b: bevel_b,
        bevel_color_alpha: preset.bevel_color_alpha,

        bevel_angle: preset.bevel_angle,
        bevel_shadow: preset.bevel_shadow,
        glass_opacity: preset.glass_opacity,
        tint_color_r: tint_r,

        tint_color_g: tint_g,
        tint_color_b: tint_b,
        tint_alpha: preset.tint_alpha,
        brightness: preset.brightness,

        contrast: preset.contrast,
        saturation: preset.saturation,
        vibrancy: preset.vibrancy,
        vibrancy_darkness: preset.vibrancy_darkness,

        adaptive_dim: preset.adaptive_dim,
        adaptive_boost: preset.adaptive_boost,
        keep_backdrop_alpha: if preset.keep_backdrop_alpha { 1.0 } else { 0.0 },
        _pad1: 0.0,
    }
}

impl shader::Primitive for BackdropGlassPrimitive {
    type Pipeline = BackdropGlassPipeline;

    // Everything this primitive needs (device, queue, its own bounds and
    // clip rect) is only available where wgpu resources can safely be
    // allocated per-instance — see the doc on `BackdropGlassPipeline` for
    // why that means `render()`, not here. `prepare()` still has to exist
    // (the trait has no default for it) but there's nothing instance-shaped
    // to do with only `device`/`queue`/`bounds` and no `target_texture` yet.
    fn prepare(
        &self,
        _pipeline: &mut Self::Pipeline,
        _device: &wgpu::Device,
        _queue: &wgpu::Queue,
        _bounds: &Rectangle,
        _viewport: &shader::Viewport,
    ) {
    }

    fn render(
        &self,
        pipeline: &Self::Pipeline,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        target_texture: &wgpu::Texture,
        clip_bounds: &Rectangle<u32>,
    ) {
        let preset = &self.preset;
        let pad = padding_px(preset);
        let frame_w = target_texture.width();
        let frame_h = target_texture.height();

        let copy = clamp_copy(*clip_bounds, pad, frame_w, frame_h);
        if copy.width == 0 || copy.height == 0 {
            return;
        }

        let scratch_w = clip_bounds.width + 2 * pad;
        let scratch_h = clip_bounds.height + 2 * pad;

        // Cached across frames, keyed by this instance's `key` (released
        // keys evicted first) — only reallocated
        // when this instance's physical size actually changes (resize,
        // scale-factor change), not on every `render()` call. See
        // `BackdropGlassPipeline::scratch_cache`'s doc.
        let mut cache = pipeline
            .scratch_cache
            .lock()
            .expect("scratch_cache mutex poisoned");
        crate::internal::glass_key::evict_released(&mut cache);
        let needs_alloc = !cache
            .get(&self.key)
            .is_some_and(|cached| cached.size == (scratch_w, scratch_h));
        if needs_alloc {
            let texture_a = make_scratch_texture(
                &pipeline.device,
                pipeline.format,
                scratch_w,
                scratch_h,
                "glass_backdrop_scratch_a",
            );
            let texture_b = make_scratch_texture(
                &pipeline.device,
                pipeline.format,
                scratch_w,
                scratch_h,
                "glass_backdrop_scratch_b",
            );
            let view_a = texture_a.create_view(&wgpu::TextureViewDescriptor::default());
            let view_b = texture_b.create_view(&wgpu::TextureViewDescriptor::default());
            crate::internal::glass_key::note_cached(self.key);
            cache.insert(
                self.key,
                CachedScratch {
                    texture_a,
                    view_a,
                    view_b,
                    size: (scratch_w, scratch_h),
                },
            );
        }
        let cached = cache
            .get(&self.key)
            .expect("just inserted or already present");

        // 1. Snapshot the region already painted beneath this widget this
        //    frame (see PATCH.md — `target_texture` is the real swapchain
        //    texture, already containing every earlier `Stack` layer).
        //    Only cleared on (re)allocation: once stable, this widget's
        //    bounds copy the same region every frame, so any transparent
        //    padding near a screen edge was already correct and nothing
        //    else writes into this texture between frames.
        if needs_alloc {
            clear_texture(encoder, &cached.view_a, "glass_backdrop_clear_snapshot");
        }
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: target_texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: copy.src_x,
                    y: copy.src_y,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &cached.texture_a,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: copy.dst_x,
                    y: copy.dst_y,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: copy.width,
                height: copy.height,
                depth_or_array_layers: 1,
            },
        );

        // 2. Frosted blur — ping-pong horizontal/vertical, `blur_iterations`
        //    times, exactly like `GlassRenderer::blurBackground`.
        let radius = blur_radius_px(preset);
        let mut current_is_a = true;
        if radius > 0.01 {
            for _ in 0..preset.blur_iterations.max(1) {
                let (src, dst) = if current_is_a {
                    (&cached.view_a, &cached.view_b)
                } else {
                    (&cached.view_b, &cached.view_a)
                };
                run_blur_pass(
                    pipeline,
                    encoder,
                    src,
                    dst,
                    (1.0 / scratch_w as f32, 0.0),
                    radius,
                );
                current_is_a = !current_is_a;

                let (src, dst) = if current_is_a {
                    (&cached.view_a, &cached.view_b)
                } else {
                    (&cached.view_b, &cached.view_a)
                };
                run_blur_pass(
                    pipeline,
                    encoder,
                    src,
                    dst,
                    (0.0, 1.0 / scratch_h as f32),
                    radius,
                );
                current_is_a = !current_is_a;
            }
        }
        let blurred_view = if current_is_a {
            &cached.view_a
        } else {
            &cached.view_b
        };

        // 3. Glass composite — sample the blurred snapshot with the ported
        //    SDF/refraction/fresnel/specular/bevel model, blended over the
        //    frame (`target`, `LoadOp::Load`) exactly where this widget is.
        let uniforms = glass_uniforms(preset, *clip_bounds, pad, scratch_w, scratch_h);

        let glass_uniform_buffer = pipeline.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glass_backdrop_glass_uniforms"),
            size: std::mem::size_of::<GlassUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        pipeline
            .queue
            .write_buffer(&glass_uniform_buffer, 0, bytemuck::bytes_of(&uniforms));

        let glass_bind_group = pipeline
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("glass_backdrop_glass_bind_group"),
                layout: &pipeline.glass_bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: glass_uniform_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(blurred_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&pipeline.sampler),
                    },
                ],
            });

        if pipeline.perf_log {
            let iterations = preset.blur_iterations.max(1);
            let passes = if radius > 0.01 { iterations * 2 } else { 0 };
            let snapshot_bytes = (scratch_w as u64) * (scratch_h as u64) * 4 * 2; // two scratch textures
            eprintln!(
                "glass_backdrop[{}#{}]: widget {}x{} pad={} scratch={}x{} blur_passes={} snapshot_bytes={} texture_alloc={}",
                self.label,
                self.key,
                clip_bounds.width,
                clip_bounds.height,
                pad,
                scratch_w,
                scratch_h,
                passes,
                snapshot_bytes,
                needs_alloc,
            );
        }

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("glass_backdrop_glass_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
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
        pass.set_bind_group(0, &glass_bind_group, &[]);
        if preset.keep_backdrop_alpha {
            // Clears what the glass covers, then adds the glass: see `KEEP_ALPHA_DRAWS`.
            for keep_alpha_pipeline in &pipeline.glass_keep_alpha_pipelines {
                pass.set_pipeline(keep_alpha_pipeline);
                pass.draw(0..6, 0..1);
            }
        } else {
            pass.set_pipeline(&pipeline.glass_pipeline);
            pass.draw(0..6, 0..1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(x: u32, y: u32, width: u32, height: u32) -> Rectangle<u32> {
        Rectangle {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn bounds_and_padding_map_to_the_scratch_texture() {
        let preset = GlassPreset::clear(true);
        let u = glass_uniforms(&preset, bounds(10, 20, 100, 40), 8, 116, 56);
        assert_eq!(
            (u.bounds_x, u.bounds_y, u.full_w, u.full_h),
            (10.0, 20.0, 100.0, 40.0)
        );
        assert_eq!(u.uv_pad_x, 8.0 / 116.0);
        assert_eq!(u.uv_pad_y, 8.0 / 56.0);
    }

    #[test]
    fn the_bezel_width_follows_the_shorter_side() {
        let preset = GlassPreset {
            edge_thickness: 0.1,
            lens_distortion: 0.5,
            ..GlassPreset::clear(true)
        };
        let u = glass_uniforms(&preset, bounds(0, 0, 100, 40), 8, 116, 56);
        assert_eq!(u.inv_bezel_width_px, 1.0 / (0.1 * 40.0));
        assert_eq!(u.lens_max_px, 0.5 * 40.0 * 0.03);
    }

    #[test]
    fn a_zero_edge_and_an_empty_box_stay_finite() {
        let preset = GlassPreset {
            edge_thickness: 0.0,
            lens_distortion: 0.5,
            ..GlassPreset::clear(true)
        };
        let u = glass_uniforms(&preset, bounds(0, 0, 0, 0), 8, 16, 16);
        assert_eq!(u.inv_bezel_width_px, 1.0 / 1e-4);
        assert_eq!(u.lens_max_px, 0.5 * 0.03);
    }

    #[test]
    fn a_rounding_power_below_one_is_raised_to_one() {
        let preset = GlassPreset {
            rounding_power: 0.5,
            ..GlassPreset::clear(true)
        };
        let u = glass_uniforms(&preset, bounds(0, 0, 50, 50), 8, 66, 66);
        assert_eq!((u.rounding_power, u.inv_rounding_power), (1.0, 1.0));
    }

    #[test]
    fn keep_backdrop_alpha_reaches_the_uniform() {
        let preset = GlassPreset::clear(true);
        let off = glass_uniforms(&preset, bounds(0, 0, 50, 50), 8, 66, 66);
        assert_eq!(off.keep_backdrop_alpha, 0.0);
        let on = glass_uniforms(
            &preset.with_keep_backdrop_alpha(true),
            bounds(0, 0, 50, 50),
            8,
            66,
            66,
        );
        assert_eq!(on.keep_backdrop_alpha, 1.0);
        // Nothing else moves.
        assert_eq!(
            bytemuck::bytes_of(&GlassUniforms {
                keep_backdrop_alpha: 0.0,
                ..on
            }),
            bytemuck::bytes_of(&off)
        );
    }

    #[test]
    fn colors_and_material_values_pass_through() {
        let preset = GlassPreset::modal_scrim(true);
        let u = glass_uniforms(&preset, bounds(0, 0, 50, 50), 8, 66, 66);
        assert_eq!(
            [u.tint_color_r, u.tint_color_g, u.tint_color_b, u.tint_alpha],
            [
                preset.tint_color[0],
                preset.tint_color[1],
                preset.tint_color[2],
                preset.tint_alpha
            ]
        );
        assert_eq!(u.refraction_strength, preset.refraction_strength);
        assert_eq!(u.chromatic_aberration, preset.chromatic_aberration);
        assert_eq!(u.corner_radius, preset.corner_radius);
    }
}
