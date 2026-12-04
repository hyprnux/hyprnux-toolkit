//! Bit-for-bit port of `hyprnux-shell/services/Appearance.qml`'s accent
//! derivation math (`_darkenHex`/`_withContrast`/`_contrastRatio`, and the
//! `relativeLuminance`/`linearizeChannel` helpers of
//! `services/theme/ContrastMath.js` they build on), so a
//! raw `appearance.accentColor` hex produces byte-identical `accent`/
//! `accentStrong` colors in every `hyprnux-ui` app as it does in the shell
//! itself. It lives here so a non-`iced` tool (`hyprnux-desktop-sync`, later
//! a portal daemon) can reproduce the same colors without linking `iced`;
//! `hyprnux-ui`'s own `tokens::accent` module re-wraps every function here
//! with `iced::Color` in/out signatures. See
//! [`crate::color::semantic::SemanticColors::resolve_for`] for how this
//! feeds the semantic palette.
//!
//! Contrast is measured with [`Rgba::contrast_ratio`], the shell's own
//! formula, so these colors match the shell's rendered pixels.

use super::Rgba;

/// Darkens an opaque color toward black by `factor` (`0.0..=1.0`), matching
/// `Appearance.qml`'s `_darkenHex` — there applied to a freshly-parsed hex
/// string, here to an already-parsed [`Rgba`]; same per-channel
/// `c * (1.0 - factor)` step, alpha carried through unchanged. Used for the
/// dark-mode-authored `accentColor` in light mode (`factor = 0.15`) — see
/// `Appearance.qml`'s `accent` property.
pub fn darken(c: Rgba, factor: f32) -> Rgba {
    Rgba {
        r: c.r * (1.0 - factor),
        g: c.g * (1.0 - factor),
        b: c.b * (1.0 - factor),
        a: c.a,
    }
}

/// Moves `background` toward black or white until `text` on it reaches
/// `target` WCAG contrast, unchanged if it already does. Matches
/// `Appearance.qml`'s `_withContrast` bit-for-bit: the same direction rule
/// (toward black when `text`'s relative luminance is `> 0.5`, else toward
/// white), the same 12-iteration binary search over `t in [0, 1]`, and it
/// perturbs RGB only — `background`'s own alpha is carried through
/// unchanged, matching the QML `mix()` closure's `background.a`. Used to
/// derive `accentStrong` (target `4.7`, the fill behind `text_on_accent`
/// labels) from `accent`.
pub fn with_contrast(background: Rgba, text: Rgba, target: f32) -> Rgba {
    if background.contrast_ratio(&text) >= target {
        return background;
    }
    let pole = if text.relative_luminance() > 0.5 {
        Rgba::from_rgb(0.0, 0.0, 0.0)
    } else {
        Rgba::from_rgb(1.0, 1.0, 1.0)
    };
    search_toward(background, pole, text, target)
}

/// [`with_contrast`], but mixing toward `toward` instead of black or white,
/// so the result keeps `toward`'s hue and saturation. If `toward` itself
/// misses `target`, returns `with_contrast(toward, text, target)`. Matches
/// the shell's `ContrastMath.withContrastToward`. Used for the dark-mode
/// accent of a wallpaper palette: its pastel `primary` mixed toward
/// the vivid light-scheme `primary` until white text on it reads.
pub fn with_contrast_toward(background: Rgba, toward: Rgba, text: Rgba, target: f32) -> Rgba {
    if background.contrast_ratio(&text) >= target {
        return background;
    }
    if toward.contrast_ratio(&text) < target {
        return with_contrast(toward, text, target);
    }
    search_toward(background, toward, text, target)
}

/// WCAG 1.4.11's floor for a graphical object against what is behind it.
pub const GRAPHIC_MIN: f32 = 3.0;

/// What [`for_graphic`] moves a tone to when it misses [`GRAPHIC_MIN`]: the
/// floor plus the margin an 8-bit color eats (the way `accentStrong`'s
/// `4.7` sits over a bare `4.5`).
pub const GRAPHIC_TARGET: f32 = 3.2;

/// `tone` as a **graphic** (an arc, a ridge, a dot) on `surface`: `tone`
/// itself when it already reaches [`GRAPHIC_MIN`] against it, else moved
/// toward black (a light `surface`) or white (a dark one) just far enough to
/// reach [`GRAPHIC_TARGET`] ([`with_contrast`]). Mixing toward black or
/// white keeps the hue, so a darkened `warning` is still amber. Both
/// colors opaque. Derives `SemanticColors::accent_graphic` and the
/// `success`/`warning`/`danger` `_strong` tones.
pub fn for_graphic(tone: Rgba, surface: Rgba) -> Rgba {
    if tone.contrast_ratio(&surface) >= GRAPHIC_MIN {
        tone
    } else {
        with_contrast(tone, surface, GRAPHIC_TARGET)
    }
}

