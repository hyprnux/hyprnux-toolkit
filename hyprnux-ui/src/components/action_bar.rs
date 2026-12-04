//! `action_bar` — a pinned bottom action bar (a Cancel/Save settings-page
//! footer, the Displays-style "Revert in Ns" countdown bar). This module
//! builds the bar surface itself, plus two different ways to place it —
//! callers pick the one they actually want, they are not interchangeable:
//!
//! - `column![page_body, action_bar(...)]` — ordinary layout, no mechanism
//!   of this module's own. The bar takes its own row at the bottom of the
//!   column, flush against `page_body`'s last row: nothing ever passes
//!   *underneath* it, and its glass has only whatever sits behind the whole
//!   column (desktop/window background) to refract, never `page_body`'s own
//!   content. Correct for a bar that should read as a fixed, non-floating
//!   footer — wrong for anything meant to look like it floats over the
//!   page.
//! - [`with_action_bar`] — a `Stack` that floats the bar over the bottom
//!   edge of `page_body` instead, macOS-style: `page_body` keeps filling
//!   the whole area and scrolling normally underneath the bar, whose glass
//!   panel then genuinely refracts/blurs whatever of it is currently
//!   scrolled there. Pointer behavior is exactly what a caller with no bar
//!   at all would expect, plus one deliberate exception: everywhere outside
//!   the bar's own rendered pixels — including the transparent strip above
//!   a `FloatingCapsule` — `page_body` gets every click, hover and wheel
//!   notch untouched; over the bar itself, the bar swallows all of it (its
//!   whole surface, not just its buttons, and wheel notches too) so it acts
//!   like a solid macOS toolbar rather than a pane you can scroll through.
//!   See [`with_action_bar`]'s own doc for the exact mechanism this relies
//!   on. Pair it with [`action_bar_clearance`] (or [`action_bar_height`])
//!   appended to `page_body`'s own scrollable content, so its last rows can
//!   scroll clear above the bar instead of sitting permanently hidden
//!   underneath it.

use iced::widget::{container, opaque, row, Space, Stack};
use iced::{Border, Element, Length, Theme};

use crate::primitives::glass::compositor_glass_active;
use crate::primitives::glass_panel;
use crate::theme::{Elevation, HyprnuxTheme, MaterialMode, Role, SurfaceLevel};

/// Visual shape of [`action_bar`]. `FloatingCapsule` (the default): a pill
/// of `width` logical px at the default text size (it grows with the text
/// size, like the controls inside it), centered, floating clear of the
/// content edges — it carries its own `width` since a glass surface needs
/// an explicit size to render (see [`crate::primitives::glass_panel`]'s
/// doc: it has no intrinsic size to shrink-wrap `content` to). `FullWidth`:
/// one glass bar spanning the page's own content width, sitting flush under
/// it.
///
/// Pick `width` generous enough for `content`'s own intrinsic size in the
/// longest translation (button labels plus their padding, row spacing, and
/// this variant's own inner padding — see [`action_bar_styled`]'s
/// `FloatingCapsule` branch): every label inside a
/// `primitives::button`/`components::feedback::dialog_actions` button never
/// wraps (`Wrapping::None` — see `primitives::button_sized`'s doc), so a
/// `width` too tight for `content` overflows past the capsule's edge on
/// one line instead of silently wrapping a button label onto a second line
/// and growing past the bar's fixed height.
///
/// Pass the SAME style to [`action_bar_styled`], [`with_action_bar`] and
/// [`action_bar_clearance`]: the clearance is what keeps the list's last
/// row reachable above the bar, and each style reserves a different height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ActionBarStyle {
    FullWidth,
    FloatingCapsule { width: f32 },
}

/// [`ActionBarStyle::default`]'s capsule width at the default text size:
/// fits a Cancel + Save pair in French (« Annuler » / « Enregistrer ») with
/// the capsule's own padding.
pub const DEFAULT_CAPSULE_WIDTH: f32 = 360.0;

impl Default for ActionBarStyle {
    fn default() -> Self {
        ActionBarStyle::FloatingCapsule {
            width: DEFAULT_CAPSULE_WIDTH,
        }
    }
}

/// A pinned action bar wrapping `content` (typically a trailing-aligned
/// row of buttons, or a countdown label + buttons) in a real glass surface
/// — [`crate::primitives::glass_panel`] whenever the theme resolves to
/// `MaterialMode::Glass`, falling back to the flat `Thin`/`Raised` tint
/// `components::surfaces::raised` already uses otherwise (same fallback
/// rule `components::window_chrome`'s capsule clusters follow — see this
/// crate's CONTRIBUTING.md, "Glass").
///
/// `label` names its glass in logs, see [`crate::primitives::glass_panel`].
pub fn action_bar<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    label: &'static str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    action_bar_styled(content, ActionBarStyle::default(), label, theme)
}

