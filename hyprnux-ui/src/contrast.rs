//! WCAG contrast auditing, split across the two `theme::MaterialMode`s.
//!
//! `audit_theme` covers `MaterialMode::Opaque` — the fallback/
//! `reduce_transparency`/`increase_contrast` table. There is no formal WCAG
//! method for text over a translucent, unknown backdrop, and the accepted
//! mitigation is a verified worst-case composite against a solid backplate
//! — the tier's `SurfaceLevel::opaque_floor` color *is* that backplate, and
//! every pairing here is a hard, asserted guarantee (see this module's
//! tests).
//!
//! `audit_glass` covers `MaterialMode::Glass` — the [`GlassIntensity`]
//! tables. Those alphas are screenshot-tuned starting points (see
//! `tokens::glass`'s module doc), not derived from a contrast requirement,
//! so this module makes a narrower promise for them: see `audit_glass`'s
//! own doc for exactly what is and isn't asserted.

use iced::Color;

use crate::appearance::{to_rgba, ContrastVerdict};

use crate::theme::{GlassIntensity, HyprnuxTheme, SurfaceLevel};

/// One text-role × tier × backdrop measurement against the `Opaque`
/// fallback table.
#[derive(Debug, Clone, Copy)]
pub struct AuditEntry {
    /// The text role's name, e.g. `"text_primary"`.
    pub role: &'static str,
    /// The material tier the role was composited over. `text_on_accent` has
    /// no tier — it is composited directly over `accent` — and reports
    /// `SurfaceLevel::Base` here as a placeholder; check `backdrop` instead.
    pub tier: SurfaceLevel,
    /// The worst-case backdrop the tier itself was composited over before
    /// the text color was measured against it: `"black"`, `"mid_gray"`,
    /// `"white"`, or `"accent"` for the `text_on_accent` pairing.
    pub backdrop: &'static str,
    /// The measured WCAG contrast ratio.
    pub ratio: f32,
    /// The ratio this pairing must clear: AA's 4.5:1, or AA-large's 3:1
    /// for the one documented exception (see `required_ratio`).
    pub required: f32,
    /// Whether `ratio` clears `required`.
    pub pass: bool,
}

/// One text-role × tier × backdrop measurement against a [`GlassIntensity`]
/// table. See [`audit_glass`]'s doc for what `asserted` means.
#[derive(Debug, Clone, Copy)]
pub struct GlassAuditEntry {
    pub role: &'static str,
    pub tier: SurfaceLevel,
    pub backdrop: &'static str,
    /// The tier's raw glass tint alpha this measurement used.
    pub alpha: f32,
    pub ratio: f32,
    /// `true` only for `role == "text_primary"` and `backdrop ==
    /// "mid_gray"` — the one pairing this module's test suite hard-asserts
    /// for every tier/intensity/mode. Every other entry is informational:
    /// still graded against a threshold for the showcase's PASS/FAIL
    /// column, but not a build-breaking guarantee.
    pub asserted: bool,
    pub pass: bool,
}

/// WCAG relative luminance of an sRGB color (ignores alpha — composite
/// first if the color isn't already opaque):
/// [`hyprnux_appearance::color::Rgba::relative_luminance`], the one
/// luminance every Hyprnux crate uses.
pub fn relative_luminance(c: Color) -> f32 {
    to_rgba(c).relative_luminance()
}

/// WCAG contrast ratio between two opaque colors: `(L1 + 0.05) / (L2 + 0.05)`
/// with `L1` the lighter of the two. Always `>= 1.0`. See
/// [`hyprnux_appearance::color::Rgba::contrast_ratio`].
pub fn contrast_ratio(fg: Color, bg: Color) -> f32 {
    to_rgba(fg).contrast_ratio(&to_rgba(bg))
}

