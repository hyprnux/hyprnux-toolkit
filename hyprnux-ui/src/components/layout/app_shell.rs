//! The app shell: the window's content plane and the flush, card and panels
//! compositions of a sidebar or rail with the content column.

use super::*;

/// The content plane: `Base` tier (translucent glass in
/// `MaterialMode::Glass`, the fixed opaque floor in `MaterialMode::Opaque`),
/// always square. Every `ShellComposition` (see
/// [`app_shell_composed`]) keeps this plane's own corners flush, never
/// inset to seam against the recessed chrome slab beside/above it.
///
/// A container's rounded corner always paints *something* — its own fill —
/// even where nothing is meant to show, so a rounded corner on this plane
/// would expose a stray fourth-tone wedge of the `Base` plane's own fill
/// peeking out past the sidebar/title slab's edge (three rectangles filling
/// a fourth leave empty space in the corner of the one with a radius). So a
/// plane's corner is never rounded unless an actual card surface is layered
/// on top of it there: `ShellComposition::Flush` keeps every corner
/// square (Hyprland's own window rounding clips the outer window corners
/// instead); `Card`/`Panels` get rounded corners from a real card container
/// wrapped *around* this plane's content (see `composed_card_style`), never
/// from this plane's own border radius.
fn content_plane<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme.surface_style(SurfaceLevel::Base, Elevation::Flat))
        .into()
}

/// The root application layout (see CONTRIBUTING.md, "Layout and shell"):
/// renders `sidebar` and `content` per
/// [`ShellComposition`], with **no separate window-wide
/// title strip in any composition** — every composition's window-controls
/// cluster lives at the trailing end of `content`'s own page header
/// ([`page_with`] with `actions`), in every composition; the sidebar's
/// brand row and the header's empty leading space are drag regions
/// (built by the caller with [`sidebar_draggable`]/`sidebar_rail` and
/// [`page_with`] with `on_drag` — see
/// the showcase's `main.rs`). This function only lays out the two/three
/// panes.
///
/// At most two layers everywhere: the window glass (`SurfaceLevel::Base`,
/// `Elevation::Flat` — this function adds no `Base` container of its own
/// beyond [`content_plane`]) plus one tier of composed cards. **No shadow
/// anywhere**: iced's `container::Style.shadow` renders as a hard
/// SDF-smoothstep wedge on this stack, not a soft falloff (see CONTRIBUTING.md,
/// "Materials and elevation") — every composed card below is
/// `Elevation::Flat`, which always resolves `Shadow::default()`.
///
/// **Concentric radii**: `Card`/`Panels`' card corners come from
/// [`card_radius`], derived from the *real* Hyprland window corner
/// (`window_radius` — `hyprland::window_rounding()`, falling back to
/// `theme.radii().large` off-Hyprland) inset by [`gutter`] — never scaled
/// by `roundness` directly, so a card's corner always reads as concentric
/// with the actual window corner around it, not an arbitrary tier radius
/// that merely looks similar.
///
/// | Composition | Shape |
/// |---|---|
/// | `Flush` | Sidebar/rail spans the full window height, flush top/left/bottom, square corners (Hyprland clips the outer window corners). Keeps its own `RecessStyle::Tint` recess plus a 1px trailing-edge hairline (added here, not by `RecessStyle`). Content fills the rest, flush, square, window glass. Exactly two rectangles. |
/// | `Card` | Sidebar/rail has **no background at all** (`background: None` — sits directly on the window glass), full height. Content is one card inset by [`gutter`] on top/right/bottom and from the sidebar, all four corners [`card_radius`], `SurfaceLevel::Regular`/`Elevation::Flat`. |
/// | `Panels` | Sidebar/rail *and* content are both cards on the window glass, [`gutter`] on every outer side and between them, both [`card_radius`]; sidebar card `SurfaceLevel::Thin`, content card `SurfaceLevel::Regular`, both `Flat`. |
///
/// `controls_overlay` is the window controls' layer —
/// `chrome::Controller::controls_overlay(theme, on_action)`'s return value,
/// `None` when they don't show — stacked here rather than placed by the
/// caller, since this is the only path any real consumer (showcase,
/// `hyprnux-settings`, `hyprnux-droplet-gui`) renders through. In
/// the left corner it goes over the whole body (the window's own corner,
/// so it fits beside a 72px rail too); on the right or centered, over the
/// content pane — the content card's own top edge for `Card`/`Panels`, so
/// it sits on the card.
/// The layer is backgroundless and only the controls' own zone captures a
/// pointer event, so the pane underneath stays fully interactive (verified
/// against `iced_widget::stack::Stack::update`, 0.14.2: every layer's
/// `update` runs in top-to-bottom order regardless of cursor position,
/// stopping only once `shell.capture_event()` is actually called — an
/// empty `container` layer never calls it). The content pane and the body
/// always sit in a `Stack`, with the layer or without, so moving or hiding
/// the controls never rebuilds a pane's subtree; the sidebar never
/// carries the layer.
pub fn app_shell_composed<'a, Message: 'a>(
    composition: ShellComposition,
    sidebar: impl Into<Element<'a, Message>>,
    content: impl Into<Element<'a, Message>>,
    controls_overlay: Option<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    // The left corner is the window's own: over the whole body, so the
    // controls sit in its real corner and fit beside a narrow rail. The
    // right corner and the centered handle are over the content pane,
    // whose own scrollbar the right corner clears (`zone_inset`).
    let (corner, over_content) = match theme.chrome_config().placement() {
        WindowControlsSide::Left => (controls_overlay, None),
        WindowControlsSide::Center | WindowControlsSide::Right => (None, controls_overlay),
    };
    let sidebar = sidebar.into();
    let content = content.into();
    let body = match composition {
        ShellComposition::Flush => flush_shell(sidebar, content, over_content, theme),
        ShellComposition::Card => card_shell(sidebar, content, over_content, theme),
        ShellComposition::Panels => panels_shell(sidebar, content, over_content, theme),
    };
    let body = stack_overlay(body, corner);
    // Layer 1 of 2, always: the window glass. `Flush`'s two panes already
    // tile it completely (no gap can expose this container's own fill), but
    // `Card`'s bare sidebar ("sits directly on the window glass") and
    // `Panels`' gutters both need this to actually be there behind them,
    // rather than falling through to raw window transparency.
    container(body)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme.window_surface_style())
        .into()
}