/// [`action_bar`] with an explicit [`ActionBarStyle`].
pub fn action_bar_styled<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    style: ActionBarStyle,
    label: &'static str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let height = bar_content_height(theme);
    let content = content.into();

    match style {
        ActionBarStyle::FullWidth => {
            let inner = container(content)
                .width(Length::Fill)
                .height(Length::Fixed(height))
                .padding([0.0, theme.sizing().gutter])
                .align_y(iced::Alignment::Center);

            glass_bar(
                inner.into(),
                Length::Fill,
                height,
                theme.radii().none,
                label,
                theme,
            )
        }
        ActionBarStyle::FloatingCapsule { width } => {
            let width = width * theme.text_growth();
            let inner = container(content)
                .width(Length::Fixed(width))
                .height(Length::Fixed(height))
                .padding([0.0, theme.spacing().md])
                .align_y(iced::Alignment::Center);

            let capsule = glass_bar(
                inner.into(),
                Length::Fixed(width),
                height,
                theme.radii().pill,
                label,
                theme,
            );

            row![
                Space::new().width(Length::Fill),
                capsule,
                Space::new().width(Length::Fill),
            ]
            .into()
        }
    }
}

/// The bar's own content height (button height plus vertical breathing
/// room around it) — the single formula [`action_bar_styled`] renders to,
/// and the one every layout helper below reserves space against, so none of
/// them can duplicate (and silently drift from) this number independently.
fn bar_content_height(theme: &HyprnuxTheme) -> f32 {
    // `button_height`, not the shorter `control_height` — this bar hosts
    // real `primitives::button`-sized actions and wants a little more
    // breathing room around them than a nav row does.
    theme.sizing().button_height + theme.spacing().md * 2.0
}

/// Clearance [`with_action_bar`] leaves between the bar and the bottom edge
/// of its `Stack`: `0.0` for [`ActionBarStyle::FullWidth`] (flush with the
/// edge, matching its flush placement in a plain
/// `column![page_body, action_bar(...)]` layout too), or one spacing token
/// for [`ActionBarStyle::FloatingCapsule`] (floats clear of it, like a real
/// floating toolbar).
fn floating_clearance(style: ActionBarStyle, theme: &HyprnuxTheme) -> f32 {
    match style {
        ActionBarStyle::FullWidth => 0.0,
        ActionBarStyle::FloatingCapsule { .. } => theme.spacing().md,
    }
}

/// Total vertical footprint `style`'s bar occupies at the bottom of a
/// [`with_action_bar`] stack — [`bar_content_height`] plus
/// [`floating_clearance`] below it. The single source of truth
/// [`action_bar_clearance`] builds on, so a caller's reserved scroll-content
/// space can never drift from what [`action_bar_styled`] actually renders.
pub fn action_bar_height(style: ActionBarStyle, theme: &HyprnuxTheme) -> f32 {
    bar_content_height(theme) + floating_clearance(style, theme)
}

/// Space a [`with_action_bar`] caller appends at the end of its own
/// scrollable content, so the last rows can scroll clear above the bar
/// instead of settling permanently underneath it — sized by
/// [`action_bar_height`].
pub fn action_bar_clearance<'a, Message: 'a>(
    style: ActionBarStyle,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    Space::new()
        .height(Length::Fixed(action_bar_height(style, theme)))
        .into()
}

