use iced::{Color, Shadow, Vector};

/// Shadow treatment for a surface. Orthogonal to [`crate::theme::SurfaceLevel`]
/// (material tier): tier controls opacity/radius, elevation controls light —
/// whether a surface sits flush with the slab, is carved into it, or floats
/// above it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Elevation {
    /// The sidebar / navigation well. Same glass as the rest of the chrome
    /// slab. Carries no shadow from this matrix — the shipped depth cue is
    /// [`RecessTint`], a uniform darkening layer this surface composites
    /// *onto itself* (see `components::surfaces::RecessStyle::Tint`); the
    /// QA-only `Soft`/`Wide` styles instead read as lower because the
    /// content plane beside/above it is physically higher and casts a real
    /// [`RecessShadow`] onto it (see the Layout page's own
    /// `recess_variant_mockup` — no shipped `components::layout` call site
    /// applies this shadow, see CONTRIBUTING.md, "Materials and elevation").
    Recessed,
    /// The content plane. No shadow of its own with the shipped `Tint`
    /// recess style — but see [`RecessShadow`]: for the QA-only
    /// `Soft`/`Wide` styles, this is the plane that *casts* the recess
    /// shadow onto whatever `Recessed` surface it sits beside/above.
    Flat,
    /// Objects physically above the slab: primary actions, floating
    /// toolbars, popovers. Real drop shadow, falls downward (one light
    /// source, top-left).
    Raised,
    /// Dialogs / sheets, above a scrim. Larger, softer, darker shadow than
    /// `Raised`.
    Overlay,
}

/// Which shipped [`RecessShadow`] strength to resolve. Mirrors
/// `components::surfaces::RecessStyle`'s `Soft`/`Wide` — its other
/// variants (`Tint`, `None`, `HairlineOnly`) carry no shadow at all, so
/// they have no `RecessStrength` counterpart here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecessStrength {
    /// Shipped default.
    Soft,
    /// Showcase-only QA control sample — stronger/wider than `Soft`, for
    /// side-by-side comparison.
    Wide,
}

/// Real GPU drop-shadow spec for the seam where the content plane — which
/// sits physically *above* the sidebar/title chrome slab — meets it. This
/// is a real `iced::Shadow`, not a darkening gradient: applied to the
/// content plane's own container, it renders as one continuous, blurred,
/// correctly-rounded shadow spilling off the content pane's edges onto the
/// recessed slab, rather than two independent strips that compound at the
/// corner. QA-only today (see `RecessShadow::soft`/`wide`'s docs and
/// CONTRIBUTING.md, "Materials and elevation") — no shipped `components::layout`
/// composition applies this shadow to any plane.
///
/// One light source, top-left: the content plane sits above and to the
/// right of the sidebar, so its shadow spills left (and slightly down)
/// onto it rather than radiating symmetrically. Offsets stay small
/// relative to the blur radius so this reads as soft ambient occlusion —
/// "this plane is a little higher" — not a hard directional cast.
#[derive(Debug, Clone, Copy)]
pub struct RecessShadow {
    pub color: Color,
    pub offset: Vector,
    pub blur_radius: f32,
}

impl RecessShadow {
    /// Backs `components::surfaces::RecessStyle::Soft` — a showcase-only QA
    /// control sample (Layout page `--variant 3`) predating the shipped
    /// `RecessStyle::Tint` default; kept for comparison.
    pub(crate) fn soft(dark_mode: bool) -> Self {
        Self {
            color: Color::from_rgba(0.0, 0.0, 0.0, if dark_mode { 0.30 } else { 0.16 }),
            offset: Vector::new(-4.0, 2.0),
            blur_radius: 36.0,
        }
    }

    /// Stronger/wider — backs `components::surfaces::RecessStyle::Wide`, a
    /// showcase-only QA control sample (Layout page `--variant 4`), for
    /// comparing against `soft`.
    pub(crate) fn wide(dark_mode: bool) -> Self {
        Self {
            color: Color::from_rgba(0.0, 0.0, 0.0, if dark_mode { 0.22 } else { 0.12 }),
            offset: Vector::new(-8.0, 4.0),
            blur_radius: 56.0,
        }
    }

