//! The raised secondary button (`SecondaryButtonStyle::Raised`): its
//! numbers, read by hyprnux-ui to draw it and by desktop-sync to hand the
//! same button to the GTK and Qt themes. A raised button is a pill (the
//! full radius) at the control's own height.

use crate::surface::SurfaceTier;

/// A soft black drop shadow, in logical px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ButtonShadow {
    /// How far down it falls.
    pub offset_y: f32,
    /// Its blur radius.
    pub blur: f32,
    /// Its black's alpha.
    pub alpha: f32,
}

/// How a raised secondary button is drawn in one mode: `fill`'s material,
/// lifted toward white by `lift` (dark mode, where the tier alone sinks
/// into the page), outlined by a hairline at `border_alpha` (white in dark
/// mode, black in light mode), over `shadow`; and how it answers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RaisedButton {
    pub fill: SurfaceTier,
    pub lift: f32,
    pub border_alpha: f32,
    pub shadow: ButtonShadow,
    /// Hovered: the fill mixed this much away from the page (toward white
    /// in dark mode, toward black in light mode).
    pub hover_mix: f32,
    /// Pressed: the fill mixed this much toward black, in both modes.
    pub pressed_mix: f32,
    /// Pressed: the shadow's alpha and offset both scaled by this.
    pub pressed_shadow_scale: f32,
    /// Disabled: the fill's alpha scaled by this, and no shadow.
    pub disabled_alpha: f32,
}

/// The states every raised button shares, in both modes.
const HOVER_MIX: f32 = 0.06;
const PRESSED_MIX: f32 = 0.08;
const PRESSED_SHADOW_SCALE: f32 = 0.5;
const DISABLED_ALPHA: f32 = 0.6;

/// The raised secondary button in dark or light mode.
pub const fn raised_button(dark: bool) -> RaisedButton {
    if dark {
        RaisedButton {
            fill: SurfaceTier::Regular,
            lift: 0.10,
            border_alpha: 0.12,
            shadow: ButtonShadow {
                offset_y: 2.0,
                blur: 8.0,
                alpha: 0.45,
            },
            hover_mix: HOVER_MIX,
            pressed_mix: PRESSED_MIX,
            pressed_shadow_scale: PRESSED_SHADOW_SCALE,
            disabled_alpha: DISABLED_ALPHA,
        }
    } else {
        RaisedButton {
            fill: SurfaceTier::Thin,
            lift: 0.0,
            border_alpha: 0.06,
            shadow: ButtonShadow {
                offset_y: 2.0,
                blur: 8.0,
                alpha: 0.16,
            },
            hover_mix: HOVER_MIX,
            pressed_mix: PRESSED_MIX,
            pressed_shadow_scale: PRESSED_SHADOW_SCALE,
            disabled_alpha: DISABLED_ALPHA,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dark mode lifts the fill and draws a clearer hairline than light
    /// mode, where the shadow alone lifts the pill off a light page.
    #[test]
    fn dark_mode_lifts_what_light_mode_leaves_to_the_shadow() {
        let (dark, light) = (raised_button(true), raised_button(false));
        assert!(dark.lift > 0.0 && light.lift == 0.0);
        assert!(dark.border_alpha > light.border_alpha);
        assert!(dark.shadow.alpha > light.shadow.alpha);
    }

    /// The states' numbers, pinned: GTK and Qt draw the same button from
    /// them, through desktop-sync.
    #[test]
    fn the_states_are_pinned_and_the_same_in_both_modes() {
        for dark in [true, false] {
            let raised = raised_button(dark);
            assert_eq!(raised.hover_mix, 0.06);
            assert_eq!(raised.pressed_mix, 0.08);
            assert_eq!(raised.pressed_shadow_scale, 0.5);
            assert_eq!(raised.disabled_alpha, 0.6);
        }
    }

    /// The shadow stays close and soft in both modes, so the pill reads at
    /// the control's height rather than taller.
    #[test]
    fn the_shadow_stays_close_to_the_button() {
        for dark in [true, false] {
            let shadow = raised_button(dark).shadow;
            assert!(shadow.offset_y <= 3.0 && shadow.blur <= 10.0, "{shadow:?}");
            assert!((0.0..=1.0).contains(&shadow.alpha));
        }
    }
}
