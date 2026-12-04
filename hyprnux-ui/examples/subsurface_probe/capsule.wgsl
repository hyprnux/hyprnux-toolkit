// Capsule "glass item" content shader for `examples/subsurface_probe`.
//
// Draws, in a single fragment pass over the item's own `wgpu::Surface`:
// a rounded-rect (capsule, when radius == height/2) fill + 1px border, and
// three icon glyphs (filled circle, square outline, filled triangle) —
// the same shapes the C reference client draws with cairo. Every layer is
// composited internally as straight (non-premultiplied) alpha — alpha
// exactly 0 everywhere outside the capsule — and only premultiplied at the
// very end, conditionally, to match whichever composite alpha mode the
// item's `wgpu::Surface` actually negotiated (`u.flags.x`, set from
// `Item::premultiply_output()`; see `internal::subsurface::item`). Skipping
// that final step when the surface is `PreMultiplied` is what silently
// turns a translucent capsule into a flat, fully opaque one — see
// `Item::create`'s alpha-mode comment for the exact compositing math.
//
// All distances are in physical pixels of the item's own texture — sized
// `logical_size * scale_factor` by `ItemGeometry`/`wp_viewport`, so a
// distance of `1.0` here is one physical pixel at any scale factor.

struct Uniforms {
    // Item texture size, physical px.
    size_px: vec2<f32>,
    radius_px: f32,
    border_width_px: f32,
    // Straight RGBA; alpha is the theme's capsule fill alpha
    // (0.07 dark / 0.25 light).
    fill_color: vec4<f32>,
    // Straight RGBA, white at alpha 0.28 in both themes.
    border_color: vec4<f32>,
    // Straight RGBA, the theme's foreground color.
    icon_color: vec4<f32>,
    // x/y/z: the three icons' center x offsets from the capsule's own
    // center, physical px. w: shared icon radius, physical px.
    icon_layout: vec4<f32>,
    // x: 1.0 if the item's negotiated composite alpha mode is
    // `PreMultiplied` (see `hyprnux_ui::Item::premultiply_output`), 0.0
    // otherwise. yzw: unused, only here to keep this struct's size a
    // multiple of 16 bytes (WGSL's std140-equivalent uniform layout rounds
    // a struct's size up to its largest member's alignment — a lone
    // trailing `f32` after four `vec4`s would need padding the host-side
    // `Uniforms` struct doesn't otherwise reserve).
    flags: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> u: Uniforms;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
};

// A fullscreen (well, full-item) quad via two triangles from
// `vertex_index` alone — no vertex buffer needed, same trick
// `iced_wgpu`'s own blit shader uses (see `vendor/iced_wgpu-0.14.0/PATCH.md`).
@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    var positions = array<vec2<f32>, 4>(
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(1.0, -1.0),
    );

    var out: VertexOutput;
    out.position = vec4<f32>(positions[vertex_index], 0.0, 1.0);
    return out;
}

// Signed distance to a rounded box of half-extents `half_size` and corner
// radius `r`, centered at the origin (Inigo Quilez's standard formula).
// With `r == half_size.y`, this is exactly a capsule.
fn sd_rounded_box(p: vec2<f32>, half_size: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - half_size + vec2<f32>(r, r);
    return length(max(q, vec2<f32>(0.0, 0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// Signed distance to an equilateral triangle of "radius" `r` (center to
// flat side), pointing up (Inigo Quilez's standard formula).
fn sd_triangle(p_in: vec2<f32>, r: f32) -> f32 {
    let k = sqrt(3.0);
    var p = p_in;
    p.x = abs(p.x) - r;
    p.y = p.y + r / k;
    if p.x + k * p.y > 0.0 {
        p = vec2<f32>(p.x - k * p.y, -k * p.x - p.y) * 0.5;
    }
    p.x -= clamp(p.x, -2.0 * r, 0.0);
    return -length(p) * sign(p.y);
}

// Analytic-derivative antialiased coverage for a signed distance `d`
// (negative inside the shape): a ~1px-wide falloff centered on the edge.
fn coverage(d: f32) -> f32 {
    let aa = max(fwidth(d), 1e-4);
    return clamp(0.5 - d / aa, 0.0, 1.0);
}

// Straight-alpha "src over dst" compositing.
fn over(src_rgb: vec3<f32>, src_a: f32, dst_rgb: vec3<f32>, dst_a: f32) -> vec4<f32> {
    let out_a = src_a + dst_a * (1.0 - src_a);
    var out_rgb = vec3<f32>(0.0, 0.0, 0.0);
    if out_a > 0.0 {
        out_rgb = (src_rgb * src_a + dst_rgb * dst_a * (1.0 - src_a)) / out_a;
    }
    return vec4<f32>(out_rgb, out_a);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let p = in.position.xy - u.size_px * 0.5;
    // Half-extents inset by half a pixel each side, matching the C
    // reference's `path_rounded_rect(0.5, 0.5, w - 1.0, h - 1.0, ...)` so
    // the 1px border sits fully inside the item's own bounds.
    let half_size = u.size_px * 0.5 - vec2<f32>(0.5, 0.5);
    let radius = u.radius_px - 0.5;

    let d = sd_rounded_box(p, half_size, radius);
    let capsule_cov = coverage(d);

    // Outside the capsule this must be *exactly* 0 alpha — multiplying
    // every layer below by `capsule_cov` (itself 0 there) guarantees it
    // regardless of how far an icon's own falloff might otherwise reach.
    var color = vec4<f32>(u.fill_color.rgb, u.fill_color.a) * capsule_cov;

    let border_d = abs(d) - u.border_width_px * 0.5;
    let border_cov = coverage(border_d) * capsule_cov;
    color = over(u.border_color.rgb, u.border_color.a * border_cov, color.rgb, color.a);

    let icon_radius = u.icon_layout.w;

    // Icon 1: filled circle.
    let center0 = vec2<f32>(u.icon_layout.x, 0.0);
    let d0 = length(p - center0) - icon_radius;
    let cov0 = coverage(d0) * capsule_cov;
    color = over(u.icon_color.rgb, u.icon_color.a * cov0, color.rgb, color.a);

    // Icon 2: square outline.
    let center1 = vec2<f32>(u.icon_layout.y, 0.0);
    let box_d = sd_rounded_box(p - center1, vec2<f32>(icon_radius, icon_radius), 0.0);
    let ring_d = abs(box_d) - 1.0;
    let cov1 = coverage(ring_d) * capsule_cov;
    color = over(u.icon_color.rgb, u.icon_color.a * cov1, color.rgb, color.a);

    // Icon 3: filled triangle.
    let center2 = vec2<f32>(u.icon_layout.z, 0.0);
    let tri_d = sd_triangle(p - center2, icon_radius * 1.15);
    let cov2 = coverage(tri_d) * capsule_cov;
    color = over(u.icon_color.rgb, u.icon_color.a * cov2, color.rgb, color.a);

    // Premultiply only if the negotiated surface actually needs it —
    // see this file's header comment and `Item::premultiply_output`.
    if u.flags.x > 0.5 {
        return vec4<f32>(color.rgb * color.a, color.a);
    }
    return color;
}