/// Alpha-composites `over` on top of `under`: standard "source-over"
/// compositing. Over an opaque `under` the result is opaque; over a
/// translucent one it keeps the combined alpha.
pub fn composite(over: Color, under: Color) -> Color {
    let a = over.a + under.a * (1.0 - over.a);
    if a <= 0.0 {
        return Color::TRANSPARENT;
    }
    let mix = |o: f32, u: f32| (o * over.a + u * under.a * (1.0 - over.a)) / a;
    Color {
        r: mix(over.r, under.r),
        g: mix(over.g, under.g),
        b: mix(over.b, under.b),
        a: a.min(1.0),
    }
}

const BACKDROPS: [(&str, Color); 3] = [
    ("black", Color::BLACK),
    (
        "mid_gray",
        Color {
            r: 0.5,
            g: 0.5,
            b: 0.5,
            a: 1.0,
        },
    ),
    ("white", Color::WHITE),
];

const TIERS: [SurfaceLevel; 4] = [
    SurfaceLevel::Thin,
    SurfaceLevel::Regular,
    SurfaceLevel::Thick,
    SurfaceLevel::Base,
];

/// WCAG's AA floor for body text.
const AA_TEXT: f32 = 4.5;
/// WCAG's AA floor for large text (AA-large).
const AA_LARGE: f32 = 3.0;
/// WCAG's AAA floor for body text.
const AAA_TEXT: f32 = 7.0;
/// WCAG's AAA floor for large text.
const AAA_LARGE: f32 = 4.5;

/// Required ratio for a role/tier/backdrop pairing against the `Opaque`
/// fallback table.
///
/// `text_tertiary` on `Thin` is the one documented exception: it's allowed
/// to drop to AA-large (`3.0:1`) instead of full AA, since `text_tertiary`
/// is metadata-weight text that in practice never actually ships on `Thin`
/// (see `SemanticColors::text_tertiary`'s docs) — this audits the pairing
/// anyway rather than skipping it.
fn required_ratio(role: &str, tier: SurfaceLevel) -> f32 {
    if role == "text_tertiary" && tier == SurfaceLevel::Thin {
        AA_LARGE
    } else {
        AA_TEXT
    }
}

fn opaque_tier_color(tier: SurfaceLevel, dark_mode: bool, increase_contrast: bool) -> Color {
    let floor = tier.opaque_floor(dark_mode);
    let alpha = if increase_contrast {
        (floor + 0.10).min(0.97)
    } else {
        floor
    };
    let tint = crate::internal::colors::glass_tint(dark_mode);
    Color {
        r: tint.r,
        g: tint.g,
        b: tint.b,
        a: alpha,
    }
}