/// Floats `bar` (an [`action_bar`]/[`action_bar_styled`] output, built with
/// the same `style`) over the bottom edge of `base`'s own area, macOS-style
/// — see this module's doc for how this differs from
/// `column![page_body, action_bar(...)]`. `base` fills the whole `Stack`
/// and keeps handling every pointer event exactly as it would with no bar
/// at all — hover, clicks, and mouse-wheel scroll of a `themed_scrollable`
/// inside it — everywhere except `bar`'s own rendered pixels; `bar` draws on
/// the stack's top layer, so its glass panel refracts/blurs whatever of
/// `base` is currently scrolled underneath it.
///
/// **Why this is safe** (verified against
/// `iced_widget-0.14.2/src/{stack,container}.rs`, not assumed): the top
/// layer is `container(bar).width(Fill).height(Fill).align_y(End)`, not a
/// `column![Space::new().height(Fill), bar]` — both *position* `bar`
/// identically, but only the `container` form is provably transparent to
/// the rest of the stack by inspection of iced's own dispatch:
/// `Container::update`/`mouse_interaction` never bounds-check the
/// container's own (here, full-height) node; they immediately recurse into
/// `bar`'s own smaller, alignment-positioned child node
/// (`layout.children().next()`). So `Stack::update`'s per-layer
/// `mouse_interaction` check — the thing that decides whether to
/// `cursor.levitate()` the pointer away from `base` for the rest of that
/// event's dispatch — only ever sees a non-`None` interaction, and only
/// ever levitates, when the pointer is genuinely over `bar`'s rendered
/// pixels. Everywhere else in the transparent strip above it,
/// `mouse_interaction` resolves to `None`, nothing levitates, and `base`
/// receives the cursor exactly `Available`, as it would with no overlay at
/// all — including for `WheelScrolled`, which `scrollable` only handles
/// when `cursor.is_over(bounds)`, and `Cursor::is_over` is unconditionally
/// `false` once `Levitating` (`iced_core-0.14.0/src/mouse/cursor.rs`'s
/// `position()`).
///
/// The one deliberate exception: while the pointer sits directly over
/// `bar`, it *does* levitate away from `base`, so a wheel notch there
/// doesn't also reach a scrollable underneath — the same outcome hovering
/// any other opaque control produces, and needed so the bar's own buttons
/// keep working instead of racing a `base` scrollable for the same wheel
/// event.
///
/// The caller must append [`action_bar_clearance`] (built with the same
/// `style`) to the end of `base`'s own scrollable content — otherwise its
/// last rows settle permanently underneath the bar instead of being able to
/// scroll clear above it.
pub fn with_action_bar<'a, Message: 'a>(
    base: impl Into<Element<'a, Message>>,
    bar: impl Into<Element<'a, Message>>,
    style: ActionBarStyle,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let overlay = container(bar.into())
        .width(Length::Fill)
        .height(Length::Fill)
        .align_y(iced::Alignment::End)
        .padding(iced::Padding::ZERO.bottom(floating_clearance(style, theme)));

    Stack::new()
        .push(base)
        .push(overlay)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// Shared glass-or-flat-fallback bar surface behind both [`ActionBarStyle`]
/// variants — same `MaterialMode` branch and `Stack`-for-border-on-top-of-
/// shader technique `components::window_chrome::capsule_cluster_inner`
/// already establishes for the expanded chrome capsule (see that
/// function's doc for why the border is a second `Stack` layer rather than
/// a `container` style wrapping the glass: a bordered container would
/// paint its hairline *before* recursing into the glass shader, which then
/// draws its own edge antialiasing over most of it).
///
/// `radius` is threaded into the glass preset itself
/// (`GlassPreset::with_corner_radius`), not just the border overlay: the
/// fallback shader otherwise always draws the `item` material's own
/// hardcoded corner radius regardless of `radius`, which would leave
/// `ActionBarStyle::FullWidth`'s flush, square-cornered border sitting on
/// top of a visibly rounded glass shape underneath it. See
/// `primitives::glass::compositor_glass_active`'s doc for why the border
/// overlay is skipped entirely under the real compositor path instead of
/// being radius-matched the same way.
fn glass_bar<'a, Message: 'a>(
    content: Element<'a, Message>,
    width: Length,
    height: f32,
    radius: f32,
    label: &'static str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let border_color = theme.colors().border_subtle;
    let is_glass = matches!(theme.material_mode(), MaterialMode::Glass(_));

    let bar = if is_glass {
        let glass = glass_panel(
            content,
            width,
            Length::Fixed(height),
            theme.glass(Role::Item).with_corner_radius(radius),
            label,
        );

        if compositor_glass_active() {
            glass
        } else {
            let border_overlay = container(Space::new().width(Length::Fill).height(Length::Fill))
                .width(width)
                .height(Length::Fixed(height))
                .style(move |_theme: &Theme| container::Style {
                    border: Border {
                        color: border_color,
                        width: 1.0,
                        radius: radius.into(),
                    },
                    ..Default::default()
                });

            Stack::new()
                .push(glass)
                .push(border_overlay)
                .width(width)
                .height(Length::Fixed(height))
                .into()
        }
    } else {
        let base_style = theme.surface_style(SurfaceLevel::Thin, Elevation::Raised);
        let bar_style = move |t: &Theme| {
            let mut resolved = base_style(t);
            resolved.border = Border {
                color: border_color,
                width: 1.0,
                radius: radius.into(),
            };
            resolved
        };

        let surface = container(content)
            .width(width)
            .height(Length::Fixed(height))
            .style(bar_style);

        Stack::new()
            .push(surface)
            .push(crate::internal::shading::top_highlight(theme))
            .width(width)
            .height(Length::Fixed(height))
            .into()
    };

    // `opaque` (same helper `components::feedback`'s modal scrim already
    // uses) forces this whole surface to report a mouse interaction and
    // capture presses over its full bounds, not just wherever `content`'s
    // own buttons happen to be — otherwise `Stack::update` (see
    // `with_action_bar`'s doc) never levitates the cursor off a `base`
    // layer underneath while hovering the bar's own background/padding,
    // and a click or wheel notch there would fall straight through to
    // whatever `base` widget sits at the same pixels instead of being
    // swallowed by this (visually opaque) bar.
    opaque(bar)
}
