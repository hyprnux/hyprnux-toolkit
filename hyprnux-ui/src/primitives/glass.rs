use iced::widget::{container, Shader, Stack};
use iced::{Alignment, Element, Length};

use crate::components::glass_item::glass_item;
use crate::internal::glass_backdrop::preset::GlassPreset;
use crate::internal::glass_backdrop::BackdropGlassProgram;
use crate::internal::liquid_glass::config::LiquidGlassConfig;
use crate::internal::liquid_glass::program::GlassProgram;
use crate::theme::HyprnuxTheme;

/// Glass-decorated container — liquid glass shader as background, content on top.
/// Uses `Stack` to layer the shader widget behind the content.
pub fn glass_surface<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    config: LiquidGlassConfig,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let program = GlassProgram::new(
        config,
        theme.motion().duration_fast_ms,
        theme.motion().duration_normal_ms,
    );

    let shader_widget: Element<'a, Message> = Shader::new(program)
        .width(Length::Fill)
        .height(Length::Fill)
        .into();

    let content_layer: Element<'a, Message> = container(content)
        .width(Length::Fill)
        .padding(theme.spacing().md)
        .into();

    Stack::new()
        .push(shader_widget)
        .push(content_layer)
        .width(Length::Fill)
        .into()
}

/// Standalone glass bubble decoration — no content, just the glass effect.
/// Useful for hover overlays and decorative elements.
pub fn glass_bubble<'a, Message: 'a>(
    config: LiquidGlassConfig,
    width: Length,
    height: Length,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let program = GlassProgram::new(
        config,
        theme.motion().duration_fast_ms,
        theme.motion().duration_normal_ms,
    );

    Shader::new(program).width(width).height(height).into()
}

// ============================================================================
// Backdrop-sampling glass — real `backdrop-filter`-style
// glass for in-app elements (buttons, pills, floating toolbars) that samples
// the app's own already-drawn frame content instead of a screen capture.
// See `internal::glass_backdrop` module doc for the mechanism and its
// limitation (does not see the desktop behind the window — only what
// hyprglass's own window-level glass already lets through). Generic building
// block: `glass_panel` wraps arbitrary content; `glass_pill` is a thin
// convenience for the common "rounded pill, centered content" case.
//
// Both route through `components::glass_item`, which upgrades to *real,
// compositor-rendered* liquid glass (a `wl_subsurface` with an
// `ext-background-effect-v1` blur region) whenever it's available, and
// falls back to the shader-behind-content construction described above
// otherwise — see `glass_item`'s module doc for the capability rule.
// Every caller (e.g. `components::window_chrome`'s capsule clusters) gets
// this automatically.
// ============================================================================

/// Wraps `content` with real compositor liquid glass when available, or a
/// backdrop-sampling shader panel otherwise, at an explicit `width`/`height`
/// (glass widgets don't have an intrinsic size to shrink-wrap to — see
/// `internal::glass_backdrop::primitive`). `content` is centered.
///
/// `label` (e.g. `"toolbar"`, `"save-button"`) names the surface in logs
/// and in its compositor item's id. Each widget instance gets
/// its own key (`internal::glass_key`), so two surfaces with the same label
/// never share the compositor item or the fallback shader's textures.
///
/// **Not** the right building block for a surface that must blur the app's
/// *own* already-drawn content specifically (a menu panel, a dialog, a
/// sheet, a full-window veil/scrim) — see [`app_glass_panel`]'s doc for why
/// those always want the in-app shader and never this function's compositor
/// upgrade.
pub fn glass_panel<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    width: Length,
    height: Length,
    preset: GlassPreset,
    label: &'static str,
) -> Element<'a, Message> {
    glass_item(content, width, height, preset, label)
}

/// A fixed-size rounded "pill" of backdrop-sampling glass with centered
/// content — the shape Apple uses for floating toolbars/buttons. Thin
/// wrapper over [`glass_panel`]; use that directly for other shapes/sizes.
/// See [`glass_panel`] for `label`.
pub fn glass_pill<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    width: f32,
    height: f32,
    preset: GlassPreset,
    label: &'static str,
) -> Element<'a, Message> {
    glass_panel(
        content,
        Length::Fixed(width),
        Length::Fixed(height),
        preset,
        label,
    )
}

