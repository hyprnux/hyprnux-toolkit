# hyprnux patch — backdrop sampling for custom `shader::Primitive`s

Vendored from crates.io `iced_wgpu 0.14.0` (unmodified otherwise) via
`[patch.crates-io]` in `hyprnux-ui/Cargo.toml`. Purpose: let a custom
`iced_widget::shader::Primitive` sample the pixels already painted beneath its
own bounds in the *same frame* — CSS `backdrop-filter` semantics — with no
screen capture. See `hyprnux-ui/src/internal/glass_backdrop/` for the
consumer.

## Rejected alternative: swapchain `COPY_SRC` (not portable)

The obvious minimal patch would be: add `COPY_SRC` to the swapchain
surface's usage flags (`configure_surface`), thread the real `wgpu::Texture`
behind the frame view down to `Primitive::render`, and have a primitive
`copy_texture_to_texture` straight out of the swapchain image. It compiles
and *looks* like the smallest possible patch — but it hard-panics on this
machine's actual GPU/driver:

```
wgpu error: Validation Error
Caused by:
  In Surface::configure
    Requested usage TextureUses(COPY_SRC | COLOR_TARGET) is not in the list
    of supported usages: TextureUses(COLOR_TARGET)
```

Swapchain images are not guaranteed to support arbitrary usage flags —
`COLOR_TARGET`-only is common (DRM/wlroots buffer-sharing constraints, at
least on this Vulkan/Wayland setup). This is the portability trap that
argues for an intermediate texture, and real hardware confirms it rather
than only in theory.

## Actual patch — offscreen scene texture + blit

`Renderer::present` renders the whole frame into an app-owned offscreen
texture (`scene_target`, freely declares `COPY_SRC` because *we* create it),
then copies that onto the real swapchain view with one ordinary
textured-quad draw (`blit`, using only `RENDER_ATTACHMENT`, which every
backend already grants for a presentable surface). A custom primitive's
`render()` gets a `&wgpu::Texture` pointing at `scene_target`, which it *can*
safely `copy_texture_to_texture` from.

Diff, three files:

1. `src/window/compositor.rs`
   - `configure_surface`: reverted to stock (`RENDER_ATTACHMENT` only) — see
     comment there explaining why, with the exact validation error as
     evidence.
   - `present()` (free fn): unchanged signature; comment explains the scene
     texture lives inside `Renderer::present`.

2. `src/primitive.rs`
   - `Primitive::render` gains a `_target_texture: &wgpu::Texture` parameter
     (the `scene_target`, or — for `Renderer::screenshot`, which doesn't go
     through `present`/blit — that call's own already-`COPY_SRC`-capable
     offscreen texture). Threaded through `Stored::render`/`BlackBox::render`.
     `_target` (the `TextureView`) is unchanged, still the render-pass color
     attachment; the new parameter is copy-source only, since
     `wgpu::TextureView` has no public accessor back to its parent `Texture`
     (confirmed: wgpu 27's `TextureView` *does* hold one internally —
     `pub(crate) texture: Texture` — just not exposed).

3. `src/lib.rs`
   - `Renderer` gains `scene_target: Option<SceneTarget>` and
     `blit: Option<Blit>` (lazily created/resized), plus `ensure_scene_target`
     and `blit_scene_to_frame` and a ~20-line inline WGSL blit shader
     (fullscreen triangle, single texture sample, no blending — the scene
     is already fully composited).
   - `Renderer::draw`, `render` each gain a `target_texture: &wgpu::Texture`
     parameter, threaded through to the one real call site of
     `instance.primitive.render(...)` inside `render()`.
   - `Renderer::present`: ensures `scene_target` matches the viewport
     size, calls the (otherwise unchanged) `draw()` targeting the scene
     instead of the swapchain view, then `blit_scene_to_frame` before
     submitting. Its own public signature is unchanged.
   - `screenshot()`'s `self.draw(...)` call site updated to also pass its
     own already-`COPY_SRC`-capable offscreen texture (no scene/blit
     involved there — it already renders into a texture with the right
     usage flags).

~150 lines changed/added, entirely inside `iced_wgpu`; no other iced crate
(`iced_core`, `iced_widget`, `iced_graphics`, `iced_renderer`) needed
touching. Cost: one extra full-frame-sized offscreen texture + one extra
fullscreen textured-quad draw per presented frame, always-on (not just when
a glass widget is on screen).