/// [`app_shell_composed`] with no sidebar: a window of one pane (an
/// arrival screen, a top level above the app's sections). Same layers and
/// controls as the composed shell: `Flush` is the content plane alone on
/// the window glass, flush and square; `Card` and `Panels` are one
/// `Regular` card inset by the gutter on every side, at [`card_radius`],
/// the controls over the card. `controls_overlay` is
/// `chrome::Controller::controls_overlay`'s layer, as for
/// [`app_shell_composed`]; it goes over the whole pane whatever its side.
pub fn app_shell_without_sidebar<'a, Message: 'a>(
    composition: ShellComposition,
    content: impl Into<Element<'a, Message>>,
    controls_overlay: Option<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let content = content.into();
    let body = match composition {
        ShellComposition::Flush => stack_overlay(content_plane(content, theme), controls_overlay),
        ShellComposition::Card | ShellComposition::Panels => {
            let card: Element<'a, Message> = container(content)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(composed_card_style(
                    theme,
                    SurfaceLevel::Regular,
                    card_radius(theme),
                ))
                .into();
            container(stack_overlay(card, controls_overlay))
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(gutter(theme))
                .into()
        }
    };
    container(body)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme.window_surface_style())
        .into()
}

/// Stacks `overlay` (the window controls' layer, see
/// [`app_shell_composed`]) on top of `base`. `iced_widget::stack::Stack::
/// layout` (0.14.2) sizes every non-base layer against the base layer's
/// own resolved size and positions each at that same origin, so the
/// layer's `Length::Fill` width spans `base` exactly, flush at its top.
/// With `None`, `base` still sits alone in the same `Stack`: the tree above
/// `base` keeps one shape whether the controls show or not.
pub(super) fn stack_overlay<'a, Message: 'a>(
    base: Element<'a, Message>,
    overlay: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let layers = iced::widget::Stack::new().push(base);
    match overlay {
        Some(overlay) => layers.push(overlay).into(),
        None => layers.into(),
    }
}

/// The real Hyprland window corner radius (`decoration:rounding`, queried
/// once and cached — see `hyprland::window_rounding`), or
/// `theme.radii().large` off-Hyprland (or on any query failure). Every
/// composed card's radius derives from this (see [`card_radius`]) so it
/// reads as concentric with the window's own corner, rather than an
/// arbitrary tier radius that happens to look similar.
fn window_radius(theme: &HyprnuxTheme) -> f32 {
    crate::hyprland::window_rounding().unwrap_or_else(|| theme.radii().large)
}

/// The gutter between the window glass and a composed card, and between
/// two adjacent cards in [`ShellComposition::Panels`] — `theme.spacing().xs`
/// (8px). Named here since call sites reach it as the `layout` module's own token
/// rather than a dedicated `Sizing`/`Spacing` field.
fn gutter(theme: &HyprnuxTheme) -> f32 {
    theme.spacing().xs
}

/// Card corner radius for `ShellComposition::{Card,Panels}`: [`window_radius`]
/// inset by [`gutter`], floored at 4px so a very small/zero window radius
/// never collapses a card to a hard square. Deliberately **not**
/// `roundness`-scaled directly here — it derives from the actual Hyprland
/// window corner, which itself only falls back to `theme.radii().large`
/// (the `roundness`-scaled tier) when Hyprland's own value is unavailable.
pub(crate) fn card_radius(theme: &HyprnuxTheme) -> f32 {
    (window_radius(theme) - gutter(theme)).max(4.0)
}

