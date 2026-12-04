//! The sheet's panels: flush against the window edge, or floating as a card.

use super::SheetMaterial;
use crate::components::layout::{card_radius, ShellComposition};
use crate::glass::Role;
use crate::primitives::app_glass_panel;
use crate::theme::{Elevation, HyprnuxTheme, SurfaceLevel};
use crate::tokens::side_sheet as side_sheet_tokens;
use iced::widget::{container, Space};
use iced::{Background, Border, Color, Element, Length, Theme};

/// Internal body-independent instance key for the glass material's
/// backdrop shader (at most one sheet is ever visible at once).
const GLASS_INSTANCE_KEY: &str = "side-sheet";

/// Today's look: the `Thick` flat fill (or glass), square on the right.
pub(super) fn flush_panel<'a, Message: 'a>(
    sheet: Element<'a, Message>,
    material: SheetMaterial,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let radius = theme.radii_for(SurfaceLevel::Thick);
    let corners = flush_corners(theme);
    let shadow = side_sheet_tokens::sheet_shadow(theme.is_dark());
    match material {
        SheetMaterial::Opaque => {
            let fill = theme.surface_style(SurfaceLevel::Thick, Elevation::Flat);
            container(sheet)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |t: &Theme| {
                    let mut style = fill(t);
                    // Fully opaque, whatever the tier's glass alpha: the
                    // compositor only blurs what is behind the window, so a
                    // translucent panel would show the page underneath
                    // unblurred. See-through is `SheetMaterial::Glass`'s
                    // job (it blurs the page in-app).
                    if let Some(Background::Color(color)) = &mut style.background {
                        color.a = 1.0;
                    }
                    style.border.radius = corners;
                    style.shadow = shadow;
                    style
                })
                .into()
        }
        SheetMaterial::Glass => {
            let preset = theme.glass(Role::Dialog).with_corner_radius(radius);
            let glass = app_glass_panel(
                sheet,
                Length::Fill,
                Length::Fill,
                preset,
                GLASS_INSTANCE_KEY,
            );
            // Shadow-only wrapper: a quad with no fill still casts it.
            container(glass)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_t: &Theme| container::Style {
                    border: Border {
                        radius: left_radius(radius),
                        ..Border::default()
                    },
                    shadow,
                    ..Default::default()
                })
                .into()
        }
    }
}

/// The opaque Flush panel's corners: rounded on the left, square on the
/// right where it meets the window's edge in a `Flush` composition. In a
/// `Card`/`Panels` composition it meets the content card's rounded edge
/// instead, inside its gutter, so its right corners take that card's
/// radius.
pub(super) fn flush_corners(theme: &HyprnuxTheme) -> iced::border::Radius {
    let mut corners = left_radius(theme.radii_for(SurfaceLevel::Thick));
    if theme.shell_layout().1 != ShellComposition::Flush {
        let card = card_radius(theme);
        corners.top_right = card;
        corners.bottom_right = card;
    }
    corners
}

/// `Inspector`: an outer fill-less container casting the wide ambient
/// shadow around an inner card carrying the fill, the hairline border and
/// the tight contact shadow. With [`SheetMaterial::Glass`] the card's fill
/// is `app_glass_panel` (`Dialog` role, the card's radius), the hairline a
/// later stack layer over it (that function's doc), and the contact shadow
/// a fill-less quad under it: iced draws a quad's shadow only outside the
/// quad, so it never darkens the glass.
pub(super) fn floating_panel<'a, Message: 'a>(
    sheet: Element<'a, Message>,
    material: SheetMaterial,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let radius = floating_radius(theme);
    let border = theme.colors().border_subtle;
    let dark = theme.is_dark();
    let contact = side_sheet_tokens::contact_shadow(dark);
    let ambient = side_sheet_tokens::ambient_shadow(dark);

    let inner: Element<'a, Message> = match material {
        SheetMaterial::Opaque => {
            let fill = elevated_fill(theme);
            container(sheet)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_t: &Theme| container::Style {
                    background: Some(Background::Color(fill)),
                    border: Border {
                        color: border,
                        width: 1.0,
                        radius: radius.into(),
                    },
                    shadow: contact,
                    ..Default::default()
                })
                .into()
        }
        SheetMaterial::Glass => {
            let preset = theme.glass(Role::Dialog).with_corner_radius(radius);
            let glass = app_glass_panel(
                sheet,
                Length::Fill,
                Length::Fill,
                preset,
                GLASS_INSTANCE_KEY,
            );
            let hairline = container(Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_t: &Theme| container::Style {
                    border: Border {
                        color: border,
                        width: 1.0,
                        radius: radius.into(),
                    },
                    ..Default::default()
                });
            container(iced::widget::Stack::new().push(glass).push(hairline))
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_t: &Theme| container::Style {
                    border: Border {
                        radius: radius.into(),
                        ..Border::default()
                    },
                    shadow: contact,
                    ..Default::default()
                })
                .into()
        }
    };
    container(inner)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_t: &Theme| container::Style {
            border: Border {
                radius: radius.into(),
                ..Border::default()
            },
            shadow: ambient,
            ..Default::default()
        })
        .into()
}

/// The floating card's corner radius: concentric with the window's
/// (`Thick` tier) plus one small step.
fn floating_radius(theme: &HyprnuxTheme) -> f32 {
    theme.radii_for(SurfaceLevel::Thick) + theme.spacing().xs
}

/// One step lighter than the page in dark mode, near-white in light mode:
/// the `Thick` surface tint pushed toward white, always fully opaque. (The
/// crate has no dedicated elevated-fill token; `Elevation::Raised` only adds
/// a shadow.)
pub(super) fn elevated_fill(theme: &HyprnuxTheme) -> Color {
    let tint = theme.surface_tint_for(SurfaceLevel::Thick);
    let k = if theme.is_dark() {
        side_sheet_tokens::ELEVATED_LIFT_DARK
    } else {
        side_sheet_tokens::ELEVATED_LIFT_LIGHT
    };
    Color::from_rgb(
        tint.r + (1.0 - tint.r) * k,
        tint.g + (1.0 - tint.g) * k,
        tint.b + (1.0 - tint.b) * k,
    )
}

/// Radius square on the right edge, `r` on the left corners.
pub(super) fn left_radius(r: f32) -> iced::border::Radius {
    iced::border::Radius {
        top_left: r,
        top_right: 0.0,
        bottom_right: 0.0,
        bottom_left: r,
    }
}
