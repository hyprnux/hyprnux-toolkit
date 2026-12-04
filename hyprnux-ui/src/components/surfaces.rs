use iced::widget::container;
use iced::{Border, Color, Element, Length, Shadow, Theme};

use crate::primitives::text::heading;
use crate::theme::{Elevation, HeadingLevel, HyprnuxTheme, SurfaceLevel};
use crate::tokens::elevation::RecessStrength;

/// Resolves [`card`]/[`section`]'s glass fill: `Regular` tier, no border —
/// the shipped, only card style. `Bordered` (`Regular` + 1px
/// `border_subtle`) and `Hairline` (no fill, 1px `border_subtle` outline
/// only) were trialed via the showcase's `--variant N` A/B comparison and
/// rejected in favor of this flat, borderless treatment.
fn card_style_fn(theme: &HyprnuxTheme) -> impl Fn(&Theme) -> container::Style {
    let regular_style = theme.surface_style(SurfaceLevel::Regular, Elevation::Flat);

    move |t: &Theme| {
        let mut resolved = regular_style(t);
        resolved.border = Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: resolved.border.radius,
        };
        resolved
    }
}

/// Untitled glass surface card: `Regular` tier fill, no border (see
/// [`card_style_fn`]).
pub fn card<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    container(content)
        .padding(theme.spacing().md)
        .width(Length::Fill)
        .style(card_style_fn(theme))
        .into()
}

/// Titled card — heading + content in a glass surface, same fill as
/// [`card`].
pub fn section<'a, Message: 'a>(
    title: &str,
    content: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    section_layout(heading(title, HeadingLevel::Large, theme), content, theme)
}

/// A [`section`] whose title is dimmed ([`crate::primitives::
/// heading_disabled`]), for a section that's inactive — its controls come
/// dimmed from the caller (their own `*_disabled` forms). Same card, same
/// footprint and the same widget tree as [`section`], so switching between
/// the two moves nothing and keeps the content's state.
pub fn section_disabled<'a, Message: 'a>(
    title: &str,
    content: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    section_layout(
        crate::primitives::heading_disabled(title, HeadingLevel::Large, theme),
        content,
        theme,
    )
}

/// [`section`]'s card around an already-built `title`.
fn section_layout<'a, Message: 'a>(
    title: Element<'a, Message>,
    content: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    container(iced::widget::column![title, content.into()].spacing(theme.spacing().sm))
        .padding(theme.spacing().md)
        .width(Length::Fill)
        .style(card_style_fn(theme))
        .into()
}

/// Raw surface with explicit level control.
pub fn surface<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    level: SurfaceLevel,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let style = theme.surface_style(level, Elevation::Flat);
    container(content).width(Length::Fill).style(style).into()
}

/// Visual treatment for the seam between a [`recessed`] surface and the
/// content plane beside/above it. `Tint` is the shipped default: no
/// shadow, no hairline — the recessed surface darkens *itself* with a
/// uniform, flat-alpha black layer (see `tokens::elevation::RecessTint` and
/// [`recessed_styled`]'s `Tint` arm), visionOS's "same glass, slightly
/// darker" treatment. `None`, `Soft`, `Wide` and `HairlineOnly` are
/// showcase-only QA control samples — the Layout page's `--variant`
/// 2/3/4/5 (see `examples/showcase/pages/layout_demo.rs`) — never selected
/// by a real app.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RecessStyle {
    /// Shipped default: a uniform darkening layer composited between the
    /// recessed surface's glass and its content — see `tokens::elevation::RecessTint`. No
    /// shadow, no hairline.
    #[default]
    Tint,
    /// QA control sample — pure `Thin` glass, no separation cue at all.
    None,
    /// QA control sample — `RecessStrength::Soft`: a real, blurred
    /// `iced::Shadow` (see [`RecessStyle::shadow`]) cast by the content
    /// plane, not drawn by the recessed surface itself — 30%/16%
    /// (dark/light) black, offset (-4, 2), 36px blur. Kept for comparison
    /// with `Tint` (see CONTRIBUTING.md, "Materials and elevation", for why it is
    /// not shipped: the shadow's shape — a rounded-rect SDF, not a true
    /// gaussian — shows up as a hard-edged wedge at the seam's concave
    /// corner).
    Soft,
    /// QA control sample — `RecessStrength::Wide`: 22%/12% black, offset
    /// (-8, 4), 56px blur, for comparing against `Soft`.
    Wide,
    /// QA control sample — no shadow at all, just a 1px `border_subtle`
    /// hairline on the trailing edge.
    HairlineOnly,
}

