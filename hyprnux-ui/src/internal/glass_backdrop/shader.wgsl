// Backdrop-sampling liquid glass — WGSL port of hyprglass's thick-glass
// refraction model (the hyprglass Hyprland plugin's src/Shaders.hpp),
// adapted to sample a snapshot copied out of the app's OWN frame (already
// drawn beneath this widget this frame — see primitive.rs) instead of the
// compositor's desktop framebuffer. Two render pipelines share this module:
//   - fs_blur: 1-D gaussian blur pass (ping-ponged H then V) on the snapshot.
//   - fs_glass: SDF edge refraction + chromatic aberration + fresnel +
//     specular + bevel + tone mapping, composited over the app's own frame.
//     With `keep_backdrop_alpha` it reads the (premultiplied) frame's alpha
//     and writes a premultiplied colour at that alpha, added after
//     fs_glass_erase has cleared what the glass covers (pipeline.rs,
//     KEEP_ALPHA_DRAWS): a translucent window stays so.

// ============================================================================
// Shared fullscreen-quad vertex stage
// ============================================================================

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    var positions = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
    );
    var uvs = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 0.0),
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(1.0, 0.0),
    );

    var out: VertexOutput;
    out.position = vec4<f32>(positions[vertex_index], 0.0, 1.0);
    out.uv = uvs[vertex_index];
    return out;
}

// ============================================================================
// Blur pass — port of hyprglass's gaussianblur.frag
// ============================================================================

struct BlurUniforms {
    dir_x: f32,
    dir_y: f32,
    radius: f32,
    _pad: f32,
}

@group(0) @binding(0) var<uniform> blur_u: BlurUniforms;
@group(0) @binding(1) var blur_tex: texture_2d<f32>;
@group(0) @binding(2) var blur_sampler: sampler;

@fragment
fn fs_blur(in: VertexOutput) -> @location(0) vec4<f32> {
    let direction = vec2<f32>(blur_u.dir_x, blur_u.dir_y);
    let sigma = max(blur_u.radius / 3.0, 0.001);
    let inv_sigma2 = -0.5 / (sigma * sigma);
    let samples = min(i32(ceil(blur_u.radius)), 8);

    var result = clamp(textureSample(blur_tex, blur_sampler, in.uv), vec4<f32>(0.0), vec4<f32>(1.0));
    var total_weight = 1.0;

    var i = 1;
    loop {
        if i > samples { break; }
        let x1 = f32(i);
        let x2 = f32(i + 1);
        let w1 = exp(x1 * x1 * inv_sigma2);
        var w2 = 0.0;
        if i + 1 <= samples { w2 = exp(x2 * x2 * inv_sigma2); }
        let w_sum = w1 + w2;
        if w_sum >= 0.0001 {
            let offset = (x1 * w1 + x2 * w2) / w_sum;
            result += clamp(textureSample(blur_tex, blur_sampler, in.uv + direction * offset), vec4<f32>(0.0), vec4<f32>(1.0)) * w_sum;
            result += clamp(textureSample(blur_tex, blur_sampler, in.uv - direction * offset), vec4<f32>(0.0), vec4<f32>(1.0)) * w_sum;
            total_weight += 2.0 * w_sum;
        }
        i += 2;
    }

    return result / total_weight;
}

// ============================================================================
// Glass composite pass — port of hyprglass's liquidglass.frag
// ============================================================================

struct GlassUniforms {
    bounds_x: f32,
    bounds_y: f32,
    full_w: f32,
    full_h: f32,
    corner_radius: f32,
    rounding_power: f32,
    inv_rounding_power: f32,
    edge_thickness: f32,

    inv_bezel_width_px: f32,
    uv_pad_x: f32,
    uv_pad_y: f32,
    refraction_strength: f32,

    refraction_flow: f32,
    refraction_spread: f32,
    chromatic_aberration: f32,
    lens_distortion: f32,

    lens_max_px: f32,
    fresnel_strength: f32,
    fresnel_tint: f32,
    fresnel_color_r: f32,

    fresnel_color_g: f32,
    fresnel_color_b: f32,
    fresnel_color_alpha: f32,
    specular_strength: f32,

    specular_angle: f32,
    bevel_strength: f32,
    bevel_size_px: f32,
    bevel_tint: f32,