/// Always draws the in-app backdrop-sampling shader
/// (`internal::glass_backdrop::BackdropGlassProgram`) behind `content`,
/// centered within `width`×`height` — **never** [`glass_panel`]'s
/// compositor-upgrade path.
///
/// Use this — not `glass_panel`/`glass_pill`/`components::glass_item` —
/// for a surface that must blur the *app's own already-drawn content*
/// specifically: a menu panel, a dialog, a sheet, a full-window veil/scrim.
/// `glass_panel`'s contract is "real compositor glass when a host is
/// connected, this exact shader as the fallback otherwise" — right for a
/// small decorative pill/toolbar/button (its existing callers), wrong for
/// anything that must keep reading as floating over *this window's own
/// content* rather than the desktop behind it:
///
/// - hyprglass has no per-item shape override yet (see
///   [`compositor_glass_active`]'s doc) — every compositor glass item
///   renders as a capsule at `min(w, h)/2` of its own box regardless of
///   `preset.corner_radius`, wrong for a rectangular menu/dialog/veil;
/// - hyprglass also has one global material preset for every compositor
///   item, not a per-surface one — a menu would render with the
///   small pill/button material instead of its own fixed one, and a dialog or veil
///   could not follow the `small` slot's look (`theme.glass(Role::Menu/Dialog/Scrim)`).
///
/// (Compositor sampling itself is not the problem: it reads the monitor
/// framebuffer after this window's own content has already been painted
/// into it, so it would show that content, not the desktop behind the
/// window — the two limitations above are what actually keeps these
/// surfaces on the in-app shader today.)
///
/// This is the exact construction `components::menu_button::
/// menu_panel_surface`/`components::feedback::dialog_panel_glass` already
/// hand-build for their own panels (read their source) — `app_glass_panel`
/// factors the shared "shader behind centered content" half of it out into
/// a public primitive, so a new "must blur my own content" surface doesn't
/// have to duplicate it a third time. Those two functions stay as they are
/// (each has its own content-sizing story: `menu_panel_surface`'s rows are
/// already sized to an exact known height, `dialog_panel_glass`'s panel is
/// content-driven via `internal::sized_underlay::content_sized_underlay`) —
/// `app_glass_panel` is the plain, explicit-`width`/`height` shape for
/// every other caller.
///
/// This draws no border of its own. A caller that wants one — every real
/// menu/dialog call site in this crate does, in its own theme-tinted color
/// — stacks it on top itself, the same way those two functions do: a
/// `container`-styled border painted as a *later* `Stack` layer than the
/// shader (never a `container` style wrapping it), so the border survives
/// the shader's own edge antialiasing instead of being erased by it.
///
/// `label` only names it, see [`glass_panel`].
pub fn app_glass_panel<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    width: Length,
    height: Length,
    preset: GlassPreset,
    label: &'static str,
) -> Element<'a, Message> {
    let backdrop: Element<'a, Message> = Shader::new(BackdropGlassProgram::new(preset, label))
        .width(Length::Fill)
        .height(Length::Fill)
        .into();

    let content: Element<'a, Message> = container(content.into())
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .into();

    Stack::new()
        .push(backdrop)
        .push(content)
        .width(width)
        .height(height)
        .into()
}

/// Whether a `glass_panel`/`glass_pill` built *right now* would render
/// through `glass_item`'s real compositor path (a `wl_subsurface` hyprglass
/// itself draws into) rather than the in-app fallback shader — see
/// `components::glass_item`'s module doc for the exact capability rule
/// this mirrors (`registry::Handle::capable`, gated by the same
/// `HYPRNUX_ITEM_GLASS=off` escape hatch: disabled means the host is never
/// connected, so `capable()` is already `false`). Once a host has
/// connected and reports blur support this stays `true` for the rest of
/// the process — the renderer backend and `HYPRNUX_ITEM_GLASS` are both
/// fixed at startup — so the only caveat is the same one-frame lag every
/// other registry-driven capability change already has (see
/// `internal::subsurface::registry`'s module doc): a caller's very first
/// `view()` can compute this *before* that same frame's first `glass_item`
/// draw call has had a chance to connect.
///
/// Exists for callers that draw their own border/bevel overlay on top of
/// `glass_panel` (`components::action_bar`, `components::menu_button`,
/// `components::window_chrome`'s capsule cluster). Under the compositor
/// path, the item's true shape comes entirely from hyprglass's own global
/// `plugin:hyprglass:subsurfaces:radius` (default `-1` = always a capsule,
/// `min(w, h)/2` of the item's own box, regardless of this crate's own
/// `GlassPreset::corner_radius` — see hyprglass's `PluginConfig.hpp`),
/// which this crate has no per-item override for. A caller-drawn border sized for
/// its *intended* radius (e.g. `ActionBarStyle::FullWidth`'s square
/// corners) would then sit on top of a shape it doesn't actually match —
/// a flat-edged border box poking out of a rounded compositor pill. Rather
/// than guess at a radius this crate cannot read back from the compositor,
/// affected callers skip their own border overlay entirely when this
/// returns `true`: hyprglass's own bevel (e.g. the `item-clear` preset's
/// `bevel_strength` in the user's `general.lua`) already lights the real
/// edge, whatever shape it turns out to be.
///
/// **Depends on the plugin honoring `set_shape`.** Callers send their
/// intended shape as a `hyprglass_item_v1` hint
/// (`components::glass_item::glass_item_with_hints`, see
/// `internal::subsurface`'s "Per-item glass hints"), but as long as
/// hyprglass doesn't honor `set_shape`/`set_inherit_shape`, an item's real
/// shape stays its capsule, so every caller skips its own border. A client
/// can't tell "not implemented" from "not honored for this shape", so once
/// a plugin honors it, whether the border should come back (or hyprglass's
/// own bevel still wins) has to be judged on screen, not decided by this
/// code.
pub(crate) fn compositor_glass_active() -> bool {
    crate::internal::subsurface::registry::handle().capable()
}