## Why this is the minimal mechanism

Confirmed by reading `iced_wgpu-0.14.0/src/lib.rs::render`: every `Layer` in
`self.layers.iter()` draws its quads, triangles, primitives, images and text
into the *same* target view in one continuous sequence (`wgpu::LoadOp::Load`
after the first layer) — nothing is double-buffered or composited later.
Primitives specifically get a fresh `encoder.begin_render_pass` targeting
that same view when they can't draw inline (`Primitive::draw` returning
`false`), which means the pixels beneath a primitive's bounds are already
final by the time its `render()` runs, *if* that content is in an earlier
`Layer`. `iced_widget::stack!` documents exactly that guarantee: "Every
consecutive Element will be rendered on top; on its own layer" — so stacking
`[background_content, glass_widget]` puts all of the background's
quads/triangles/images/**text** (text draws last within a layer, so without
this a same-layer background's text would incorrectly land *above* an
in-layer glass primitive) fully into the target before the glass layer
starts.

## Downstream implication (one crate per folder)

`[patch.crates-io]` is scoped to the Cargo workspace root that declares it.
This repository has **no single root workspace**: each top-level folder
(`hyprnux-ui`, `hyprnux-appearance`, `hyprnux-palette`, …) and
`tools/design-tokens` is its own workspace root with its own `Cargo.lock`.
Inside this repository, `tools/design-tokens` is the other crate that links
`hyprnux-ui`; it repeats the identical `[patch.crates-io]` block, pointing at
this same vendored copy (`path = "../../hyprnux-ui/vendor/iced_wgpu-0.14.0"`).
An application outside this repository that uses the backdrop-glass widgets
(the Hyprnux apps built on `hyprnux-ui`: `hyprnux-settings`, the store,
`hyprnux-assistant`, `hyprnux-droplet`'s GUI) adds the same block to its own
`Cargo.toml`, with the path from that crate to this vendored copy — Cargo
does not propagate a patch through a path/registry dependency on
`hyprnux-ui`. Every crate points at this one copy (not independent copies
that drift); keeping them all on the exact same vendored revision is the
maintenance cost.

## Engine GPU-context accessors

`hyprnux_ui::internal::subsurface` (compositor "item" glass — real
`ext-background-effect-v1` liquid glass behind a `wl_subsurface`, see that
module's doc) needs to create its own `wgpu::Surface`s and `Renderer`s that
share the **same** wgpu instance/adapter/device the host window's own
`iced_wgpu` compositor already uses. Two independent wgpu contexts in one
process would work, but mixing surfaces from different `wgpu::Instance`s
that are meant to share a `Device` is not a supported pattern, and a second
adapter/device pair on the same GPU is wasteful for what is otherwise just
"a few more small surfaces."

Upstream `Engine` keeps only `device`/`queue` (`pub(crate)`, no accessors)
— everything a *widget* (application-side code, outside this crate) can
reach is `Renderer`, and upstream `Renderer` has no way to hand back its
`Engine` at all. Two small, additive changes:

1. `engine.rs`: `Engine` gains `instance: wgpu::Instance` and
   `adapter: wgpu::Adapter` fields (both already owned locally by
   `Compositor::request`/the headless `Renderer::headless` path — passed
   in, not newly created), plus public accessors `instance()`, `adapter()`,
   `device()`, `queue()`, `texture_format()`. All four wgpu types here are
   cheap `Arc`-backed handles; storing them on `Engine` (already `Clone`,
   already cloned once per `Renderer` — see `Compositor::create_renderer`)
   adds no meaningful cost.
2. `lib.rs`: `Renderer` gains `pub fn engine(&self) -> Engine` (a clone —
   mirrors `create_renderer`'s own `self.engine.clone()`).

Together these let application code that only ever sees an `&mut Renderer`
(a widget's `draw()`) reach the exact instance/adapter/device its ambient
frame is already rendering with, and build a second `Renderer` (via
`Renderer::new(engine.clone(), ...)`, already public) that shares every
pipeline and the glyph atlas with the main one — see
`hyprnux_ui::internal::subsurface::registry` for the consumer.

## Item presenter hook

A compositor item's own `wl_subsurface.commit()` (issued by presenting its
private `wgpu::Surface`) must be marshalled onto the shared Wayland
connection *before* the host window's own `frame.present()` call is —
sync-mode subsurface state only promotes atomically on the parent's next
commit, so presenting the item any later than "this frame, before the
parent commits" costs a visible frame of lag every frame, forever. The
exact, cheapest injection point is inside this crate's own already-patched
`Renderer::present` (`lib.rs`), strictly before `window::compositor::present`'s
(unchanged) `on_pre_present()`/`frame.present()` — no `iced_winit` patch
needed (that crate's own `on_pre_present` closure is hardcoded, not exposed
to application code).

`Renderer` gains one new field:

```rust
item_presenter: Option<Arc<dyn Fn(&Engine, f32) + Send + Sync>>,
```

— `None` on every `Renderer` that never draws a glass item. `present()`
calls it, if set, right after `staging_belt.recall()` and before returning
the submission index (i.e. after this renderer's own commands are
submitted, before the caller's `frame.present()` runs), passing this call's
own `viewport.scale_factor()` alongside the engine — see "Item scale fix"
below for why the scale factor is passed. Two accessors:
`has_item_presenter()` (so a caller installs at most once — reinstalling
every frame would mean reallocating the `Arc` for no benefit) and
`set_item_presenter(...)`.

The glass-item widget (`hyprnux_ui::components::glass_item`) installs this
the first time it draws against a given `Renderer`, with a closure that
calls into `internal::subsurface::registry`'s `present_all(&Engine, f32)`.
Since `draw()` is only ever invoked by `iced_runtime::UserInterface::draw`
against the *real* per-window `Renderer` — an item's own `Renderer` is
driven manually by the registry and never passed through
`UserInterface::draw` — there is no recursion risk, and multi-window scoping
is automatic: each window's `Renderer` is a separate instance, so each gets
(at most) its own presenter installed against its own registry.

~30 lines total across both changes, entirely inside `iced_wgpu`; no other
iced crate needs touching.

## Item scene-target format fix

`Renderer::present`'s `scene_target` is built for `self.engine.format`, not
for its caller's `target_format` parameter (`frame.texture.format()`, per
`window::compositor::present`). For the host window the two are the same —
`target_format` there is always `self.engine.format` by construction (the
same negotiated format `Compositor::request` built the `Engine`'s
quad/text/triangle pipelines with). That stops holding the moment a *second*
surface, negotiated independently, renders through a `Renderer` cloned from
that same `Engine`: `internal::subsurface`'s compositor "items" each pick
their own item-surface's format (`internal::subsurface::item::Item::create`),
which need not — and, for example, with the host window on `Rgba16Float`
and an item surface on `Bgra8UnormSrgb`, does not — match the engine's
fixed pipeline format. Building `scene_target` in the mismatched
format while `Engine`'s pipelines stay fixed to their own format produces a
`wgpu` validation panic the first time any quad/text/triangle draws into it
("Render pipeline targets are incompatible with render pass"), immediately
followed by an unrecoverable second panic unwinding through the item's
still-acquired, still-unpresented `SurfaceTexture`'s own `Drop` — a panic
during a panic aborts the whole process regardless of any `catch_unwind`
further up the stack (see `hyprnux_ui::internal::subsurface::registry`'s
`present_all` for the belt-and-suspenders mitigation on that side, which does
*not* by itself fix this specific failure mode).

The rule: `scene_target` is always built for `self.engine.format` — the one
format every pipeline in `self.engine` actually targets — regardless of
which surface `present()` is ultimately blitting onto.
`blit_scene_to_frame` builds/caches its own blit pipeline keyed by the
*destination* format (`target_format`) separately from the scene's format:
sampling a `self.engine.format` scene texture into a `target_format` blit
pipeline's fragment shader is an ordinary textured-quad draw with no format
coupling between the two. Net effect: every item renders through the exact
same pipelines the host window uses, into a same-format offscreen scene, then
blits into whatever format its own swapchain actually negotiated — "render
like the main window, blit into the item's own format", rather than relying
on the host and item formats happening to coincide.

## Item color pipeline fix

Rendering through the fixed-format scene target (previous section) does not
by itself give correct color. Without the fix below, dark icons/text drawn on
a compositor item read thin and washed-out, and what should be a subtle ~5%
white tint looks like a strong opaque veil. Both symptoms are the same root
cause.

**The bug.** `self.engine`'s quad/text/triangle pipelines blend
**premultiplied** color + coverage alpha into `scene_target` — exactly what
a transparent window's own framebuffer needs so a later "blend the whole
window over the desktop" step (the compositor's, or this crate's own blit)
composites correctly.

> **Note on `GAMMA_CORRECTION` (see "Surface format modes" below).**
> `web-colors` is one of `iced`'s own *default* features (see `iced`'s
> `[features] default = [..., "web-colors", ...]`), and `hyprnux-ui`'s
> `Cargo.toml` never disables `iced`'s default features, so
> `GAMMA_CORRECTION` is `false` here — colors reach `scene_target`
> already sRGB-encoded (`Color`'s raw `r`/`g`/`b`/`a` floats, no
> `into_linear()` call), not linearized. The item-color bug this section
> describes is real and the fix (prefer a non-sRGB item destination, then
> manually encode with `BlitMode::UnpremultiplyEncodePremultiply`) applies
> whenever the *host* negotiates a floating-point surface format
> (`Rgba16Float`): a float format is never sRGB-tagged, so hardware never
> auto-decodes/encodes it regardless of what convention the stored values
> follow. "Surface format modes" is where the value of `GAMMA_CORRECTION`
> matters most: the *main window's* own swapchain format selection reads it
> directly, and upstream's pick gets the wrong kind of format as a result.

For the host window this is provably safe no matter which format its
surface negotiated:
`scene_target` is *always* built in `self.engine.format`, and — critically —
`target_format` (`window::compositor::present`'s `frame.texture.format()`)
is *always that same value* for the one surface `Engine::new` was built
against. Same format on both sides of the blit means either (a) both linear
(this repo's actual HDR panel, `Rgba16Float` — no sRGB hardware step ever
runs, nothing to get wrong) or (b) both sRGB — in which case `scene_target`
itself already holds correctly round-tripped bytes, because *real hardware
blending* into an sRGB attachment decodes-blends-encodes automatically
during the draws that filled it, and sampling (auto-decode) then storing
(auto-encode) into an identically-formatted destination is a lossless
no-op. Either way, the existing "sample and store verbatim" blit
(`BlitMode::Passthrough` below) is exactly correct for the host window, and
this patch never changes that.

A compositor **item** breaks the "always the same format" half of that
argument on purpose (see "Item scene-target format fix" above): its
`scene_target` is still built in the *host's* `engine.format`
(`Rgba16Float`, linear — items share the host's `Engine`), but it presents
through its own, independently negotiated `wgpu::Surface`
(`internal::subsurface::item::Item::create`). If that surface were sRGB
(`Bgra8UnormSrgb` on this repo's setup), sampling the linear
`scene_target` would apply no decode (it isn't sRGB-tagged), but storing into
the sRGB destination *would* auto-encode — with no matching decode to cancel
it out. The value being encoded is the **premultiplied** color
(`straight_rgb * alpha`), and sRGB's OETF is nonlinear, so
`encode(straight_rgb * alpha) != encode(straight_rgb) * alpha` for any
partial alpha. Every antialiased glyph edge, every translucent icon pixel,
every soft shadow — anything not at `alpha ∈ {0, 1}` — would come out
lighter than it should: dark icons thin out toward the glass tint, and a
small tint alpha reads as a much stronger, almost opaque wash. Exactly the
symptom above, and exactly reproducible from reading the blend math — no
guessing required.

**The fix**, two coordinated halves:

1. `internal::subsurface::item::Item::create` prefers a **non-sRGB**
   8-bit destination format (`Bgra8Unorm`/`Rgba8Unorm`) over an sRGB one,
   falling back to an sRGB-preferring order only if the WSI offers
   neither (not observed on any driver this was tested against — Vulkan/
   Wayland WSIs on Linux universally pair every sRGB swapchain format with
   its non-sRGB sibling). A non-sRGB destination never triggers *any*
   automatic hardware encode on write, which removes the "encode with no
   matching decode" half of the bug — but naively blitting linear values
   straight into a non-sRGB (UNORM) buffer would just trade one bug for a
   different one (raw linear values stored as if already gamma-encoded read
   far too *dark*), so:
2. `lib.rs` gains `BlitMode` — `Passthrough` (the plain sample-and-store
   shader, unconditionally used by the host window, keeping that path
   byte-identical) or `UnpremultiplyEncodePremultiply` (`ITEM_BLIT_SHADER`):
   samples the linear premultiplied scene color, divides out alpha to
   recover the straight linear color (`rgb / a`, guarded for `a == 0`),
   applies the sRGB OETF to *that* (`encode(rgb)`, exactly what the
   automatic hardware step would have applied to a *straight*-alpha value),
   then re-premultiplies by the original alpha before storing
   (`encode(rgb) * a`). One encode, applied to the right operand, done once.
   `Renderer` gains `item_color_fixup: bool` (`false` by default — the host
   window's renderer never touches it) and `set_item_color_fixup(bool)`;
   `blit_scene_to_frame` only actually selects
   `UnpremultiplyEncodePremultiply` when both `item_color_fixup` is set
   *and* the destination format came back non-sRGB — a renderer that opted
   in but still landed on an sRGB destination (the believed-unreachable
   fallback in step 1) keeps `Passthrough`, since layering a manual encode
   on top of the hardware's automatic one would double-encode.
   `internal::subsurface::registry::ensure_item` calls
   `set_item_color_fixup(true)` once, right after constructing each item's
   own `Renderer` — the one and only caller.

Net effect: the host window's blit is untouched in every observable way
(same shader module, same entry point, same pipeline, selected by the same
`Passthrough` branch it always takes). An item's blit does one extra,
correct encode step instead of zero-or-wrong ones, and its destination
format is UNORM rather than sRGB to make that step meaningful. ~90 lines
changed/added across `lib.rs` and `internal/subsurface/item.rs`/`registry.rs`;
no protocol, geometry, or blur-region logic touched.

## Item scale fix

The registry takes the host window's scale factor from the `Viewport` the
*host window's own renderer* is presenting this frame, not from
`internal::subsurface::attach()`. Latching a value chained from
`window::scale_factor(id)` right after `window::open`'s own `Task` resolves
would be provably too early on a fractionally-scaled output: winit/iced only
actually know a window's scale once the compositor's first `wl_surface`
configure (or, on the Wayland backend, `wp_fractional_scale_v1`'s
`preferred_scale` event) has round-tripped, which is not guaranteed to have
happened yet by the time `window::open`'s `Task` resolves — observed on
`hyprnux-settings`' own 1.6-scale output, where `attach resolved ...
scale=1` was logged every run. Every item the registry created on that
output would then be built and positioned at `scale=1.0` physical geometry
on a 1.6 output, permanently — nothing after `attach()` would revisit it,
including a later output change (unplug/replug, or the window moving
screens).

The scale comes from the one place that is guaranteed live: the `Viewport`
the *host window's own renderer* is presenting this frame, already threaded
through `Renderer::present` and forwarded one hop further, to the item
presenter hook (`item_presenter`'s `f32` parameter, "Item presenter hook"
above). `internal::subsurface::registry::Registry::present_all` — the hook's
one caller — takes that scale factor as a parameter and stores it into
`Registry::scale` at the top of every call, i.e. once per presented frame,
before anything else in that call runs. `Registry::ensure_item` (called from
`Handle::visible`, during the *next* frame's widget `draw()`) reads the
now-current value, so an output-scale change is picked up within one redraw
— the same "next drawn frame" latency every other registry state change in
this module has (see `attach()`'s own doc on why that never needs a forced
redraw: `iced_winit` already redraws every open window after any message).

`attach()` does not fetch or publish a scale factor — there is no
`window::scale_factor(id)` in its `Task` chain, and
`registry::publish_pending_window`/`PENDING_WINDOW`/`take_pending_window`
carry only a plain `(usize, usize)` handle pair. `Registry::scale` keeps its
`1.0` default for whichever frame draws the very first `glass_item` (that
frame's `ensure_item` necessarily runs before its own `present_all` has had a
chance to correct `Registry::scale` — `present_all` only runs at the *end* of
that same frame's `present()`): on a fractionally-scaled output that one
frame's item is briefly built/positioned as if `scale == 1.0`, but every
frame after — this one included, since `ensure_item` only recreates a
subsurface on an actual size change and simply repositions/leaves it
otherwise — uses the corrected value.

`ItemGeometry`/`item_geometry` multiply by whatever `scale` they are handed;
only where that number comes from matters here, and no shader or protocol
code is involved.

## Surface format modes

### The bug: every color renders lighter than its token

With upstream's format selection, `text_secondary`'s 0.24 linear-ish token
measures ~124–135/255 on screen; the default `accent_strong`, computed as
`(63, 116, 191)`, shows as `(126, 167, 209)` in dark theme — contrast checks
fail everywhere, with hyprglass disabled too (so not a compositor blur/tint
artifact; a hyprglass preset of the user's own can compound the same
direction on top of this bug, a separate effect).

### Root cause: `GAMMA_CORRECTION` is `false` here, and the format picker didn't account for what that means

`color::GAMMA_CORRECTION` (`iced_graphics::color`) is `false` on this build
— see the "Item color pipeline fix" section's note above for exactly
why (`web-colors` is one of `iced`'s own *default* features, never disabled
by `hyprnux-ui`'s `Cargo.toml`). `false` means every color reaches a shader
already sRGB-encoded (`iced_graphics::color::internal::pack`'s `web-colors`
branch: `[color.r, color.g, color.b, color.a]`, no `into_linear()`), and
`self.engine`'s quad/text/triangle pipelines blend those already-encoded
values directly — the values an app author wrote are meant to be the
*final*, displayed pixel values, the same convention a browser or any other
non-color-managed 2D UI toolkit uses.

`window::compositor::Compositor::request`'s format-negotiation block
(`GAMMA_CORRECTION ? prefer sRGB : prefer non-sRGB`) is *correct* in
principle for that convention: a non-sRGB (UNORM) surface stores exactly
the bytes it's given, with no hardware encode/decode step to double up on
values that are already final. The bug is that "prefer non-sRGB" doesn't
distinguish *which* non-sRGB format it picks — it's simply
`formats.find(|format| !format.is_srgb())`, the first match in whatever
order the WSI advertises them. On this machine (Intel, Hyprland 0.56, an
HDR panel with `cm dp3` color management, plus a plain sRGB `HEADLESS-1`),
the eDP-1 surface's advertised format list puts `Rgba16Float` — a
floating-point format — before any 8-bit UNORM one, so that's what gets
selected. `Rgba16Float` is non-sRGB by wgpu's own definition (`is_srgb()` is
about the 8-bit sRGB *transfer function* tag, which floating-point formats
never carry), so it satisfies the selection logic perfectly — but Hyprland
treats an `Rgba16Float` surface's contents as **linear light**, the
conventional meaning of an HDR-capable float framebuffer, and applies its
own linear→display encode on composite. The renderer's already-sRGB-encoded
values get encoded a **second** time → every color reads lighter than its
token, exactly the reported symptom, and exactly reproducible from the
selection code without needing a live capture.

(The proof, in "Item color pipeline fix", that the *main window's own blit*
is safe regardless of format does not depend on which way
`GAMMA_CORRECTION` resolves, only on `scene_target` and the swapchain always
sharing one format. The *default-selected* format itself does depend on
`GAMMA_CORRECTION`'s actual value.)

### The fix: an explicit 8-bit default, `HYPRNUX_SURFACE_FORMAT` to compare

The default is 8-bit, chosen after comparing the three modes side by side
on the HDR panel: `fp16` is the washed-out bug, and `10bit` renders with a
warm, brownish cast next to the bluer 8-bit window (not explained yet —
possibly a color-management difference in how the compositor treats 10-bit
buffers; to investigate). The default does not depend on the order the WSI
advertises formats in.

`window::compositor::surface_format_mode()` reads `HYPRNUX_SURFACE_FORMAT`
once, at `Compositor::request` time (a WSI format negotiation is a
startup-time operation on the surface, not something a running renderer
re-does per frame):

| Value | `SurfaceFormatMode` | Selection |
|---|---|---|
| unset, or `8bit` | `EightBit` | **Default.** First of `Bgra8Unorm`, `Rgba8Unorm`; falls back to the upstream selection (logged) if neither is offered |
| `fp16` | `Fp16` | The upstream, unmodified `GAMMA_CORRECTION`-driven pick — first non-sRGB format on this build, `Rgba16Float` on the HDR panel (washed-out colors); QA comparisons only |
| `10bit` | `TenBit` | `Rgb10a2Unorm` (wgpu has no `Bgr10a2Unorm`); falls back to `EightBit`'s order (logged), then to the upstream selection, if neither is offered |
| anything else | — | Warns, uses `EightBit` |

`Compositor::request` logs `Available formats: {...}` and
`Selected format: {...} with alpha mode: {...} (surface format mode:
{...})` — the mode name makes it possible to tell "chose `Rgba16Float`
because that's genuinely the only non-sRGB option" apart from "chose
`Rgba16Float` because the default logic doesn't discriminate float from
UNORM" in a support/QA log.

The showcase example exposes the same choice as `--surface-format
fp16|8bit|10bit` (`examples/showcase/cli.rs`'s `CliArgs::surface_format`,
set via `std::env::set_var("HYPRNUX_SURFACE_FORMAT", ...)` in `main.rs`
before `iced::daemon` runs — the same ordering `WAYLAND_APP_ID` already
needed). The showcase also installs a minimal stderr `log::Log` sink
(`main.rs`'s `StderrLogger`) at `Info` level: without *any* logger backend
installed, `RUST_LOG` configures nothing and `iced_wgpu`'s existing
`log::info!`/`log::warn!` calls go nowhere. This is QA-only,
example-scoped code; nothing in the library installs a logger.

### The item-glass blit also depends on the host's format mode

`internal::subsurface`'s compositor "items" share the host window's
`Engine`, so an item's own offscreen scene texture is always built in
`self.engine.format` — the *host's* negotiated format, which is not always
`Rgba16Float`. Each item presents through its own, independently negotiated
surface, which `internal::subsurface::item::Item::create` prefers as a
non-sRGB 8-bit format (`Bgra8Unorm`/`Rgba8Unorm`) regardless of host
format.

`blit_scene_to_frame`'s `BlitMode` selection (`lib.rs`) picks
`BlitMode::UnpremultiplyEncodePremultiply` only when `item_color_fixup` is
set, the destination is non-sRGB *and* `is_float_scene_format(format)`
holds (it matches the floating-point wgpu formats a WSI can realistically
negotiate — `R16Float`/`Rg16Float`/`Rgba16Float`/`R32Float`/`Rg32Float`/
`Rgba32Float`). The manual encode is correct only for a floating-point host:
for an 8-bit/10-bit host it would silently double-encode already-correct
values.

- **`fp16`-mode host** (`Rgba16Float`): scene
  values are premultiplied color in floating point. Item destination is a
  non-sRGB 8-bit UNORM surface. `BlitMode::UnpremultiplyEncodePremultiply`
  — the manual-encode path.
- **`8bit`-mode host** (`Bgra8Unorm`/`Rgba8Unorm`): scene values are already
  in the same non-sRGB UNORM convention the item destination expects — no
  encode needed, and the two formats typically match exactly.
  `BlitMode::Passthrough` — a plain sample-and-store, the same blit the host
  window's own present path always uses.
- **`10bit`-mode host** (`Rgb10a2Unorm`): scene values are already
  correctly-encoded, just at higher precision than the item's 8-bit
  destination. `BlitMode::Passthrough` — the sample+store's own format
  conversion (10-bit → 8-bit) is all that's needed; there is nothing to
  manually encode.

### What does not depend on the format mode

- `internal::glass_backdrop` (the in-app backdrop-filter shader/pipeline)
  takes its target format as a parameter from the actual draw call
  (`primitive.rs`/`pipeline.rs`) rather than assuming one — it hardcodes
  neither `Rgba16Float` nor any other format, so it adapts to whichever
  `HYPRNUX_SURFACE_FORMAT` mode is active.
- `internal::screencopy` (Wayland screencopy for background capture) has no
  swapchain/`engine.format` dependency at all — it copies from a compositor
  output buffer, not from this renderer's own scene target.
- Every other `color::GAMMA_CORRECTION`-conditional branch in this vendored
  copy (`image/atlas.rs`'s atlas texture format, `text.rs`'s
  `cryoglyph::ColorMode`, `lib.rs`'s two remaining `GAMMA_CORRECTION`
  checks) reads the same compile-time constant `Compositor::request` does
  and behaves correctly for `GAMMA_CORRECTION == false`.

### Evidence

The format values named above (`Rgba16Float` on eDP-1) come from a real
negotiation on this machine ("Item scene-target format fix"), not from a
fresh capture of the `Available formats`/`Selected format` log lines for the
three modes.