    bevel_color_r: f32,
    bevel_color_g: f32,
    bevel_color_b: f32,
    bevel_color_alpha: f32,

    bevel_angle: f32,
    bevel_shadow: f32,
    glass_opacity: f32,
    tint_color_r: f32,

    tint_color_g: f32,
    tint_color_b: f32,
    tint_alpha: f32,
    brightness: f32,

    contrast: f32,
    saturation: f32,
    vibrancy: f32,
    vibrancy_darkness: f32,

    adaptive_dim: f32,
    adaptive_boost: f32,
    keep_backdrop_alpha: f32,
    _pad1: f32,
}

@group(0) @binding(0) var<uniform> u: GlassUniforms;
@group(0) @binding(1) var backdrop_tex: texture_2d<f32>;
@group(0) @binding(2) var backdrop_sampler: sampler;

fn to_tex_uv(box_uv: vec2<f32>) -> vec2<f32> {
    let pad = vec2<f32>(u.uv_pad_x, u.uv_pad_y);
    return box_uv * (vec2<f32>(1.0) - 2.0 * pad) + pad;
}

fn sample_backdrop(box_uv: vec2<f32>) -> vec4<f32> {
    let tuv = clamp(to_tex_uv(box_uv), vec2<f32>(0.001), vec2<f32>(0.999));
    return textureSample(backdrop_tex, backdrop_sampler, tuv);
}

// The frame is premultiplied: its straight colour, black where nothing was drawn.
fn unpremultiply(s: vec4<f32>) -> vec3<f32> {
    if s.a > 0.0001 { return clamp(s.rgb / s.a, vec3<f32>(0.0), vec3<f32>(1.0)); }
    return vec3<f32>(0.0);
}

fn lp_norm(v: vec2<f32>, p: f32, inv_p: f32) -> f32 {
    if p == 2.0 { return length(v); }
    return pow(pow(abs(v.x), p) + pow(abs(v.y), p), inv_p);
}

fn full_size() -> vec2<f32> {
    return vec2<f32>(u.full_w, u.full_h);
}

fn rounded_box_sdf(uv: vec2<f32>, r: f32) -> f32 {
    let size = full_size();
    let p = (uv - 0.5) * size;
    let half_size = size * 0.5;
    let clamped_r = min(r, min(half_size.x, half_size.y));
    let q = abs(p) - half_size + clamped_r;
    return min(max(q.x, q.y), 0.0) + lp_norm(max(q, vec2<f32>(0.0)), u.rounding_power, u.inv_rounding_power) - clamped_r;
}

fn corner_sdf(uv: vec2<f32>) -> f32 {
    return rounded_box_sdf(uv, u.corner_radius);
}

fn refraction_dir(uv: vec2<f32>) -> vec2<f32> {
    let to_center_px = (vec2<f32>(0.5) - uv) * full_size();
    let len = length(to_center_px);
    if len > 0.1 { return to_center_px / len; }
    return vec2<f32>(0.0);
}

// Smooth edge-following field: points into the box, hugging each edge's
// normal away from the corners (hyprglass `edgeDir`).
fn edge_dir(pos_px: vec2<f32>) -> vec2<f32> {
    let half_size = full_size() * 0.5;
    let n = abs(pos_px) / half_size;
    let g = sign(pos_px) * pow(n, vec2<f32>(7.0)) / half_size;
    let len = length(g);
    if len > 0.0 { return -g / len; }
    return vec2<f32>(0.0);
}

fn light_dir(angle_deg: f32) -> vec2<f32> {
    let a = radians(angle_deg);
    return vec2<f32>(sin(a), -cos(a));
}

fn sdf_outward_normal(uv: vec2<f32>) -> vec2<f32> {
    let h = vec2<f32>(1.0) / full_size();
    let grad = vec2<f32>(
        corner_sdf(uv + vec2<f32>(h.x, 0.0)) - corner_sdf(uv - vec2<f32>(h.x, 0.0)),
        corner_sdf(uv + vec2<f32>(0.0, h.y)) - corner_sdf(uv - vec2<f32>(0.0, h.y)),
    );
    let len = length(grad);
    if len > 0.0 { return grad / len; }
    return vec2<f32>(0.0, -1.0);
}