impl RecessStyle {
    /// Resolves this style's real drop-shadow in the current theme mode,
    /// or `None` for `Tint`/`None`/`HairlineOnly` (no shadow at all).
    /// Apply the result to the *content* plane's `container::Style.shadow`
    /// — QA-only today: `components::layout`'s shipped shell compositions
    /// never apply a shadow to any plane (see CONTRIBUTING.md, "Materials and
    /// elevation"); the Layout page's own `recess_variant_mockup` is the one
    /// real call site, pairing a `recessed`/`recessed_styled` mockup with a
    /// content-plane companion for comparison.
    pub fn shadow(self, theme: &HyprnuxTheme) -> Option<Shadow> {
        match self {
            RecessStyle::Tint | RecessStyle::None | RecessStyle::HairlineOnly => None,
            RecessStyle::Soft => Some(theme.recess_shadow(RecessStrength::Soft)),
            RecessStyle::Wide => Some(theme.recess_shadow(RecessStrength::Wide)),
        }
    }
}

/// A recessed nav well: the same `Thin` glass as the rest of the chrome
/// slab, plus a uniform darkening tint layer between the glass and its
/// content (see [`RecessStyle::Tint`], the shipped default) — the depth
/// cue is the recessed surface darkening *itself*, not a shadow cast onto
/// it. Intended for the sidebar / navigation well.
///
/// Always renders [`RecessStyle::Tint`] — see [`recessed_styled`] for the
/// QA-only variant switch (`None`/`Soft`/`Wide`/`HairlineOnly` each change
/// this function's own rendering; `Soft`/`Wide` render as plain glass here
/// since the shadow they name is drawn by the content plane instead).
pub fn recessed<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    recessed_styled(content, theme, RecessStyle::Tint)
}

/// [`recessed`] with an explicit [`RecessStyle`]. `components::sidebar`/
/// `sidebar_compact` route through this. `Soft` and `Wide` render
/// identically here — both are "just the glass"; the shadow they name is
/// drawn by the content plane, not this surface. `None` is also "just the
/// glass" — no tint, no hairline. Only `Tint` and `HairlineOnly` change
/// this function's own output.
pub fn recessed_styled<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
    style: RecessStyle,
) -> Element<'a, Message> {
    recessed_styled_radius(content, theme, style, theme.radii_for(SurfaceLevel::Thin))
}

/// [`recessed_styled`] with an explicit corner radius override, instead of
/// `Thin`'s own flush (`none`) tier radius. General-purpose: any recessed
/// surface that isn't part of a flush chrome slab (e.g. a free-standing,
/// fully rounded panel) can pass its own radius here rather than the flush
/// `Thin` one. [`recessed_styled`] is just this with `radii_for(Thin)`.
pub fn recessed_styled_radius<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
    style: RecessStyle,
    radius: f32,
) -> Element<'a, Message> {
    let base_style = theme.surface_style(SurfaceLevel::Thin, Elevation::Recessed);
    let radius = iced::border::radius(radius);
    let styled = move |t: &Theme| {
        let mut resolved = base_style(t);
        resolved.border.radius = radius;
        resolved
    };
    let base = container(
        iced::widget::Space::new()
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(styled);

    match style {
        RecessStyle::None | RecessStyle::Soft | RecessStyle::Wide => {
            iced::widget::stack![base, content.into()].into()
        }
        RecessStyle::Tint => iced::widget::stack![
            base,
            crate::internal::shading::recess_tint(theme),
            content.into()
        ]
        .into(),
        RecessStyle::HairlineOnly => iced::widget::stack![
            base,
            crate::internal::shading::hairline_edge(theme),
            content.into()
        ]
        .into(),
    }
}

/// A surface physically above the slab: `Thin` glass, a real drop shadow
/// falling downward (`Elevation::Raised`), and a 1px top-edge highlight —
/// the primary-action-cluster / floating-toolbar / popover treatment.
///
/// `radius` overrides `Thin`'s own flush (`0`) tier radius — callers pass
/// `theme.radii_for(SurfaceLevel::Thin)` for a flush raised surface, or
/// `theme.radii().pill` for a floating pill (e.g. `components::toolbar`).
pub fn raised<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    radius: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let base_style = theme.surface_style(SurfaceLevel::Thin, Elevation::Raised);
    let radius = iced::border::radius(radius);
    let style = move |t: &Theme| {
        let mut resolved = base_style(t);
        resolved.border.radius = radius;
        resolved
    };

    let surface = container(content)
        .padding(theme.spacing().md)
        .width(Length::Shrink)
        .style(style);

    iced::widget::stack![surface, crate::internal::shading::top_highlight(theme)].into()
}