/// Audits every text role × text-bearing tier × worst-case backdrop against
/// the `MaterialMode::Opaque` fallback table, for the given theme's current
/// dark/light mode and `increase_contrast` setting. This is the hard AA
/// guarantee — see this module's tests.
pub fn audit_theme(theme: &HyprnuxTheme) -> Vec<AuditEntry> {
    let dark = theme.is_dark();
    let increase_contrast = theme.increase_contrast();
    let colors = *theme.colors();

    let mut entries = Vec::new();

    let roles: [(&'static str, Color); 4] = [
        ("text_primary", colors.text_primary),
        ("text_secondary", colors.text_secondary),
        ("text_tertiary", colors.text_tertiary),
        ("text_mono", colors.text_mono),
    ];

    for &(role, color) in &roles {
        for tier in TIERS {
            let surface = opaque_tier_color(tier, dark, increase_contrast);
            for &(backdrop_name, backdrop_color) in &BACKDROPS {
                let effective_surface = composite(surface, backdrop_color);
                let ratio = contrast_ratio(color, effective_surface);
                let threshold = required_ratio(role, tier);
                entries.push(AuditEntry {
                    role,
                    tier,
                    backdrop: backdrop_name,
                    ratio,
                    required: threshold,
                    pass: ratio >= threshold,
                });
            }
        }
    }

    // text_on_accent is never composited over a tier — it sits directly on
    // a filled accent button/badge, which is itself opaque. Audited against
    // `accent_strong` (not plain `accent`): that's the fill this text role
    // actually renders on (`ButtonVariant::Primary`'s base — see
    // `HyprnuxTheme::button_style`), derived specifically so this pairing
    // clears WCAG regardless of what `HyprnuxTheme::set_accent` overrides
    // `accent` to.
    let on_accent_ratio = contrast_ratio(colors.text_on_accent, colors.accent_strong);
    entries.push(AuditEntry {
        role: "text_on_accent",
        tier: SurfaceLevel::Base,
        backdrop: "accent_strong",
        ratio: on_accent_ratio,
        required: AA_TEXT,
        pass: on_accent_ratio >= AA_TEXT,
    });

    entries
}

/// Grading threshold for a `Glass`-mode report row. Only used for the
/// PASS/FAIL column — see [`GlassAuditEntry::asserted`] for what's actually
/// enforced.
fn glass_required_ratio(role: &str) -> f32 {
    // AA-large (3:1): a glass tier's text is either icon+label chrome
    // (`Thin`) or sits over a compositor-blurred, content-dependent
    // backdrop — neither is the flat worst-case field the `Opaque` table's
    // full-AA (4.5:1) bar is calibrated against.
    if role == "text_primary" || role == "text_tertiary" {
        AA_LARGE
    } else {
        AA_TEXT
    }
}

/// Audits every text role × text-bearing tier × worst-case backdrop against
/// a [`GlassIntensity`] table, for the given theme's current dark/light
/// mode.
///
/// Unlike [`audit_theme`], this does **not** assert every pairing. The
/// glass alpha tables are screenshot-tuned starting points against the real
/// hyprglass plugin (see `tokens::glass`'s module doc) — the distro author
/// picks the shipped intensity by eye, not by raising alphas until this
/// suite goes green. Only `text_primary` over `mid_gray` is hard-asserted
/// (`GlassAuditEntry::asserted`), because a blurred desktop backdrop of any
/// well-composed wallpaper trends toward a mid-tone — blur is a local
/// average, and averaging pulls extremes toward the mean — so `mid_gray` is
/// the one composite treated as "what glass actually sits on in practice".
/// `black`/`white` are still measured and reported (the showcase's Tokens
/// page shows all three) because a stark, unblurred, or no-compositor-blur
/// desktop can still produce them; when it does, the fix is
/// `increase_contrast` or `text_backplate`, never re-tuning this table.
pub fn audit_glass(theme: &HyprnuxTheme, intensity: GlassIntensity) -> Vec<GlassAuditEntry> {
    let dark = theme.is_dark();
    let colors = *theme.colors();
    let tint = crate::internal::colors::glass_tint(dark);

    let roles: [(&'static str, Color); 4] = [
        ("text_primary", colors.text_primary),
        ("text_secondary", colors.text_secondary),
        ("text_tertiary", colors.text_tertiary),
        ("text_mono", colors.text_mono),
    ];

    let mut entries = Vec::new();
    for tier in TIERS {
        let alpha = tier.glass_alpha(dark, intensity);
        let surface = Color {
            r: tint.r,
            g: tint.g,
            b: tint.b,
            a: alpha,
        };
        for &(role, color) in &roles {
            for &(backdrop_name, backdrop_color) in &BACKDROPS {
                let effective_surface = composite(surface, backdrop_color);
                let ratio = contrast_ratio(color, effective_surface);
                let threshold = glass_required_ratio(role);
                let asserted = role == "text_primary" && backdrop_name == "mid_gray";
                entries.push(GlassAuditEntry {
                    role,
                    tier,
                    backdrop: backdrop_name,
                    alpha,
                    ratio,
                    asserted,
                    pass: ratio >= threshold,
                });
            }
        }
    }

    entries
}

/// Convenience: only the failing entries, for a compact QA readout.
pub fn failures(entries: &[AuditEntry]) -> Vec<&AuditEntry> {
    entries.iter().filter(|e| !e.pass).collect()
}

/// The theme's contrast score from [`audit_theme`]: the verdict and the
/// ratio that explains it. What
/// `appearance::publish_contrast` writes (the ratio cut down to one
/// decimal), for a reader that formats the number for its region and
/// words the verdict in its language. See [`headline_ratio`] and
/// [`verdict`].
pub fn score(theme: &HyprnuxTheme) -> (f32, ContrastVerdict) {
    let entries = audit_theme(theme);
    let verdict = verdict(&entries);
    (headline_ratio(&entries, verdict), verdict)
}

/// The ratio shown with `verdict`. On a fail, the worst failing entry's.
/// Otherwise the worst among the entries held to full AA, so an AA score
/// never reads under the AA bar: the AA-large exception, text that does
/// not ship (see `required_ratio`), counts toward the verdict but not
/// toward the number. Every entry's worst when none qualifies.
fn headline_ratio(entries: &[AuditEntry], verdict: ContrastVerdict) -> f32 {
    let counts = |e: &&AuditEntry| match verdict {
        ContrastVerdict::Fail => !e.pass,
        ContrastVerdict::Aa | ContrastVerdict::Aaa => e.required >= AA_TEXT,
    };
    let worst = |filtered: bool| {
        entries
            .iter()
            .filter(|e| !filtered || counts(e))
            .map(|e| e.ratio)
            .min_by(f32::total_cmp)
    };
    worst(true)
        .or_else(|| worst(false))
        .expect("audit_theme always returns at least one entry")
}

/// A fail when one entry misses its floor; AAA when each reaches WCAG's
/// AAA floor for its kind of text ([`aaa_floor`]); else AA.
fn verdict(entries: &[AuditEntry]) -> ContrastVerdict {
    if entries.iter().any(|e| !e.pass) {
        ContrastVerdict::Fail
    } else if entries.iter().all(|e| e.ratio >= aaa_floor(e.required)) {
        ContrastVerdict::Aaa
    } else {
        ContrastVerdict::Aa
    }
}

/// WCAG's AAA floor for a pairing whose AA floor is `required`.
fn aaa_floor(required: f32) -> f32 {
    if required < AA_TEXT {
        AAA_LARGE
    } else {
        AAA_TEXT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An entry measured at `ratio`, held to `required`.
    fn entry(ratio: f32, required: f32) -> AuditEntry {
        AuditEntry {
            role: "text_primary",
            tier: SurfaceLevel::Regular,
            backdrop: "black",
            ratio,
            required,
            pass: ratio >= required,
        }
    }

    /// A fail once one entry misses its floor; AAA when each reaches its
    /// own AAA floor (7:1 body text, 4.5:1 large text); else AA.
    #[test]
    fn the_verdict_follows_every_floor() {
        assert_eq!(verdict(&[entry(7.0, AA_TEXT)]), ContrastVerdict::Aaa);
        assert_eq!(
            verdict(&[entry(7.0, AA_TEXT), entry(4.5, AA_LARGE)]),
            ContrastVerdict::Aaa
        );
        assert_eq!(
            verdict(&[entry(7.0, AA_TEXT), entry(4.4, AA_LARGE)]),
            ContrastVerdict::Aa
        );
        assert_eq!(verdict(&[entry(6.9, AA_TEXT)]), ContrastVerdict::Aa);
        assert_eq!(
            verdict(&[entry(9.0, AA_TEXT), entry(3.2, AA_LARGE)]),
            ContrastVerdict::Aa
        );
        assert_eq!(
            verdict(&[entry(9.0, AA_TEXT), entry(2.9, AA_LARGE)]),
            ContrastVerdict::Fail
        );
        assert_eq!(verdict(&[entry(4.4, AA_TEXT)]), ContrastVerdict::Fail);
    }

    /// The score of these entries.
    fn scored(entries: &[AuditEntry]) -> (f32, ContrastVerdict) {
        let verdict = verdict(entries);
        (headline_ratio(entries, verdict), verdict)
    }

    /// A passing number is the worst of the text held to full AA, the
    /// AA-large exception counting only when nothing else is measured; a
    /// failing one is the worst failing entry's.
    #[test]
    fn the_ratio_explains_the_verdict() {
        let aa = ContrastVerdict::Aa;
        let fail = ContrastVerdict::Fail;
        assert_eq!(
            scored(&[entry(5.0, AA_TEXT), entry(3.8, AA_LARGE)]),
            (5.0, aa)
        );
        assert_eq!(
            scored(&[entry(5.0, AA_TEXT), entry(4.6, AA_TEXT)]),
            (4.6, aa)
        );
        assert_eq!(scored(&[entry(3.8, AA_LARGE)]), (3.8, aa));
        assert_eq!(
            scored(&[entry(9.0, AA_TEXT), entry(2.9, AA_LARGE)]),
            (2.9, fail)
        );
        assert_eq!(
            scored(&[entry(4.4, AA_TEXT), entry(2.9, AA_LARGE)]),
            (2.9, fail)
        );
        assert_eq!(
            scored(&[entry(4.4, AA_TEXT), entry(3.5, AA_LARGE)]),
            (4.4, fail)
        );
    }

    /// In every shipped theme, an AA or AAA score never shows a ratio
    /// under the AA bar.
    #[test]
    fn a_passing_score_never_reads_under_aa() {
        for theme in themes() {
            let (ratio, verdict) = score(&theme);
            if verdict != ContrastVerdict::Fail {
                assert!(ratio >= AA_TEXT, "dark={} {ratio}", theme.is_dark());
            }
        }
    }

    /// The placeholder ink (`text_disabled`) is dimmer than every
    /// audited text role on purpose, but must still read as text: at least
    /// AA-large (3:1) on a text field's `Thick` opaque fallback over every
    /// worst-case backdrop, in both modes.
    #[test]
    fn placeholder_ink_stays_readable_on_a_thick_field() {
        for dark in [true, false] {
            let mut theme = HyprnuxTheme::new(false);
            theme.set_dark(dark);
            let ink = theme.placeholder_ink();
            for (name, backdrop) in BACKDROPS {
                let field = composite(
                    opaque_tier_color(SurfaceLevel::Thick, dark, false),
                    backdrop,
                );
                let ratio = contrast_ratio(ink, field);
                assert!(ratio >= 3.0, "dark={dark} backdrop={name}: {ratio:.2}:1");
            }
        }
    }

    fn themes() -> Vec<HyprnuxTheme> {
        let mut out = Vec::new();
        for has_blur in [true, false] {
            for dark in [true, false] {
                for contrast in [false, true] {
                    let mut t = HyprnuxTheme::new(has_blur);
                    t.set_dark(dark);
                    t.set_increase_contrast(contrast);
                    out.push(t);
                }
            }
        }
        out
    }

    #[test]
    fn opaque_floor_clears_aa_everywhere_except_documented_tertiary_thin_exception() {
        for theme in themes() {
            let entries = audit_theme(&theme);
            for e in &entries {
                assert!(
                    e.pass,
                    "OPAQUE fail: role={} tier={:?} backdrop={} ratio={:.2} dark={} contrast={}",
                    e.role,
                    e.tier,
                    e.backdrop,
                    e.ratio,
                    theme.is_dark(),
                    theme.increase_contrast()
                );
            }
        }
    }

    #[test]
    fn text_on_accent_clears_aa() {
        for theme in themes() {
            let entries = audit_theme(&theme);
            let e = entries
                .iter()
                .find(|e| e.role == "text_on_accent")
                .expect("text_on_accent entry present");
            assert!(e.pass, "text_on_accent ratio={:.2}", e.ratio);
        }
    }

    /// `text_on_accent` still clears AA even once `HyprnuxTheme::set_accent`
    /// overrides `accent` to a color chosen with no regard for contrast — the
    /// audit is scoring `accent_strong` (derived specifically for this
    /// pairing), not the raw, un-adjusted `accent` a user might pick.
    #[test]
    fn text_on_accent_clears_aa_after_a_poor_contrast_accent_override() {
        for dark in [true, false] {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            theme.set_accent(Some("#FFEE33"));
            let entries = audit_theme(&theme);
            let e = entries
                .iter()
                .find(|e| e.role == "text_on_accent")
                .expect("text_on_accent entry present");
            assert!(e.pass, "text_on_accent ratio={:.2} dark={dark}", e.ratio);
        }
    }

    /// The one hard guarantee `Glass` mode makes, across every tier,
    /// [`GlassIntensity`] and dark/light mode: `text_primary` stays
    /// AA-large over a mid-gray (post-blur-average) backdrop. See
    /// `audit_glass`'s doc for why this is the only asserted pairing.
    #[test]
    fn glass_text_primary_clears_aa_large_over_mid_gray_every_intensity_and_mode() {
        for dark in [true, false] {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            for intensity in [
                GlassIntensity::Transparent,
                GlassIntensity::Clear,
                GlassIntensity::Regular,
                GlassIntensity::Frosted,
            ] {
                let entries = audit_glass(&theme, intensity);
                for e in entries.iter().filter(|e| e.asserted) {
                    assert!(
                        e.pass,
                        "GLASS fail: tier={:?} intensity={:?} ratio={:.2} dark={}",
                        e.tier, intensity, e.ratio, dark
                    );
                }
            }
        }
    }

    #[test]
    fn relative_luminance_matches_known_values() {
        assert!((relative_luminance(Color::BLACK) - 0.0).abs() < 1e-6);
        assert!((relative_luminance(Color::WHITE) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn contrast_ratio_black_on_white_is_21() {
        let ratio = contrast_ratio(Color::BLACK, Color::WHITE);
        assert!((ratio - 21.0).abs() < 0.01, "ratio={ratio}");
    }

    /// `toggle_track_off` (`tokens::colors::SemanticColors`) is a non-text
    /// UI component color, so it's held to the WCAG *non-text* floor
    /// (3:1), not the 4.5:1 text floor. This covers `MaterialMode::Opaque`
    /// only — used with `reduce_transparency`, `increase_contrast`, or no
    /// compositor blur — audited exactly like `audit_theme`'s hard
    /// guarantees: worst-case composited over every `BACKDROPS` entry, for
    /// every tier a switch actually renders on (`SurfaceLevel::Regular` —
    /// the list-row surface, `components::lists::grouped_list`'s
    /// container — and `SurfaceLevel::Base` — the page/card surface).
    ///
    /// The shipped default is `MaterialMode::Glass`, not `Opaque`: there the
    /// user-chosen mid-grey is allowed under 3:1 against its surface (see
    /// `tokens::colors::SemanticColors::toggle_track_off`'s doc), and
    /// `toggle_knob_stands_out_from_off_track` below is the guarantee
    /// that holds in every mode. Light mode only: dark mode's off-track is
    /// a translucent 24 % white, held by
    /// `dark_toggle_knob_stands_out_from_off_track` below. Fixes the
    /// near-invisible light-mode off state (see
    /// `tokens::colors::SemanticColors::toggle_track_off`'s doc for the
    /// screenshot that reported it).
    #[test]
    fn toggle_track_off_clears_non_text_contrast_opaque_mode() {
        for increase_contrast in [false, true] {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(false);
            // Force `MaterialMode::Opaque` regardless of `increase_contrast`
            // (which only forces it when `true`) so both loop iterations
            // audit the same mode this test is actually about.
            theme.set_reduce_transparency(true);
            theme.set_increase_contrast(increase_contrast);
            let track_off = theme.colors().toggle_track_off;

            for tier in [SurfaceLevel::Regular, SurfaceLevel::Base] {
                let surface = opaque_tier_color(tier, false, increase_contrast);
                for &(backdrop_name, backdrop_color) in &BACKDROPS {
                    let effective_surface = composite(surface, backdrop_color);
                    let ratio = contrast_ratio(track_off, effective_surface);
                    assert!(
                        ratio >= 3.0,
                        "toggle_track_off non-text contrast FAIL: tier={tier:?} \
                         backdrop={backdrop_name} ratio={ratio:.2} \
                         increase_contrast={increase_contrast}"
                    );
                }
            }
        }
    }

    /// A dimmed color swatch's outline stays at the non-text
    /// floor (3:1) on every opaque card a picker sits on, in both modes,
    /// so a light preset on a light card keeps its edge.
    #[test]
    fn a_dimmed_swatch_outline_clears_non_text_contrast() {
        for (dark, increase_contrast) in
            [(false, false), (false, true), (true, false), (true, true)]
        {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            theme.set_increase_contrast(increase_contrast);
            let outline = crate::theme::scale_alpha(
                theme.colors().text_tertiary,
                crate::tokens::color_picker::DISABLED_OUTLINE_ALPHA,
            );
            for tier in [
                SurfaceLevel::Regular,
                SurfaceLevel::Base,
                SurfaceLevel::Thick,
            ] {
                let surface = opaque_tier_color(tier, dark, increase_contrast);
                for &(backdrop_name, backdrop_color) in &BACKDROPS {
                    let card = composite(surface, backdrop_color);
                    let ratio = contrast_ratio(composite(outline, card), card);
                    assert!(
                        ratio >= 3.0,
                        "dimmed swatch outline FAIL: dark={dark} tier={tier:?} \
                         backdrop={backdrop_name} ratio={ratio:.2} \
                         increase_contrast={increase_contrast}"
                    );
                }
            }
        }
    }

    /// The guarantee that holds in every material mode: the white knob
    /// stands out from the light-mode off-track by the WCAG non-text floor
    /// (3:1), so the off state stays legible even where the track itself
    /// falls under 3:1 against translucent glass — the trade-off the user
    /// accepted for the Apple-style mid-grey (see
    /// `tokens::colors::SemanticColors::toggle_track_off`'s doc).
    /// Dark mode's white knob stands out from the 24 % white off-track
    /// by the non-text floor, the track composited over every
    /// opaque tier a switch renders on and every backdrop.
    #[test]
    fn dark_toggle_knob_stands_out_from_off_track() {
        let mut theme = HyprnuxTheme::new(true);
        theme.set_dark(true);
        let track_off = theme.colors().toggle_track_off;
        for tier in [SurfaceLevel::Regular, SurfaceLevel::Base] {
            let surface = opaque_tier_color(tier, true, false);
            for &(backdrop_name, backdrop_color) in &BACKDROPS {
                let under = composite(surface, backdrop_color);
                let ratio = contrast_ratio(Color::WHITE, composite(track_off, under));
                assert!(
                    ratio >= 3.0,
                    "dark knob vs off-track FAIL: tier={tier:?} backdrop={backdrop_name} ratio={ratio:.2}"
                );
            }
        }
    }

    #[test]
    fn toggle_knob_stands_out_from_off_track() {
        let mut theme = HyprnuxTheme::new(true);
        theme.set_dark(false);
        let track_off = theme.colors().toggle_track_off;
        let ratio = contrast_ratio(Color::WHITE, track_off);
        assert!(
            ratio >= 3.0,
            "knob vs toggle_track_off contrast FAIL: ratio={ratio:.2}"
        );
    }

    #[test]
    fn composite_opaque_over_is_identity() {
        let red = Color::from_rgb(1.0, 0.0, 0.0);
        let result = composite(red, Color::WHITE);
        assert!((result.r - 1.0).abs() < 1e-6);
        assert!((result.g - 0.0).abs() < 1e-6);
    }
}