    pub(crate) fn into_shadow(self) -> Shadow {
        Shadow {
            color: self.color,
            offset: self.offset,
            blur_radius: self.blur_radius,
        }
    }
}

/// The shipped recess-seam treatment — backs
/// `components::surfaces::RecessStyle::Tint`. Rather than a shadow cast by
/// a physically-higher neighbor, the recessed surface (sidebar/title slab)
/// darkens *itself*: a uniform, flat black layer composited between its
/// `Thin` glass and its content (nav items) — visionOS's "same glass,
/// slightly darker" recessed-region treatment, not a second material or a
/// falloff. No offset, no blur — just a flat alpha, which is also why it
/// sidesteps the `Soft`/`Wide` shadow styles' concave-corner artifact (see
/// CONTRIBUTING.md, "Materials and elevation"): there is no rectangle-shaped shadow quad to
/// mis-render at the seam's inner corner.
#[derive(Debug, Clone, Copy)]
pub struct RecessTint {
    /// Alpha (0.0..=1.0) of the black tint layer in dark mode.
    pub dark: f32,
    /// Alpha (0.0..=1.0) of the black tint layer in light mode.
    pub light: f32,
}

impl RecessTint {
    /// Shipped default: black at 8% alpha (dark) / 6% (light).
    pub const DEFAULT: Self = Self {
        dark: 0.08,
        light: 0.06,
    };

    pub(crate) fn color(self, dark_mode: bool) -> Color {
        Color::from_rgba(
            0.0,
            0.0,
            0.0,
            if dark_mode { self.dark } else { self.light },
        )
    }
}

/// Per-elevation shadow specs. One light direction everywhere: top-left.
/// Raised shadows fall downward (positive Y offset); `Recessed`/`Flat`
/// carry no shadow from this matrix — the recess seam's depth cue is a
/// [`RecessShadow`], resolved separately via [`Shadows::recess_shadow`]
/// and applied to the content plane, not the recessed surface itself.
pub struct Shadows;

impl Shadows {
    /// Resolves the `iced::Shadow` for a given elevation. Dark/light only
    /// affects `Raised` (contrast of the shadow against the backdrop);
    /// `Overlay`'s shadow is dark enough to hold in both modes.
    pub fn for_elevation(elevation: Elevation, dark_mode: bool) -> Shadow {
        match elevation {
            Elevation::Recessed | Elevation::Flat => Shadow::default(),
            Elevation::Raised => Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, if dark_mode { 0.28 } else { 0.16 }),
                offset: Vector::new(0.0, 6.0),
                blur_radius: 20.0,
            },
            Elevation::Overlay => Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.40),
                offset: Vector::new(0.0, 16.0),
                blur_radius: 48.0,
            },
        }
    }

    /// Resolves the real recess-seam shadow at the given strength, for the
    /// current theme mode. Apply this to the *content* plane's
    /// `container::Style.shadow` (QA-only — see the Layout page's own
    /// `recess_variant_mockup`) — never to the recessed surface, which
    /// stays shadow-free.
    pub fn recess_shadow(strength: RecessStrength, dark_mode: bool) -> Shadow {
        match strength {
            RecessStrength::Soft => RecessShadow::soft(dark_mode).into_shadow(),
            RecessStrength::Wide => RecessShadow::wide(dark_mode).into_shadow(),
        }
    }

    /// Resolves the shipped [`RecessTint`] color for the current theme
    /// mode. Apply this as a full-size background fill layered between the
    /// recessed surface's `Thin` glass and its content — see
    /// `components::surfaces::RecessStyle::Tint` and
    /// `internal::shading::recess_tint`.
    pub fn recess_tint(dark_mode: bool) -> Color {
        RecessTint::DEFAULT.color(dark_mode)
    }
}
