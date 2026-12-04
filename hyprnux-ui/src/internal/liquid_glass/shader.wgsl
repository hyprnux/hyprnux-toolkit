// Liquid Glass Fragment Shader — WGSL port of hyprglass's thick-glass refraction model
//
// The surface is modeled as a thick convex glass slab:
//   - Center: flat surface → clean frosted blur, no distortion
//   - Edges: curved surface → refraction pulls in content from beyond
//     the boundary, creating natural color bleeding
//
// Rendering layers:
// 1. Edge refraction via smooth outward direction + exponential proximity
// 2. Chromatic aberration (per-channel refraction scale)
// 3. Center dome lens magnification
// 4. Frosted tint (saturation, brightness + adaptive dim, adaptive boost, contrast, vibrancy)
// 5. Color tint overlay
// 6. Fresnel rim glow
// 7. Specular highlight (top-biased, optionally cursor-reactive)
// 8. Inner shadow (bottom rim)

struct Uniforms {
    // vec4 aligned fields
    full_size: vec2<f32>,          // widget size in pixels
    corner_radius: f32,
    edge_thickness: f32,

    refraction_strength: f32,
    chromatic_aberration: f32,
    fresnel_strength: f32,
    specular_strength: f32,

    glass_opacity: f32,
    lens_distortion: f32,
    brightness: f32,
    contrast: f32,

    saturation: f32,
    vibrancy: f32,
    vibrancy_darkness: f32,
    adaptive_dim: f32,

    tint_color: vec3<f32>,
    tint_alpha: f32,

    rounding_power: f32,
    adaptive_boost: f32,
    cursor_reactive: f32,        // 0.0 or 1.0
    cursor_x: f32,               // normalized 0..1 within widget

    cursor_y: f32,               // normalized 0..1 within widget
    bounds_x: f32,               // widget origin x in pixels
    bounds_y: f32,               // widget origin y in pixels
    viewport_width: f32,         // full render target width in pixels

    viewport_height: f32,        // full render target height in pixels
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
}

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var background_texture: texture_2d<f32>;
@group(0) @binding(2) var background_sampler: sampler;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

// Fullscreen quad vertex shader
@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    // Two-triangle fullscreen quad
    var positions = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0, -1.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>( 1.0, -1.0),
        vec2<f32>( 1.0,  1.0),
    );
    var uvs = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0),
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(1.0, 0.0),
    );

    var out: VertexOutput;
    out.position = vec4<f32>(positions[vertex_index], 0.0, 1.0);
    out.uv = uvs[vertex_index];
    return out;
}

// ============================================================================
// TEXTURE SAMPLING
// ============================================================================

fn sample_background(wuv: vec2<f32>) -> vec4<f32> {
    return textureSample(background_texture, background_sampler, clamp(wuv, vec2<f32>(0.001), vec2<f32>(0.999)));
}

// ============================================================================
// SDF
// ============================================================================

fn lp_norm(v: vec2<f32>, p: f32) -> f32 {
    return pow(pow(abs(v.x), p) + pow(abs(v.y), p), 1.0 / p);
}

fn rounded_box_sdf(uv: vec2<f32>, r: f32) -> f32 {
    let p = (uv - 0.5) * u.full_size;
    let half_size = u.full_size * 0.5;
    let clamped_r = min(r, min(half_size.x, half_size.y));
    let q = abs(p) - half_size + clamped_r;
    return min(max(q.x, q.y), 0.0) + lp_norm(max(q, vec2<f32>(0.0)), u.rounding_power) - clamped_r;
}

fn corner_sdf(uv: vec2<f32>) -> f32 {
    return rounded_box_sdf(uv, u.corner_radius);
}

// ============================================================================
// REFRACTION DIRECTION
// Pixel-space direction toward center — perfectly smooth everywhere,
// no SDF gradient needed. On straight edges the perpendicular pixel distance
// dominates, giving approximately edge-normal direction. At corners it
// naturally follows the diagonal.
// ============================================================================

fn refraction_dir(uv: vec2<f32>) -> vec2<f32> {
    let to_center_px = (vec2<f32>(0.5) - uv) * u.full_size;
    let len = length(to_center_px);
    if len > 0.1 {
        return to_center_px / len;
    }
    return vec2<f32>(0.0);
}