/// Borderless card style for `ShellComposition::{Card,Panels}`'s composed
/// cards: `level`/`Elevation::Flat` fill at `radius` (always [`card_radius`],
/// never a tier's own `radii_for`), border stripped to match this crate's
/// shipped borderless `card()`/`section()` convention (see
/// `components::surfaces::card_style_fn`). `Elevation::Flat` always
/// resolves `Shadow::default()` — see `tokens::elevation::Shadows`.
fn composed_card_style(
    theme: &HyprnuxTheme,
    level: SurfaceLevel,
    radius: f32,
) -> impl Fn(&Theme) -> container::Style {
    let base_style = theme.surface_style(level, Elevation::Flat);
    let radius = iced::border::radius(radius);
    move |t: &Theme| {
        let mut resolved = base_style(t);
        resolved.border = Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius,
        };
        resolved
    }
}

/// `ShellComposition::Flush` — see [`app_shell_composed`]'s table. `sidebar`
/// is used exactly as the caller built it (its own fixed width, full
/// height, its own `RecessStyle::Tint` recess already baked in), with a 1px
/// trailing-edge hairline stacked on top (`internal::shading::hairline_edge`
/// — the same hairline `RecessStyle::HairlineOnly` uses, applied here at
/// the composition layer since `Tint` + hairline together isn't one of
/// `RecessStyle`'s own combinations). [`content_plane`] fills the rest,
/// flush and square. `controls_overlay` (see [`app_shell_composed`]'s
/// doc) is stacked over the content pane.
fn flush_shell<'a, Message: 'a>(
    sidebar: Element<'a, Message>,
    content: Element<'a, Message>,
    controls_overlay: Option<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let sidebar_with_hairline =
        iced::widget::stack![sidebar, crate::internal::shading::hairline_edge(theme)];

    let content = stack_overlay(content_plane(content, theme), controls_overlay);

    row![sidebar_with_hairline, content]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// `ShellComposition::Card` — see [`app_shell_composed`]'s table. `sidebar`
/// must already be a *bare* element (`background: None`, see
/// [`sidebar_draggable`]/`sidebar_rail`) — this function adds no wrapper of
/// its own, so it sits directly on the window glass. `content` is wrapped
/// in one [`composed_card_style`] card (`Regular`/`Flat`, [`card_radius`]
/// on all four corners), inset by [`gutter`] on top/right/bottom and from
/// the sidebar (the row's own `spacing`). `controls_overlay` is stacked
/// directly over `content_card` itself — *before* the [`gutter`] inset is
/// applied — so its own top-inset positioning is measured from the card's
/// own top edge, "so it sits visually on the card" rather than the window
/// edge or the sidebar's own height.
fn card_shell<'a, Message: 'a>(
    sidebar: Element<'a, Message>,
    content: Element<'a, Message>,
    controls_overlay: Option<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let g = gutter(theme);
    let radius = card_radius(theme);

    let content_card: Element<'a, Message> = container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(composed_card_style(theme, SurfaceLevel::Regular, radius))
        .into();
    let content_card = stack_overlay(content_card, controls_overlay);

    let content_inset = container(content_card)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(Padding {
            top: g,
            right: g,
            bottom: g,
            left: 0.0,
        });

    row![sidebar, content_inset]
        .spacing(g)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// `ShellComposition::Panels` — see [`app_shell_composed`]'s table.
/// `sidebar` must already be a *bare* element (`background: None`, same as
/// [`card_shell`]'s requirement) — this function wraps it in its own
/// [`composed_card_style`] card (`Thin`/`Flat`, [`card_radius`]), unlike
/// `Card` where the sidebar has no card of its own at all. `content` gets
/// the same treatment as `Card` (`Regular`/`Flat`, [`card_radius`]). Gutter
/// on every outer side (the outer `padding`) and between the two cards (the
/// row's own `spacing`). `controls_overlay` is stacked over
/// `content_card` — same reasoning as [`card_shell`]'s own doc.
fn panels_shell<'a, Message: 'a>(
    sidebar: Element<'a, Message>,
    content: Element<'a, Message>,
    controls_overlay: Option<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let g = gutter(theme);
    let radius = card_radius(theme);

    let sidebar_card = container(sidebar)
        .height(Length::Fill)
        .style(composed_card_style(theme, SurfaceLevel::Thin, radius));

    let content_card: Element<'a, Message> = container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(composed_card_style(theme, SurfaceLevel::Regular, radius))
        .into();
    let content_card = stack_overlay(content_card, controls_overlay);

    let row = row![sidebar_card, content_card]
        .spacing(g)
        .width(Length::Fill)
        .height(Length::Fill);

    container(row)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(g)
        .into()
}