@fragment
fn fs_glass(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = (in.position.xy - vec2<f32>(u.bounds_x, u.bounds_y)) / full_size();
    let sdf = corner_sdf(uv);

    if sdf > 0.0 { discard; }
    let corner_alpha = 1.0 - smoothstep(-1.5, 0.5, sdf);
    if corner_alpha < 0.001 { discard; }

    // ---- Edge proximity + refraction direction ----
    let edge_proximity = exp(sdf * u.inv_bezel_width_px);
    let inward_dir = refraction_dir(uv);
    let pos_px = (uv - 0.5) * full_size();

    // ---- Edge refraction (rim-only windowing via refraction_spread) ----
    let refraction_px = u.refraction_strength * 50.0;
    var lens_falloff = edge_proximity;
    if u.refraction_spread < 0.999 {
        let bezel_width_px = u.edge_thickness * min(u.full_w, u.full_h);
        let depth = -sdf;
        let tail_window = 1.0 - smoothstep(1.5 * bezel_width_px, 3.0 * bezel_width_px, depth);
        lens_falloff = mix(edge_proximity * tail_window, edge_proximity, u.refraction_spread);
    }
    let refraction_mag = lens_falloff * refraction_px;
    var dir = inward_dir;
    if u.refraction_flow > 0.001 {
        let mixed = mix(inward_dir, edge_dir(pos_px), u.refraction_flow);
        let mixed_len = length(mixed);
        if mixed_len > 0.0001 { dir = mixed / mixed_len; }
    }
    let base_offset = dir * refraction_mag / full_size();

    // ---- Chromatic aberration ----
    let chroma_spread = u.chromatic_aberration * 0.35;
    let offset_r = base_offset * (1.0 - chroma_spread);
    let offset_g = base_offset;
    let offset_b = base_offset * (1.0 + chroma_spread);

    // ---- Center dome lens ----
    var dome_uv = vec2<f32>(0.0);
    if u.lens_distortion > 0.001 {
        let c = (uv - 0.5) * 2.0;
        let d_grad = vec2<f32>(-4.0 * c.x * (1.0 - c.y * c.y), -4.0 * c.y * (1.0 - c.x * c.x));
        let lens_fade = 1.0 - edge_proximity;
        dome_uv = d_grad * u.lens_max_px * lens_fade / full_size();
    }

    // ---- Backdrop sampling (blurred snapshot) ----
    // Keeping the backdrop's alpha, the tone mapping below works on the straight colour.
    let keep_alpha = u.keep_backdrop_alpha > 0.5;
    var color: vec3<f32>;
    var backdrop_alpha = 1.0;
    let uv_r = uv + offset_r + dome_uv;
    let uv_g = uv + offset_g + dome_uv;
    let uv_b = uv + offset_b + dome_uv;
    if u.chromatic_aberration > 0.001 && edge_proximity > 0.01 {
        let s_r = sample_backdrop(uv_r);
        let s_g = sample_backdrop(uv_g);
        let s_b = sample_backdrop(uv_b);
        color = vec3<f32>(s_r.r, s_g.g, s_b.b);
        if keep_alpha {
            color = vec3<f32>(unpremultiply(s_r).r, unpremultiply(s_g).g, unpremultiply(s_b).b);
            backdrop_alpha = s_g.a;
        }
    } else {
        let s_g = sample_backdrop(uv_g);
        color = s_g.rgb;
        if keep_alpha {
            color = unpremultiply(s_g);
            backdrop_alpha = s_g.a;
        }
    }

    // ---- Frosted tone mapping ----
    let blurred_lum = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
    color = mix(vec3<f32>(blurred_lum), color, u.saturation);
    let lum_curve = smoothstep(0.25, 0.55, blurred_lum);
    color *= u.brightness * (1.0 - u.adaptive_dim * lum_curve);
    color += vec3<f32>(u.adaptive_boost * (1.0 - lum_curve) * 0.5);
    color = mix(vec3<f32>(0.5), color, u.contrast);
    let current_lum = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
    let sat = max(color.r, max(color.g, color.b)) - min(color.r, min(color.g, color.b));
    let dark_factor = 1.0 - u.vibrancy_darkness * (1.0 - blurred_lum);
    color = mix(vec3<f32>(current_lum), color, 1.0 + u.vibrancy * sat * dark_factor);

    // ---- Tint overlay ----
    color = mix(color, vec3<f32>(u.tint_color_r, u.tint_color_g, u.tint_color_b), u.tint_alpha);

    // ---- Bevel ----
    if u.bevel_strength > 0.001 {
        let size_px = max(u.bevel_size_px, 1.0);
        let core = 0.25 * size_px;
        let tail = size_px;
        let ring = (1.0 - smoothstep(-core, 0.0, sdf)) * smoothstep(-tail, -core, sdf);
        let facing = clamp(dot(sdf_outward_normal(uv), light_dir(u.bevel_angle)) * 0.5 + 0.5, 0.0, 1.0);

        var bevel_light = vec3<f32>(1.0);
        if u.bevel_color_alpha > 0.001 {
            bevel_light = mix(vec3<f32>(1.0), vec3<f32>(u.bevel_color_r, u.bevel_color_g, u.bevel_color_b), u.bevel_color_alpha);
        }
        if u.bevel_tint > 0.001 {
            let max_c = max(max(color.r, color.g), color.b);
            var hue = vec3<f32>(1.0);
            if max_c > 0.001 { hue = color / max_c; }
            bevel_light = mix(bevel_light, hue, u.bevel_tint);
        }

        color = mix(color, bevel_light, ring * facing * u.bevel_strength);
        if u.bevel_shadow > 0.001 {
            color = mix(color, vec3<f32>(0.0), ring * (1.0 - facing) * u.bevel_shadow);
        }
    }

    // ---- Fresnel rim glow ----
    if u.fresnel_strength > 0.001 {
        let fresnel = edge_proximity * edge_proximity * u.fresnel_strength * 0.15;
        var fresnel_light = vec3<f32>(1.0);
        if u.fresnel_color_alpha > 0.001 {
            fresnel_light = mix(vec3<f32>(1.0), vec3<f32>(u.fresnel_color_r, u.fresnel_color_g, u.fresnel_color_b), u.fresnel_color_alpha);
        }
        if u.fresnel_tint > 0.001 {
            let max_c = max(max(color.r, color.g), color.b);
            var hue = vec3<f32>(1.0);
            if max_c > 0.001 { hue = color / max_c; }
            fresnel_light = mix(fresnel_light, hue, u.fresnel_tint);
        }
        color += fresnel_light * fresnel;
    }

    // ---- Specular highlight ----
    if u.specular_strength > 0.001 {
        var spec_t = max(1.0 - uv.y, 0.0);
        if abs(u.specular_angle) > 0.001 {
            let l = light_dir(u.specular_angle);
            spec_t = clamp(0.5 + dot(uv - 0.5, l), 0.0, 1.0);
        }
        let top_bias = pow(spec_t, 2.0);
        let spec = top_bias * edge_proximity * edge_proximity * u.specular_strength * 0.08;
        color += vec3<f32>(1.0, 0.99, 0.97) * spec;
    }

    // ---- Inner shadow (bottom rim) ----
    let bottom_bias = pow(uv.y, 2.0);
    let shadow = bottom_bias * edge_proximity * edge_proximity * 0.06;
    color *= 1.0 - shadow;

    color = clamp(color, vec3<f32>(0.0), vec3<f32>(1.0));
    let alpha = clamp(u.glass_opacity * corner_alpha, 0.0, 1.0);
    if keep_alpha {
        // Premultiplied, at the backdrop's own alpha: where the window is translucent, the
        // glass is too. Added (One, One) over the frame fs_glass_erase scaled by 1 - alpha.
        let kept = clamp(backdrop_alpha * alpha, 0.0, 1.0);
        return vec4<f32>(color * kept, kept);
    }
    return vec4<f32>(color, alpha);
}

// The coverage of the glass (glass_opacity × its antialiased corner) as alpha, with
// fs_glass's own discards: the draw before a keep-alpha fs_glass, blended (Zero,
// OneMinusSrcAlpha), clears what the glass covers so the glass replaces it.
@fragment
fn fs_glass_erase(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = (in.position.xy - vec2<f32>(u.bounds_x, u.bounds_y)) / full_size();
    let sdf = corner_sdf(uv);

    if sdf > 0.0 { discard; }
    let corner_alpha = 1.0 - smoothstep(-1.5, 0.5, sdf);
    if corner_alpha < 0.001 { discard; }

    return vec4<f32>(0.0, 0.0, 0.0, clamp(u.glass_opacity * corner_alpha, 0.0, 1.0));
}