// ============================================================================
// MAIN — Thick-glass refraction model
// ============================================================================

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = (in.position.xy - vec2<f32>(u.bounds_x, u.bounds_y)) / u.full_size;
    let corner_sdf_val = corner_sdf(uv);

    if corner_sdf_val > 0.0 {
        discard;
    }

    let corner_alpha = 1.0 - smoothstep(-1.5, 0.5, corner_sdf_val);
    if corner_alpha < 0.001 {
        discard;
    }

    let min_dim = min(u.full_size.x, u.full_size.y);
    let bezel_width_px = u.edge_thickness * min_dim;

    // ---- Edge proximity + direction ----
    // 1.0 at boundary, exponential decay inward
    let edge_proximity = exp(corner_sdf_val / bezel_width_px);
    let inward_dir = refraction_dir(uv);

    // ---- Layer 1: Edge refraction ----
    // Offset sampling UV inward at edges — like looking through the curved
    // thick edge of a glass slab
    let refraction_px = u.refraction_strength * 50.0;
    let refraction_mag = edge_proximity * refraction_px;
    let base_offset = inward_dir * refraction_mag / u.full_size;

    // ---- Layer 2: Chromatic aberration — per-channel refraction scale ----
    // Blue refracts more than red → natural spectral fringing at edges
    let chroma_spread = u.chromatic_aberration * 0.35;
    let offset_r = base_offset * (1.0 - chroma_spread);
    let offset_g = base_offset;
    let offset_b = base_offset * (1.0 + chroma_spread);

    // ---- Layer 3: Center dome lens (subtle magnification in the flat interior) ----
    // Fades near edges so it doesn't interfere with edge refraction
    var dome_uv = vec2<f32>(0.0);
    if u.lens_distortion > 0.001 {
        let c = (uv - 0.5) * 2.0;
        let d_grad = vec2<f32>(
            -4.0 * c.x * (1.0 - c.y * c.y),
            -4.0 * c.y * (1.0 - c.x * c.x),
        );
        let lens_max_px = u.lens_distortion * min_dim * 0.006;
        let lens_fade = 1.0 - edge_proximity;
        dome_uv = d_grad * lens_max_px * lens_fade / u.full_size;
    }

    // ---- Background sampling ----
    var color: vec3<f32>;
    let uv_r = uv + offset_r + dome_uv;
    let uv_g = uv + offset_g + dome_uv;
    let uv_b = uv + offset_b + dome_uv;

    if u.chromatic_aberration > 0.001 && edge_proximity > 0.01 {
        color = vec3<f32>(
            sample_background(uv_r).r,
            sample_background(uv_g).g,
            sample_background(uv_b).b,
        );
    } else {
        color = sample_background(uv_g).rgb;
    }

    // ---- Layer 4: Frosted tint (per-theme tone mapping) ----
    let blurred_lum = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));

    // Desaturation
    color = mix(vec3<f32>(blurred_lum), color, u.saturation);

    // Tight smoothstep maps blur-compressed luminance (~0.3-0.7) to full adaptive range
    let lum_curve = smoothstep(0.25, 0.55, blurred_lum);

    // Dim: multiplicative — effective at darkening bright areas
    color *= u.brightness * (1.0 - u.adaptive_dim * lum_curve);

    // Boost: additive lift — multiplicative can't brighten near-black content
    color += vec3<f32>(u.adaptive_boost * (1.0 - lum_curve) * 0.5);

    // Contrast (pivot around midpoint)
    color = mix(vec3<f32>(0.5), color, u.contrast);

    // Vibrancy (selective saturation boost scaled by existing saturation)
    let current_lum = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
    let sat = max(color.r, max(color.g, color.b)) - min(color.r, min(color.g, color.b));
    let dark_factor = 1.0 - u.vibrancy_darkness * (1.0 - blurred_lum);
    color = mix(vec3<f32>(current_lum), color, 1.0 + u.vibrancy * sat * dark_factor);

    // ---- Layer 5: Color tint overlay ----
    color = mix(color, u.tint_color, u.tint_alpha);

    // ---- Layer 6: Fresnel rim glow (edge zone) ----
    if u.fresnel_strength > 0.001 {
        let fresnel = edge_proximity * edge_proximity * u.fresnel_strength * 0.15;
        color += vec3<f32>(1.0) * fresnel;
    }

    // ---- Layer 7: Specular highlight ----
    if u.specular_strength > 0.001 {
        if u.cursor_reactive > 0.5 {
            // Cursor-reactive: Gaussian spot centered on cursor position
            let spec_dist = length((uv - vec2<f32>(u.cursor_x, u.cursor_y)) * vec2<f32>(1.0, u.full_size.y / u.full_size.x));
            let spec = exp(-spec_dist * spec_dist * 8.0) * u.specular_strength * 0.08;
            color += vec3<f32>(1.0, 0.99, 0.97) * spec;
        } else {
            // Original top-biased specular (edge zone only)
            let top_bias = pow(max(1.0 - uv.y, 0.0), 2.0);
            let spec = top_bias * edge_proximity * edge_proximity * u.specular_strength * 0.08;
            color += vec3<f32>(1.0, 0.99, 0.97) * spec;
        }
    }

    // ---- Layer 8: Inner shadow (bottom rim) ----
    {
        let bottom_bias = pow(uv.y, 2.0);
        let shadow = bottom_bias * edge_proximity * edge_proximity * 0.06;
        color *= 1.0 - shadow;
    }

    return vec4<f32>(color, u.glass_opacity * corner_alpha);
}