/// The shared 12-iteration binary search over `t in [0, 1]` of
/// `background + (toward - background) * t`, RGB only, `background`'s alpha
/// kept. Returns the first passing `t`'s color.
fn search_toward(background: Rgba, toward: Rgba, text: Rgba, target: f32) -> Rgba {
    let mix = |t: f32| Rgba {
        r: background.r + (toward.r - background.r) * t,
        g: background.g + (toward.g - background.g) * t,
        b: background.b + (toward.b - background.b) * t,
        a: background.a,
    };
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..12 {
        let mid = (lo + hi) / 2.0;
        if mix(mid).contrast_ratio(&text) >= target {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    mix(hi)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tolerance for comparing against vectors computed independently in
    /// Python from the same math (`f64`, vs. this module's `f32`) — see this
    /// module's doc for why the constants must match the shell's exactly.
    const EPS: f32 = 1e-4;

    fn assert_close(a: Rgba, b: (f32, f32, f32)) {
        assert!((a.r - b.0).abs() < EPS, "r: {} vs {}", a.r, b.0);
        assert!((a.g - b.1).abs() < EPS, "g: {} vs {}", a.g, b.1);
        assert!((a.b - b.2).abs() < EPS, "b: {} vs {}", a.b, b.2);
    }

    /// Shipped default `appearance.accentColor` (`#4D8FEB`), darkened by the
    /// shell's own light-mode factor — vector computed by re-running
    /// `Appearance.qml`'s exact `_darkenHex` steps in Python.
    #[test]
    fn darken_matches_qml_default_accent_light_mode() {
        let default_accent = Rgba::from_rgb8(0x4D, 0x8F, 0xEB);
        let darkened = darken(default_accent, 0.15);
        assert_close(darkened, (0.256_666_7, 0.476_666_7, 0.783_333_3));
    }

    #[test]
    fn darken_by_zero_is_identity() {
        let c = Rgba::from_rgb8(0x4D, 0x8F, 0xEB);
        assert_close(darken(c, 0.0), (c.r, c.g, c.b));
    }

    #[test]
    fn darken_by_one_is_black() {
        let c = Rgba::from_rgb8(0x4D, 0x8F, 0xEB);
        assert_close(darken(c, 1.0), (0.0, 0.0, 0.0));
    }

    /// `accentStrong` for the shipped default accent in dark mode (raw,
    /// undarkened `#4D8FEB`) against white `text_on_accent`, target `4.7` —
    /// vector computed by re-running `_withContrast`'s exact binary search
    /// in Python.
    #[test]
    fn with_contrast_matches_qml_default_accent_dark_mode() {
        let accent = Rgba::from_rgb8(0x4D, 0x8F, 0xEB);
        let white = Rgba::from_rgb(1.0, 1.0, 1.0);
        let strong = with_contrast(accent, white, 4.7);
        assert_close(strong, (0.245_343_1, 0.455_637_3, 0.748_774_5));
        assert!(strong.contrast_ratio(&white) >= 4.7);
    }

    /// Same default accent, already darkened for light mode — the two
    /// starting points converge to (almost) the same `accentStrong`, since
    /// `_withContrast` only cares about reaching the target ratio.
    #[test]
    fn with_contrast_matches_qml_default_accent_light_mode() {
        let accent = darken(Rgba::from_rgb8(0x4D, 0x8F, 0xEB), 0.15);
        let white = Rgba::from_rgb(1.0, 1.0, 1.0);
        let strong = with_contrast(accent, white, 4.7);
        assert_close(strong, (0.245_324_7, 0.455_603, 0.748_718_3));
        assert!(strong.contrast_ratio(&white) >= 4.7);
    }

    /// A background that already clears the target contrast is returned
    /// completely unchanged (the early return in both the QML and this
    /// port), not merely "close enough" after a no-op binary search.
    #[test]
    fn with_contrast_is_identity_when_already_passing() {
        let near_black = Rgba::from_rgb(0.05, 0.05, 0.05);
        let white = Rgba::from_rgb(1.0, 1.0, 1.0);
        assert_eq!(with_contrast(near_black, white, 4.5), near_black);
    }

    /// Moving toward white (dark `text`, `toward == 1.0`) — vector computed
    /// in Python from the same math.
    #[test]
    fn with_contrast_moves_toward_white_for_dark_text() {
        let bg = Rgba::from_rgb(0.1, 0.1, 0.1);
        let black = Rgba::from_rgb(0.0, 0.0, 0.0);
        let lightened = with_contrast(bg, black, 4.5);
        assert_close(lightened, (0.455_517_6, 0.455_517_6, 0.455_517_6));
        assert!(lightened.contrast_ratio(&black) >= 4.5);
    }

    /// Both shipped token defaults (`SemanticColors::dark()`/`light_tuned()`'s
    /// own `accent` literals) already clear `4.7` against white
    /// `text_on_accent` — `accent_strong` must equal `accent` exactly for
    /// both, so the shipped look is pixel-identical with no override set
    /// (see `semantic::SemanticColors::resolve_for`'s doc).
    #[test]
    fn token_defaults_already_clear_accent_strong_target() {
        let white = Rgba::from_rgb(1.0, 1.0, 1.0);
        let dark_accent = Rgba {
            r: 0.12,
            g: 0.34,
            b: 0.78,
            a: 1.0,
        };
        assert_eq!(with_contrast(dark_accent, white, 4.7), dark_accent);

        let light_accent = Rgba {
            r: 0.20,
            g: 0.44,
            b: 0.82,
            a: 1.0,
        };
        assert_eq!(with_contrast(light_accent, white, 4.7), light_accent);
    }

    /// A tone that already reads as a graphic is returned unchanged, so a
    /// shipped tone keeps its look wherever it clears 3:1.
    #[test]
    fn for_graphic_is_identity_when_already_passing() {
        let navy = Rgba::from_rgb(0.05, 0.10, 0.40);
        let paper = Rgba::from_rgb(0.92, 0.94, 0.98);
        assert!(navy.contrast_ratio(&paper) >= GRAPHIC_MIN);
        assert_eq!(for_graphic(navy, paper), navy);
    }

    /// A pale tone on a light surface darkens, a dark one on a dark surface
    /// lightens, each just past the floor and keeping its hue.
    #[test]
    fn for_graphic_moves_away_from_the_surface_keeping_the_hue() {
        let paper = Rgba::from_rgb(0.92, 0.94, 0.98);
        let amber = Rgba::from_rgb(0.82, 0.60, 0.08);
        let darker = for_graphic(amber, paper);
        assert!(darker.relative_luminance() < amber.relative_luminance());
        assert!(darker.contrast_ratio(&paper) >= GRAPHIC_TARGET);
        assert!(darker.contrast_ratio(&paper) < GRAPHIC_TARGET + 0.1);
        assert_same_hue(amber, darker);

        let ink = Rgba::from_rgb(0.08, 0.08, 0.14);
        let blue = Rgba::from_rgb(0.12, 0.34, 0.78);
        let lighter = for_graphic(blue, ink);
        assert!(lighter.relative_luminance() > blue.relative_luminance());
        assert!(lighter.contrast_ratio(&ink) >= GRAPHIC_TARGET);
        assert!(lighter.contrast_ratio(&ink) < GRAPHIC_TARGET + 0.1);
        assert_same_hue(blue, lighter);
    }

    /// Mixing toward black or white leaves the ratios between the channel
    /// gaps alone, which is what keeps the hue.
    fn assert_same_hue(a: Rgba, b: Rgba) {
        let hue = |c: Rgba| {
            let max = c.r.max(c.g).max(c.b);
            let min = c.r.min(c.g).min(c.b);
            let d = max - min;
            if max == c.r {
                ((c.g - c.b) / d).rem_euclid(6.0)
            } else if max == c.g {
                (c.b - c.r) / d + 2.0
            } else {
                (c.r - c.g) / d + 4.0
            }
        };
        assert!((hue(a) - hue(b)).abs() < 1e-3, "{} vs {}", hue(a), hue(b));
    }

    /// Runs `docs/accent-vectors.json` (generated by `docs/accent-vectors.py`
    /// in float64, shared with the shell's ContrastMath tests) against
    /// [`with_contrast`] and [`with_contrast_toward`]. The vectors file must
    /// stay byte-identical: `hyprnux-shell` keeps a verbatim copy, compared
    /// by diff when the shell's design tokens are synced.
    #[test]
    fn accent_vectors_match_expected() {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct VectorFile {
            with_contrast: Vec<WithContrast>,
            with_contrast_toward: Vec<WithContrastToward>,
        }
        #[derive(serde::Deserialize)]
        struct WithContrast {
            name: String,
            background: String,
            text: [f32; 3],
            target: f32,
            expected: (f32, f32, f32),
        }
        #[derive(serde::Deserialize)]
        struct WithContrastToward {
            name: String,
            background: String,
            toward: String,
            text: [f32; 3],
            target: f32,
            expected: (f32, f32, f32),
        }

        let hex = |h: &str| Rgba::parse_hex(h).expect("vector hex color");
        let rgb = |c: [f32; 3]| Rgba::from_rgb(c[0], c[1], c[2]);
        let file: VectorFile = serde_json::from_str(include_str!("../../docs/accent-vectors.json"))
            .expect("accent-vectors.json is valid JSON");

        for v in file.with_contrast {
            let got = with_contrast(hex(&v.background), rgb(v.text), v.target);
            assert_close_tolerance(got, v.expected, 5e-4, &v.name);
        }
        for v in file.with_contrast_toward {
            let got =
                with_contrast_toward(hex(&v.background), hex(&v.toward), rgb(v.text), v.target);
            assert_close_tolerance(got, v.expected, 5e-4, &v.name);
        }
    }

    fn assert_close_tolerance(a: Rgba, b: (f32, f32, f32), eps: f32, name: &str) {
        assert!(
            (a.r - b.0).abs() < eps && (a.g - b.1).abs() < eps && (a.b - b.2).abs() < eps,
            "{name}: ({}, {}, {}) vs {b:?}",
            a.r,
            a.g,
            a.b
        );
    }
}
