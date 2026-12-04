//! `HyprnuxTheme`'s tests, one module per concern.

use super::*;

#[cfg(test)]
mod material_mode_tests {
    use super::*;

    /// `reduceTransparency` in appearance.json forces solid surfaces even
    /// when the compositor can blur, and a session without compositor blur
    /// (hyprglass not loaded) is solid on its own.
    #[test]
    fn reduce_transparency_forces_opaque_whatever_the_compositor() {
        let mut theme = HyprnuxTheme::new(true);
        theme.apply_appearance(&Appearance::default(), None);
        assert!(matches!(theme.material_mode(), MaterialMode::Glass(_)));

        theme.apply_appearance(
            &Appearance {
                reduce_transparency: true,
                ..Appearance::default()
            },
            None,
        );
        assert_eq!(theme.material_mode(), MaterialMode::Opaque);

        // Turning it back off restores glass (not a one-way latch).
        theme.apply_appearance(&Appearance::default(), None);
        assert!(matches!(theme.material_mode(), MaterialMode::Glass(_)));

        let mut no_blur = HyprnuxTheme::new(false);
        no_blur.apply_appearance(&Appearance::default(), None);
        assert_eq!(no_blur.material_mode(), MaterialMode::Opaque);
    }
}

#[cfg(test)]
mod reduce_motion_tests {
    use super::*;

    /// Off by default, matching `Appearance::default().reduce_motion` —
    /// `motion()` resolves to the shipped scale, unchanged.
    #[test]
    fn off_by_default_keeps_the_shipped_scale() {
        let theme = HyprnuxTheme::new(true);
        assert!(!theme.reduce_motion());
        assert_eq!(theme.motion(), Motion::default_scale());
    }

    /// `apply_appearance` wires `Appearance::reduce_motion` straight
    /// through to `HyprnuxTheme::reduce_motion`/`motion()`.
    #[test]
    fn apply_appearance_wires_reduce_motion_through() {
        let mut theme = HyprnuxTheme::new(true);
        theme.apply_appearance(
            &Appearance {
                reduce_motion: true,
                ..Appearance::default()
            },
            None,
        );
        assert!(theme.reduce_motion());
        assert_eq!(theme.motion(), Motion::instant());

        // Not a one-way latch: turning it back off restores the shipped
        // scale.
        theme.apply_appearance(&Appearance::default(), None);
        assert!(!theme.reduce_motion());
        assert_eq!(theme.motion(), Motion::default_scale());
    }

    /// `set_reduce_motion` (the showcase's `--reduce-motion` QA flag path)
    /// works the same way, independent of `apply_appearance`.
    #[test]
    fn set_reduce_motion_zeroes_every_duration() {
        let mut theme = HyprnuxTheme::new(true);
        theme.set_reduce_motion(true);
        let motion = theme.motion();
        assert_eq!(motion.duration_fast_ms, 0);
        assert_eq!(motion.duration_normal_ms, 0);
        assert_eq!(motion.duration_slow_ms, 0);
    }
}

#[cfg(test)]
mod custom_background_tests {
    use super::*;

    fn custom(theme: &mut HyprnuxTheme, alpha: f32) {
        theme.set_background(&BackgroundMode::Custom {
            color: "#336699".into(),
            alpha,
        });
    }

    /// A "Solid color" background tints every material surface with its
    /// color and applies its one alpha to every tier, like the
    /// shell's `Appearance.glassTint`/`glassAlpha`.
    #[test]
    fn custom_background_tints_surfaces_and_sets_one_alpha() {
        let mut theme = HyprnuxTheme::new(true);
        custom(&mut theme, 0.8);
        let expected = crate::appearance::parse_hex_color("#336699").unwrap();
        assert_eq!(theme.surface_tint_for(SurfaceLevel::Base), expected);
        for level in [
            SurfaceLevel::Thin,
            SurfaceLevel::Regular,
            SurfaceLevel::Thick,
        ] {
            assert_eq!(theme.resolve_tier_alpha(level), 0.8);
        }
        let style = theme.surface_style(SurfaceLevel::Base, Elevation::Flat)(&Theme::Dark);
        let Some(iced::Background::Color(fill)) = style.background else {
            panic!("surface has a color fill");
        };
        assert!((fill.r - expected.r).abs() < 1e-6 && (fill.a - 0.8).abs() < 1e-6);
        // Cards above the window glass stay distinguishable: lighter in dark.
        let card = theme.surface_tint_for(SurfaceLevel::Regular);
        assert!(card.r > expected.r && card.g > expected.g && card.b > expected.b);
    }

    /// In `Opaque` mode a custom alpha never drops a tier below its floor.
    #[test]
    fn custom_alpha_never_goes_below_the_opaque_floor() {
        let mut theme = HyprnuxTheme::new(true);
        theme.set_reduce_transparency(true);
        custom(&mut theme, 0.1);
        let floor = SurfaceLevel::Regular.opaque_floor(theme.is_dark());
        assert_eq!(theme.resolve_tier_alpha(SurfaceLevel::Regular), floor);
        custom(&mut theme, 1.0);
        assert_eq!(theme.resolve_tier_alpha(SurfaceLevel::Regular), 1.0);
    }

    fn solid(theme: &mut HyprnuxTheme, color: &str, alpha: f32) {
        theme.set_background(&BackgroundMode::Custom {
            color: color.into(),
            alpha,
        });
    }

    /// Light mode on an opaque navy renders the dark scheme, so its
    /// text is light, and returns to light once the background is a preset
    /// again.
    #[test]
    fn an_opaque_dark_solid_color_renders_the_dark_scheme() {
        let mut theme = HyprnuxTheme::new(true);
        theme.set_dark(false);
        solid(&mut theme, "#16213E", 1.0);
        assert!(theme.is_dark());
        assert_eq!(
            theme.colors().text_primary,
            crate::tokens::colors::dark().text_primary
        );
        theme.set_background(&BackgroundMode::default());
        assert!(!theme.is_dark());
    }

    /// A see-through solid color leaves the requested scheme alone, and
    /// toggling still works under it.
    #[test]
    fn a_see_through_solid_color_keeps_the_requested_scheme() {
        let mut theme = HyprnuxTheme::new(true);
        theme.set_dark(false);
        solid(&mut theme, "#16213E", 0.3);
        assert!(!theme.is_dark());
        theme.set_dark(true);
        assert!(theme.is_dark());
    }

    /// A solid color without a color follows the rendered scheme's own tint
    /// through a later scheme change instead of keeping the old one.
    #[test]
    fn a_colorless_solid_color_follows_the_scheme() {
        let mut theme = HyprnuxTheme::new(true);
        solid(&mut theme, "", 1.0);
        theme.set_dark(false);
        assert!(!theme.is_dark());
        let tint = internal_colors::glass_tint(false);
        assert_eq!(
            theme.surface_tint_for(SurfaceLevel::Base),
            Color::from_rgb(tint.r, tint.g, tint.b)
        );
    }

    /// Without a custom background, surfaces keep the theme tint.
    #[test]
    fn preset_background_keeps_the_theme_tint() {
        let theme = HyprnuxTheme::new(true);
        let tint = internal_colors::glass_tint(true);
        assert_eq!(
            theme.surface_tint_for(SurfaceLevel::Base),
            Color::from_rgb(tint.r, tint.g, tint.b)
        );
    }
}

#[cfg(test)]
mod background_tint_tests {
    use super::*;

    /// The unset "Solid color" color is the theme's own glass tint, as
    /// `#RRGGBB`, and it differs between dark and light — the reason
    /// `appearance.json` ships no fixed `background.color`.
    #[test]
    fn default_background_tint_is_the_glass_tint_per_theme() {
        for dark in [true, false] {
            let tint = internal_colors::glass_tint(dark);
            let hex = HyprnuxTheme::default_background_tint(dark);
            let parsed = crate::appearance::parse_hex_color(&hex).expect("valid hex");
            assert!((parsed.r - tint.r).abs() <= 0.5 / 255.0 + 1e-6);
            assert!((parsed.g - tint.g).abs() <= 0.5 / 255.0 + 1e-6);
            assert!((parsed.b - tint.b).abs() <= 0.5 / 255.0 + 1e-6);
        }
        assert_ne!(
            HyprnuxTheme::default_background_tint(true),
            HyprnuxTheme::default_background_tint(false)
        );
    }
}

#[cfg(test)]
mod set_accent_tests {
    use super::*;

    #[test]
    fn no_accent_color_leaves_todays_shipped_look_unchanged() {
        for dark in [true, false] {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            let before = *theme.colors();
            theme.set_accent(None);
            assert_eq!(*theme.colors(), before);
        }
    }

    #[test]
    fn unparsable_accent_color_leaves_todays_shipped_look_unchanged() {
        let mut theme = HyprnuxTheme::new(true);
        let before = *theme.colors();
        theme.set_accent(Some("not-a-color"));
        assert_eq!(*theme.colors(), before);
    }

    #[test]
    fn dark_mode_accent_is_the_raw_color() {
        let mut theme = HyprnuxTheme::new(true);
        theme.set_dark(true);
        theme.set_accent(Some("#4D8FEB"));
        let raw = crate::appearance::parse_hex_color("#4D8FEB").unwrap();
        assert_eq!(theme.colors().accent, raw);
    }

    #[test]
    fn light_mode_accent_is_darkened_by_0_15() {
        let mut theme = HyprnuxTheme::new(true);
        theme.set_dark(false);
        theme.set_accent(Some("#4D8FEB"));
        let raw = crate::appearance::parse_hex_color("#4D8FEB").unwrap();
        let expected = crate::tokens::accent::darken(raw, 0.15);
        assert_eq!(theme.colors().accent, expected);
    }

    /// `chrome_pin` mirrors `accent` after an override too, not just at the
    /// two shipped defaults.
    #[test]
    fn chrome_pin_mirrors_accent_after_override() {
        for dark in [true, false] {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            theme.set_accent(Some("#4D8FEB"));
            assert_eq!(theme.colors().chrome_pin, theme.colors().accent);
        }
    }

    /// `border_focus` follows the overridden accent's RGB, keeping its own
    /// (pre-existing, per-mode) alpha rather than adopting `accent`'s.
    #[test]
    fn border_focus_tracks_accent_rgb_keeps_its_own_alpha() {
        for dark in [true, false] {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            let original_alpha = theme.colors().border_focus.a;
            theme.set_accent(Some("#4D8FEB"));
            let accent = theme.colors().accent;
            let focus = theme.colors().border_focus;
            assert_eq!((focus.r, focus.g, focus.b), (accent.r, accent.g, accent.b));
            assert_eq!(focus.a, original_alpha);
        }
    }

    /// `accent_strong` always clears the WCAG bar `text_on_accent` needs on
    /// it, even for a raw accent color chosen with no regard for contrast
    /// (a bright, low-contrast yellow) — the whole point of deriving it via
    /// `tokens::accent::with_contrast` rather than using `accent` directly
    /// for text-bearing fills.
    #[test]
    fn accent_glyph_fill_is_the_accent_for_the_default_and_clears_3_to_1_for_a_pastel() {
        use crate::contrast::contrast_ratio;
        for dark in [true, false] {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            assert_eq!(theme.colors().accent_glyph_fill, theme.colors().accent);
        }
        let mut theme = HyprnuxTheme::new(true);
        theme.set_accent(Some("#a6c8ff"));
        let colors = theme.colors();
        assert!(contrast_ratio(colors.accent, colors.text_on_accent) < 3.0);
        assert!(contrast_ratio(colors.accent_glyph_fill, colors.text_on_accent) >= 3.0);
    }

    #[test]
    fn accent_strong_always_clears_aa_for_a_poor_contrast_choice() {
        for dark in [true, false] {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            theme.set_accent(Some("#FFEE33"));
            let ratio = crate::contrast::contrast_ratio(
                theme.colors().text_on_accent,
                theme.colors().accent_strong,
            );
            assert!(ratio >= 4.5, "ratio={ratio} dark={dark}");
        }
    }

    /// Setting, then clearing, the override returns exactly to the shipped
    /// default rather than some intermediate/stale state.
    #[test]
    fn clearing_the_override_restores_the_default() {
        let mut theme = HyprnuxTheme::new(true);
        let before = *theme.colors();
        theme.set_accent(Some("#FFEE33"));
        assert_ne!(*theme.colors(), before);
        theme.set_accent(None);
        assert_eq!(*theme.colors(), before);
    }

    /// Without any palette involved, `accent_container` is `accent` at 18%
    /// alpha — the same literal `components::layout::nav_button_style`
    /// hand-rolls today.
    #[test]
    fn accent_container_falls_back_to_18_percent_alpha_without_a_palette() {
        let mut theme = HyprnuxTheme::new(true);
        theme.set_accent(Some("#4D8FEB"));
        let expected = Color {
            a: 0.18,
            ..theme.colors().accent
        };
        assert_eq!(theme.colors().accent_container, expected);
    }
}

#[cfg(test)]
mod color_scheme_tests {
    use super::*;
    use crate::appearance::{
        ColorSchemeSource, ColorSchemeVariant, Palette, PaletteSource, SchemeRoles,
    };
    use std::collections::HashMap;

    fn sample_palette() -> Palette {
        Palette {
            light: SchemeRoles {
                primary: crate::appearance::parse_hex_color("#8B5000").unwrap(),
                on_primary: Color::WHITE,
                primary_container: crate::appearance::parse_hex_color("#FFDCBB").unwrap(),
                on_primary_container: crate::appearance::parse_hex_color("#2C1600").unwrap(),
                other: HashMap::new(),
            },
            dark: SchemeRoles {
                primary: crate::appearance::parse_hex_color("#FFB870").unwrap(),
                on_primary: crate::appearance::parse_hex_color("#4A2800").unwrap(),
                primary_container: crate::appearance::parse_hex_color("#693C00").unwrap(),
                on_primary_container: crate::appearance::parse_hex_color("#FFDCBB").unwrap(),
                other: HashMap::new(),
            },
            seed: crate::appearance::parse_hex_color("#8B5000").unwrap(),
            variant: ColorSchemeVariant::TonalSpot,
            source: PaletteSource::Wallpaper,
            image: None,
        }
    }

    /// `source == Accent` (today's default): a loaded palette is entirely
    /// ignored — the same result as the plain `set_accent_tests` suite
    /// above, reached through `set_color_scheme`.
    #[test]
    fn accent_source_ignores_a_loaded_palette() {
        for dark in [true, false] {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            let before = *theme.colors();
            theme.set_color_scheme(ColorSchemeSource::Accent, Some(sample_palette()));
            assert_eq!(*theme.colors(), before);
        }
    }

    /// `source == Wallpaper` with no `palette.json` loaded yet falls back
    /// to exactly the accent path, not some broken/blank intermediate
    /// state.
    #[test]
    fn wallpaper_source_with_no_palette_falls_back_to_accent_path() {
        for dark in [true, false] {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            let before = *theme.colors();
            theme.set_color_scheme(ColorSchemeSource::Wallpaper, None);
            assert_eq!(*theme.colors(), before);
        }
    }

    /// `source == Wallpaper` with a palette loaded: `accent`/
    /// `accent_container` follow that mode's own `primary`/
    /// `primary_container` — re-checked after a later `set_dark` alone
    /// (no second `set_color_scheme` call), proving `resolve_colors` reads
    /// `color_scheme_source`/`palette` fresh every time, not just at the
    /// moment `set_color_scheme` was called.
    #[test]
    fn wallpaper_source_with_palette_uses_the_mode_specific_primary() {
        let palette = sample_palette();
        let mut theme = HyprnuxTheme::new(true);
        theme.set_color_scheme(ColorSchemeSource::Wallpaper, Some(palette.clone()));

        theme.set_dark(true);
        let vivid = crate::tokens::accent::with_contrast_toward(
            palette.dark.primary,
            palette.light.primary,
            theme.colors().text_on_accent,
            4.7,
        );
        assert_eq!(theme.colors().accent, vivid);
        assert_ne!(theme.colors().accent, palette.dark.primary);
        assert_eq!(
            theme.colors().accent_container,
            palette.dark.primary_container
        );

        theme.set_dark(false);
        assert_eq!(theme.colors().accent, palette.light.primary);
        assert_eq!(
            theme.colors().accent_container,
            palette.light.primary_container
        );
    }

    /// The `pickAccent` vectors of `hyprnux-appearance/docs/
    /// accent-vectors.json` (shared with the shell), run through
    /// `resolve_colors` itself.
    #[test]
    fn wallpaper_accent_matches_the_shared_pick_accent_vectors() {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct VectorFile {
            pick_accent: Vec<PickAccent>,
        }
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct PickAccent {
            name: String,
            dark_primary: String,
            light_primary: String,
            dark: bool,
            expected: (f32, f32, f32),
        }

        let file: VectorFile = serde_json::from_str(include_str!(
            "../../../hyprnux-appearance/docs/accent-vectors.json"
        ))
        .unwrap();
        for v in file.pick_accent {
            let mut palette = sample_palette();
            palette.dark.primary = crate::appearance::parse_hex_color(&v.dark_primary).unwrap();
            palette.light.primary = crate::appearance::parse_hex_color(&v.light_primary).unwrap();
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(v.dark);
            theme.set_color_scheme(ColorSchemeSource::Wallpaper, Some(palette));
            let accent = theme.colors().accent;
            let (r, g, b) = v.expected;
            assert!(
                (accent.r - r).abs() < 5e-4
                    && (accent.g - g).abs() < 5e-4
                    && (accent.b - b).abs() < 5e-4,
                "{}: {accent:?} vs {:?}",
                v.name,
                v.expected
            );
        }
    }

    /// Light mode does NOT darken the palette's `primary` by 0.15 — unlike
    /// the raw-hex `accent_override` path, M3 already tuned `light.primary`
    /// for light mode.
    #[test]
    fn wallpaper_source_light_mode_does_not_darken_like_the_hex_accent_path() {
        let palette = sample_palette();
        let mut theme = HyprnuxTheme::new(true);
        theme.set_dark(false);
        theme.set_color_scheme(ColorSchemeSource::Wallpaper, Some(palette.clone()));
        let darkened = crate::tokens::accent::darken(palette.light.primary, 0.15);
        assert_eq!(theme.colors().accent, palette.light.primary);
        assert_ne!(theme.colors().accent, darkened);
    }

    /// `chrome_pin`/`border_focus` re-derive from the palette's `accent`
    /// exactly as they do from an `accent_override`.
    #[test]
    fn wallpaper_source_chrome_pin_and_border_focus_follow_the_palette_accent() {
        let palette = sample_palette();
        let mut theme = HyprnuxTheme::new(true);
        theme.set_dark(true);
        let original_alpha = theme.colors().border_focus.a;
        theme.set_color_scheme(ColorSchemeSource::Wallpaper, Some(palette));
        assert_eq!(theme.colors().chrome_pin, theme.colors().accent);
        let focus = theme.colors().border_focus;
        let accent = theme.colors().accent;
        assert_eq!((focus.r, focus.g, focus.b), (accent.r, accent.g, accent.b));
        assert_eq!(focus.a, original_alpha);
    }

    /// `accent_strong` still clears the WCAG bar against `text_on_accent`
    /// when it's derived from a palette's `primary`, same as the
    /// `accent_override` path's own guarantee.
    #[test]
    fn wallpaper_source_accent_strong_clears_aa_against_text_on_accent() {
        for dark in [true, false] {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            theme.set_color_scheme(ColorSchemeSource::Wallpaper, Some(sample_palette()));
            let ratio = crate::contrast::contrast_ratio(
                theme.colors().text_on_accent,
                theme.colors().accent_strong,
            );
            assert!(ratio >= 4.5, "ratio={ratio} dark={dark}");
        }
    }
}

#[cfg(test)]
mod toggler_tests {
    use super::*;

    fn bg_color(style: &iced::widget::toggler::Style) -> Color {
        match style.background {
            iced::Background::Color(c) => c,
            iced::Background::Gradient(_) => panic!("expected a solid color background"),
        }
    }

    fn off_status() -> iced::widget::toggler::Status {
        iced::widget::toggler::Status::Active { is_toggled: false }
    }

    fn on_status() -> iced::widget::toggler::Status {
        iced::widget::toggler::Status::Active { is_toggled: true }
    }

    fn disabled_off_status() -> iced::widget::toggler::Status {
        iced::widget::toggler::Status::Disabled { is_toggled: false }
    }

    /// Dark mode's off-track is the token's 24 % white, lifted from
    /// `hover_overlay`'s 6 % so an off switch reads on a sheet; the knob
    /// gets no hairline there.
    #[test]
    fn dark_theme_off_track_is_the_lifted_token_with_no_hairline() {
        let mut theme = HyprnuxTheme::new(true);
        theme.set_dark(true);
        let style = theme.toggler_style();
        let off = style(&theme.iced_theme(), off_status());
        assert_eq!(bg_color(&off), theme.colors().toggle_track_off);
        assert_eq!(bg_color(&off), Color::from_rgba(1.0, 1.0, 1.0, 0.24));
        assert_eq!(off.foreground_border_width, 0.0);
        assert_eq!(off.foreground_border_color, Color::TRANSPARENT);
    }

    /// Light mode's off-track uses the new opaque `toggle_track_off` token,
    /// and the knob gets a visible hairline so it doesn't merge into the
    /// track.
    #[test]
    fn light_theme_off_track_uses_toggle_track_off_with_a_knob_hairline() {
        let mut theme = HyprnuxTheme::new(true);
        theme.set_dark(false);
        let style = theme.toggler_style();
        let off = style(&theme.iced_theme(), off_status());
        assert_eq!(bg_color(&off), theme.colors().toggle_track_off);
        assert!(off.foreground_border_width > 0.0);
        assert_eq!(off.foreground_border_color, theme.colors().border_emphasis);
    }

    /// The hairline is an off-state-only affordance — the "on" track is
    /// already the high-contrast `accent` fill and needs no extra help.
    #[test]
    fn light_theme_on_track_has_no_knob_hairline() {
        let mut theme = HyprnuxTheme::new(true);
        theme.set_dark(false);
        let style = theme.toggler_style();
        let on = style(&theme.iced_theme(), on_status());
        assert_eq!(bg_color(&on), theme.colors().accent);
        assert_eq!(on.foreground_border_width, 0.0);
    }

    /// The disabled "off" track stays recognizably dimmer (lower alpha)
    /// than the enabled "off" track, in both themes.
    #[test]
    fn disabled_off_track_is_dimmer_than_enabled_off_track() {
        for dark in [true, false] {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            let style = theme.toggler_style();
            let enabled = bg_color(&style(&theme.iced_theme(), off_status()));
            let disabled = bg_color(&style(&theme.iced_theme(), disabled_off_status()));
            assert!(
                disabled.a < enabled.a,
                "dark={dark} enabled.a={} disabled.a={}",
                enabled.a,
                disabled.a
            );
        }
    }
}

#[cfg(test)]
mod set_fonts_tests {
    use super::*;

    /// Applying the shipped `FontPrefs::default()` must keep today's look
    /// byte-for-byte: default `Typography`, default `Sizing`, and every
    /// resolved family at its vendored fallback — no font named "DM
    /// Sans"/"JetBrains Mono" needs to actually be loaded into iced's font
    /// system for this, since an unresolvable name already falls back to
    /// the vendored constant either way.
    #[test]
    fn default_prefs_keep_todays_look_unchanged() {
        let mut theme = HyprnuxTheme::new(true);
        theme.set_fonts(&FontPrefs::default());

        assert_eq!(theme.typography().body, Typography::default_scale().body);
        assert_eq!(
            theme.typography().heading_small,
            Typography::default_scale().heading_small
        );
        assert_eq!(
            theme.sizing().control_height,
            Sizing::default_scale().control_height
        );
        assert_eq!(
            theme.sizing().button_height,
            Sizing::default_scale().button_height
        );

        // font-scan-allow: asserting the vendored-fallback constants themselves is this test's whole point.
        let fonts = theme.fonts();
        assert_eq!(fonts.text, FONT_SANS); // font-scan-allow: see above
        assert_eq!(fonts.mono, FONT_MONO); // font-scan-allow: see above
        assert_eq!(fonts.small, FONT_SANS); // font-scan-allow: see above
        assert_eq!(fonts.menu, FONT_SANS); // font-scan-allow: see above
        assert_eq!(fonts.window_title, FONT_SANS); // font-scan-allow: see above
    }

    /// A family nothing on the (test-runner) system provides falls back to
    /// the vendored default rather than propagating a broken `Font`.
    #[test]
    fn unresolvable_family_falls_back_to_the_vendored_default() {
        let mut theme = HyprnuxTheme::new(true);
        theme.set_fonts(&FontPrefs {
            family: "Definitely Not Installed 12345".into(),
            mono: "Also Not Installed 12345".into(),
            ..FontPrefs::default()
        });

        // font-scan-allow: asserting the vendored-fallback constants themselves is this test's whole point.
        let fonts = theme.fonts();
        assert_eq!(fonts.text, FONT_SANS); // font-scan-allow: see above
        assert_eq!(fonts.mono, FONT_MONO); // font-scan-allow: see above
                                           // The KDE-parity roles fall back to the *resolved* text family,
                                           // which here is itself the vendored fallback.
        assert_eq!(fonts.small, FONT_SANS); // font-scan-allow: see above
    }

    /// A bigger `textScale` grows the explicitly-sized, text-bearing
    /// `Sizing` fields (control heights, the switch, the sidebar, the
    /// chrome title strip), never shrinks them, and never touches a field
    /// that doesn't hold text (icon sizes here).
    #[test]
    fn larger_text_scale_grows_text_bearing_heights_only() {
        let mut theme = HyprnuxTheme::new(true);
        theme.set_fonts(&FontPrefs {
            scale: 2.0,
            ..FontPrefs::default()
        });

        let base = Sizing::default_scale();
        let sizing = theme.sizing();
        assert!(sizing.control_height > base.control_height);
        assert!(sizing.input_height > base.input_height);
        assert!(sizing.button_height > base.button_height);
        assert!(sizing.button_height_small > base.button_height_small);
        assert!(sizing.nav_item_height > base.nav_item_height);
        assert!(sizing.toggle_size > base.toggle_size);
        assert!(sizing.sidebar_width > base.sidebar_width);
        // The chrome title strip grows by exactly the window title's extra px.
        let token = Typography::default_scale();
        assert_eq!(
            sizing.title_bar_height,
            base.title_bar_height + (theme.typography().window_title - token.window_title)
        );
        // Untouched: doesn't carry text.
        assert_eq!(sizing.icon_medium, base.icon_medium);
    }

    /// `set_title_scaling` recomputes `typography()` from the last-applied
    /// `FontPrefs` on its own, without needing `set_fonts` called again.
    #[test]
    fn set_title_scaling_recomputes_typography_alone() {
        let mut theme = HyprnuxTheme::new(true);
        theme.set_fonts(&FontPrefs {
            scale: 2.0,
            ..FontPrefs::default()
        });
        let additive_display = theme.typography().display;

        theme.set_title_scaling(TitleScaling::Proportional);
        let proportional_display = theme.typography().display;

        assert_ne!(additive_display, proportional_display);
        assert_eq!(theme.title_scaling(), TitleScaling::Proportional);
    }

    /// `text_at_weight` carries the *resolved* text family (not
    /// hardcoded `FONT_SANS`) at the requested weight. Loads the vendored
    /// statics first, as a running app does: without them the result
    /// depended on the machine, since a user-installed variable DM Sans
    /// lists a single 400 face and Medium snapped to Normal.
    #[test]
    fn text_at_weight_uses_the_resolved_text_family() {
        crate::fonts::load_vendored_for_tests();
        let mut theme = HyprnuxTheme::new(true);
        theme.set_fonts(&FontPrefs::default());
        let at_medium = theme.text_at_weight(Weight::Medium);
        assert_eq!(at_medium.weight, Weight::Medium);
        assert_eq!(at_medium.family, theme.fonts().text.family);
    }

    /// End to end: a family with no Medium face (DejaVu Serif ships
    /// Book/400 and Bold/700 only — `fc-list 'DejaVu Serif' style`) resolves `label_font` to *that*
    /// family at the nearest weight it has (400), not to DM Sans at 500.
    /// Skipped, not failed, when DejaVu Serif isn't installed on this
    /// machine (CI varies) — `fonts::tests::nearest_weight_on_book_and_bold_only`
    /// covers the matching logic itself independently of any real font.
    #[test]
    fn label_font_on_a_family_without_medium_stays_in_that_family_at_400() {
        if crate::fonts::family("DejaVu Serif").is_none() {
            eprintln!("skipping: DejaVu Serif not installed on this machine");
            return;
        }
        let mut theme = HyprnuxTheme::new(true);
        theme.set_fonts(&FontPrefs {
            family: "DejaVu Serif".to_string(),
            ..FontPrefs::default()
        });

        // `LabelWeight::default()` is `Medium` — see that enum's doc — so
        // `label_font()` requests weight 500 here.
        let label = theme.label_font();
        assert_eq!(
            label.family,
            Font::with_name("DejaVu Serif").family,
            "must stay in DejaVu Serif, never fall back to another family"
        );
        assert_eq!(
            label.weight,
            Weight::Normal,
            "no Medium face in DejaVu Serif — nearest is 400 (Book)"
        );
    }

    /// `font_at_weight` reads each `FontRole`'s own recorded weight list —
    /// not always `text`'s — so two roles with deliberately different
    /// weight lists resolve independently. Weight lists are poked directly
    /// (this test module is a descendant of `theme`'s, so `HyprnuxTheme`'s
    /// private fields are visible here) rather than relying on two real
    /// installed families with different weight coverage, which no
    /// particular machine is guaranteed to have.
    #[test]
    fn font_at_weight_reads_each_roles_own_weight_list() {
        let mut theme = HyprnuxTheme::new(true);
        theme.set_fonts(&FontPrefs::default());
        theme.font_weights.text = vec![Weight::Normal, Weight::Bold];
        theme.font_weights.menu = vec![Weight::Medium];

        let text_medium = theme.font_at_weight(FontRole::Text, Weight::Medium);
        let menu_medium = theme.font_at_weight(FontRole::Menu, Weight::Medium);

        assert_eq!(
            text_medium.weight,
            Weight::Normal,
            "text's fabricated list has no Medium — nearest is 400"
        );
        assert_eq!(
            menu_medium.weight,
            Weight::Medium,
            "menu's fabricated list has Medium exactly — must not fall back to text's 400"
        );
    }
}

#[cfg(test)]
mod glass_tests {
    use super::*;

    /// `theme.glass(role)` gives exactly what the looks resolve to for the role's slot (the
    /// fixed menu material for [`Role::Menu`]): `glass()` is a cache lookup, never a second
    /// resolution path that could quietly drift from it.
    #[test]
    fn glass_matches_the_slot_of_each_role() {
        use crate::glass::{menu_material, resolve_look, Slot};

        let config = LooksConfig::from_json(&serde_json::json!({
            "slots": {"apps": "frosted", "shell": "clear", "small": "solid"},
            "apps": {"hyprnux-settings": "pomme"}
        }));
        for dark in [true, false] {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            theme.glass_looks = config.clone();
            theme.set_app_id("hyprnux-settings");
            let look = |slot, app_id| {
                crate::GlassPreset::from_material(&resolve_look(&config, slot, app_id, None, dark))
            };
            let expected =
                [
                    (Role::Window, look(Slot::Apps, Some("hyprnux-settings"))),
                    (Role::Panel, look(Slot::Shell, None)),
                    (Role::Notification, look(Slot::Shell, None)),
                    (Role::Item, look(Slot::Small, None)),
                    (Role::Dialog, look(Slot::Small, None)),
                    (
                        Role::Scrim,
                        crate::GlassPreset::from_material(&crate::glass::veil_material(
                            resolve_look(&config, Slot::Small, None, None, dark),
                        )),
                    ),
                    (
                        Role::Menu,
                        crate::GlassPreset::from_material(&menu_material(dark)),
                    ),
                ];
            assert_eq!(expected.len(), Role::ALL.len());
            for (role, preset) in expected {
                assert_eq!(theme.glass(role), preset, "role={role:?} dark={dark}");
            }
        }
    }

    /// For an empty glass section, items and dialogs draw the `small` slot's default look, menus
    /// the fixed menu material, and the veil behind a dialog that look's blur and tint, in both
    /// themes.
    #[test]
    fn empty_glass_section_draws_the_small_look_and_the_fixed_menu() {
        let looks = crate::glass::LooksConfig::default();
        for dark in [true, false] {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            assert_eq!(theme.glass_looks, looks);
            let small =
                crate::glass::resolve_look(&looks, crate::glass::Slot::Small, None, None, dark);

            assert_eq!(
                theme.glass(Role::Item),
                crate::GlassPreset::from_material(&small),
                "item, dark={dark}"
            );
            assert_eq!(
                theme.glass(Role::Menu),
                crate::GlassPreset::from_material(&crate::glass::menu_material(dark)),
                "menu, dark={dark}"
            );
            assert_eq!(
                theme.glass(Role::Dialog),
                theme.glass(Role::Item),
                "dialog, dark={dark}"
            );
            assert_eq!(
                theme.glass(Role::Scrim),
                crate::GlassPreset::from_material(&crate::glass::veil_material(small)),
                "scrim, dark={dark}"
            );
        }
    }

    /// The veil never refracts, splits colours or rims the page behind a dialog, whichever look
    /// the `small` slot uses (the default and the heaviest, `glass`), in both themes; it keeps
    /// that look's blur and tint.
    #[test]
    fn scrim_has_no_optics_whatever_the_small_look() {
        let configs = [
            LooksConfig::default(),
            LooksConfig::from_json(&serde_json::json!({"slots": {"small": "glass"}})),
        ];
        for config in configs {
            for dark in [true, false] {
                let mut theme = HyprnuxTheme::new(true);
                theme.set_dark(dark);
                theme.glass_looks = config.clone();
                theme.recompute_glass_cache();
                let scrim = theme.glass(Role::Scrim);
                let item = theme.glass(Role::Item);
                for (name, value) in [
                    ("refraction_strength", scrim.refraction_strength),
                    ("refraction_flow", scrim.refraction_flow),
                    ("refraction_spread", scrim.refraction_spread),
                    ("lens_distortion", scrim.lens_distortion),
                    ("chromatic_aberration", scrim.chromatic_aberration),
                    ("edge_thickness", scrim.edge_thickness),
                    ("fresnel_strength", scrim.fresnel_strength),
                    ("specular_strength", scrim.specular_strength),
                    ("bevel_strength", scrim.bevel_strength),
                    ("bevel_shadow", scrim.bevel_shadow),
                ] {
                    assert_eq!(value, 0.0, "{name}, dark={dark}");
                }
                assert_eq!(scrim.blur_strength, item.blur_strength, "dark={dark}");
                assert_eq!(scrim.tint_color, item.tint_color, "dark={dark}");
                assert_eq!(scrim.tint_alpha, item.tint_alpha, "dark={dark}");
                assert_eq!(scrim.brightness, item.brightness, "dark={dark}");
            }
        }
    }

    /// `apply_appearance` reads the appearance's glass looks: a new-format section as is, an
    /// old-format one through the in-memory migration.
    #[test]
    fn apply_appearance_reads_new_and_old_glass_sections() {
        use hyprnux_appearance::appearance::cascade::deserialize_tolerant;

        let mut theme = HyprnuxTheme::new(true);
        let default_dialog = theme.glass(Role::Dialog);
        let new_format = deserialize_tolerant(serde_json::json!({
            "glass": {"slots": {"small": "frosted"}}
        }))
        .with_palette(None);
        theme.apply_appearance(&new_format, None);
        let frosted_dialog = theme.glass(Role::Dialog);
        assert_ne!(frosted_dialog, default_dialog);

        let old_format = deserialize_tolerant(serde_json::json!({
            "glass": {"preset": "frosted"}
        }))
        .with_palette(None);
        theme.apply_appearance(&old_format, None);
        assert_eq!(theme.glass(Role::Dialog), frosted_dialog);
    }

    /// The fixed dialog material and its veil: built in, the small look with the panel optics;
    /// the veil the small veil with the dialog material's blur. Neither keeps the backdrop's
    /// alpha on its own (the call sites ask for it).
    #[test]
    fn dialog_glass_is_the_fixed_dialog_material_and_its_veil() {
        for dark in [true, false] {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            let panel = theme.dialog_glass();
            let expected =
                crate::GlassPreset::from_material(&crate::glass::dialog_material(None, dark));
            assert_eq!(panel, expected, "dark={dark}");
            assert_eq!(panel.edge_thickness, 0.03);
            assert_eq!(panel.refraction_strength, 0.6);
            assert_ne!(panel, theme.glass(Role::Dialog));

            let veil = theme.dialog_veil_glass();
            let scrim = theme.glass(Role::Scrim);
            assert_eq!(
                veil,
                crate::GlassPreset {
                    blur_strength: panel.blur_strength,
                    blur_iterations: panel.blur_iterations,
                    ..scrim
                },
                "dark={dark}"
            );
            assert!(!panel.keep_backdrop_alpha && !veil.keep_backdrop_alpha);
        }
    }

    /// Live tuning: a `glass.dialog` entry in appearance.json changes the dialog material (and
    /// its veil's blur) on the next `apply_appearance`, the path an app takes when the file
    /// changes, and removing it brings the built-in material back.
    #[test]
    fn glass_dialog_in_appearance_json_retunes_the_dialog_live() {
        use hyprnux_appearance::appearance::cascade::deserialize_tolerant;

        let mut theme = HyprnuxTheme::new(true);
        let built_in = (theme.dialog_glass(), theme.dialog_veil_glass());
        let others = Role::ALL.map(|role| theme.glass(role));

        let tuned = deserialize_tolerant(serde_json::json!({
            "glass": {"dialog": {"blur_strength": 0.75, "dark": {"tint_color": "#10203040"}}}
        }))
        .with_palette(None);
        theme.apply_appearance(&tuned, None);
        let (panel, veil) = (theme.dialog_glass(), theme.dialog_veil_glass());
        assert_eq!(panel.blur_strength, 0.75 * (12.0 / 9.0));
        assert_eq!(veil.blur_strength, panel.blur_strength);
        let tint = crate::glass::GlassColor(0x1020_3040).to_rgba8();
        assert_eq!(panel.tint_alpha, f32::from(tint.3) / 255.0);
        assert_eq!(
            Role::ALL.map(|role| theme.glass(role)),
            others,
            "no role moves"
        );

        theme.apply_appearance(
            &deserialize_tolerant(serde_json::json!({})).with_palette(None),
            None,
        );
        assert_eq!((theme.dialog_glass(), theme.dialog_veil_glass()), built_in);
    }

    /// `set_app_id`/`set_glass_look` (the showcase's `--app-id`/`--glass-preset` QA flags)
    /// change what `glass()` resolves; a per-app look only takes effect once the app id
    /// matches, and a name that is no look puts every slot back on its default.
    #[test]
    fn set_app_id_and_glass_look_change_resolution() {
        let mut theme = HyprnuxTheme::new(true);
        let before = theme.glass(Role::Window);
        let small_before = theme.glass(Role::Dialog);

        theme.set_glass_look("frosted");
        assert_ne!(
            before,
            theme.glass(Role::Window),
            "the apps slot follows the look"
        );
        assert_ne!(
            small_before,
            theme.glass(Role::Dialog),
            "so does the small slot"
        );

        theme.set_glass_look("hyprnux");
        assert_eq!(before, theme.glass(Role::Window));
        assert_eq!(small_before, theme.glass(Role::Dialog));

        let mut app_theme = HyprnuxTheme::new(true);
        app_theme.glass_looks = LooksConfig::from_json(&serde_json::json!({
            "apps": {"hyprnux-settings": "clear"}
        }));
        app_theme.recompute_glass_cache();
        let default_app = app_theme.glass(Role::Window);
        app_theme.set_app_id("hyprnux-settings");
        assert_ne!(default_app, app_theme.glass(Role::Window));
    }

    /// [`MenuMaterial::Thick`] draws the thick menu material, not the fixed menu one: the same
    /// value `GlassPreset::menu(dark, MenuMaterial::Thick)` gives, checked exactly by the parity
    /// test in `internal::glass_backdrop::preset`. Here only the *theme* plumbing is checked to
    /// pick a different material than `Regular`, so the showcase's `--menu-material` flag does
    /// something.
    #[test]
    fn thick_menu_material_resolves_a_different_preset_than_regular() {
        let mut theme = HyprnuxTheme::new(true);
        let regular = theme.glass(Role::Menu);
        theme.set_menu_material(MenuMaterial::Thick);
        let thick = theme.glass(Role::Menu);
        assert_ne!(regular, thick);
    }

    /// The thick menu, dark theme, field by field.
    fn thick_menu_dark() -> crate::glass::FlatMaterial {
        crate::glass::FlatMaterial {
            blur_strength: 1.5,
            blur_iterations: 3,
            refraction_strength: 0.2,
            refraction_flow: 0.0,
            refraction_spread: 0.3,
            chromatic_aberration: 0.0,
            lens_distortion: 0.1,
            fresnel_strength: 0.15,
            fresnel_tint: 0.0,
            fresnel_color: 0xFFFF_FF00,
            specular_strength: 0.3,
            specular_angle: 315.0,
            bevel_strength: 0.2,
            bevel_size: 2.0,
            bevel_tint: 0.0,
            bevel_color: 0xFFFF_FF00,
            bevel_angle: 315.0,
            bevel_shadow: 0.1,
            glass_opacity: 1.0,
            edge_thickness: 0.08,
            tint_color: 0x1414_24F7,
            brightness: 1.0,
            contrast: 1.0,
            saturation: 1.0,
            vibrancy: 0.0,
            vibrancy_darkness: 0.0,
            adaptive_dim: 0.1,
            adaptive_boost: 0.05,
            self_sample: 0.0,
            noise_strength: 0.0,
            xray: false,
            edge_thickness_px: 0.0,
            edge_height: 0.0,
            fresnel_reflection: 0.0,
            focus_light: 0.0,
            focus_light_color: 0xFFFF_FF00,
            frost: 0.0,
            frost_blur: 3.0,
        }
    }

    /// [`MenuMaterial::Thick`]'s material keeps its values in both themes: the fixed menu
    /// material with a near-opaque tint of its own (`#141424F7` dark, `#EBF0FAF7` light).
    #[test]
    fn thick_menu_keeps_its_values() {
        let dark = thick_menu_dark();
        let light = crate::glass::FlatMaterial {
            tint_color: 0xEBF0_FAF7,
            adaptive_dim: 0.04,
            ..dark
        };
        assert_eq!(super::super::glass::thick_menu_material(true), dark);
        assert_eq!(super::super::glass::thick_menu_material(false), light);
        for dark in [true, false] {
            let tint_color = if dark { 0x1414_24F7 } else { 0xEBF0_FAF7 };
            assert_eq!(
                super::super::glass::thick_menu_material(dark),
                crate::glass::FlatMaterial {
                    tint_color,
                    ..crate::glass::menu_material(dark)
                },
                "dark={dark}"
            );
        }
    }

    /// Under [`MenuMaterial::Thick`], `theme.glass(Role::Menu)` draws the thick menu material.
    #[test]
    fn the_thick_menu_axis_draws_the_thick_menu() {
        let mut theme = HyprnuxTheme::new(true);
        theme.set_menu_material(MenuMaterial::Thick);
        for dark in [true, false] {
            theme.set_dark(dark);
            assert_eq!(
                theme.glass(Role::Menu),
                crate::GlassPreset::from_material(&super::super::glass::thick_menu_material(dark)),
                "dark={dark}"
            );
        }
    }

    /// A "Solid color" background recolors `Role::Menu`/`Role::Dialog`'s
    /// tint to the custom color (keeping each role's own resolved alpha) —
    /// `Role::Scrim` keeps its own tint unconditionally.
    #[test]
    fn custom_background_recolors_menu_and_dialog_but_not_scrim() {
        let mut theme = HyprnuxTheme::new(true);
        let menu_before = theme.glass(Role::Menu);
        let dialog_before = theme.glass(Role::Dialog);
        let scrim_before = theme.glass(Role::Scrim);

        theme.set_background(&BackgroundMode::Custom {
            color: "#336699".into(),
            alpha: 0.8,
        });
        let custom = crate::appearance::parse_hex_color("#336699").unwrap();

        let menu_after = theme.glass(Role::Menu);
        assert_eq!(menu_after.tint_color, [custom.r, custom.g, custom.b]);
        assert_eq!(
            menu_after.tint_alpha, menu_before.tint_alpha,
            "alpha stays the resolved material's own, only rgb is recolored"
        );

        let dialog_after = theme.glass(Role::Dialog);
        assert_eq!(dialog_after.tint_color, [custom.r, custom.g, custom.b]);
        assert_eq!(dialog_after.tint_alpha, dialog_before.tint_alpha);

        let scrim_after = theme.glass(Role::Scrim);
        assert_eq!(scrim_after.tint_color, scrim_before.tint_color);
        assert_eq!(scrim_after.tint_alpha, scrim_before.tint_alpha);
    }
}

/// Proves `HyprnuxTheme::colors()` stays bit-for-bit what a
/// direct caller of [`hyprnux_appearance::color::semantic::SemanticColors::
/// resolve_for`] — the function a non-`iced` tool (`hyprnux-desktop-sync`'s
/// KDE/GTK color-scheme generator, later a portal daemon) calls to reproduce
/// this crate's colors — gets for the exact same inputs. A regression here
/// means `HyprnuxTheme`'s own `Rgba <-> iced::Color` bridge
/// (`appearance::to_rgba`/`from_rgba`, `Palette::map_colors`) has drifted
/// from the core resolution `resolve_colors` delegates to.
#[cfg(test)]
mod core_resolution_bit_identity_tests {
    /// The accent as text reaches 4.7:1 on the opaque Base surface in
    /// both modes (the light accent alone measured 3.7:1).
    #[test]
    fn accent_text_reaches_body_text_contrast_in_both_modes() {
        use hyprnux_appearance::surface::{tier_tint, SurfaceTier};
        for dark in [false, true] {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            let tint = tier_tint(SurfaceTier::Base, dark, None);
            let surface = Color::from_rgb(tint.r, tint.g, tint.b);
            let ratio = crate::contrast::contrast_ratio(theme.accent_text(), surface);
            assert!(ratio >= 4.7, "dark={dark}: {ratio:.2}");
        }
    }

    use super::*;
    use crate::appearance::{to_rgba, ColorSchemeVariant, Palette, PaletteSource, SchemeRoles};
    use hyprnux_appearance::color::semantic::{
        ResolveInputs, SemanticColors as CoreSemanticColors,
    };
    use hyprnux_appearance::color::Rgba;
    use std::collections::HashMap;

    /// A `source: Wallpaper` fixture — deliberately distinct primaries per
    /// mode (like a real `hyprnux-palette` output) so the dark-mode
    /// `with_contrast_toward` branch actually exercises a non-trivial mix.
    fn fixture_palette() -> Palette {
        Palette {
            light: SchemeRoles {
                primary: crate::appearance::parse_hex_color("#8B5000").unwrap(),
                on_primary: Color::WHITE,
                primary_container: crate::appearance::parse_hex_color("#FFDCBB").unwrap(),
                on_primary_container: crate::appearance::parse_hex_color("#2C1600").unwrap(),
                other: HashMap::new(),
            },
            dark: SchemeRoles {
                primary: crate::appearance::parse_hex_color("#FFB870").unwrap(),
                on_primary: crate::appearance::parse_hex_color("#4A2800").unwrap(),
                primary_container: crate::appearance::parse_hex_color("#693C00").unwrap(),
                on_primary_container: crate::appearance::parse_hex_color("#FFDCBB").unwrap(),
                other: HashMap::new(),
            },
            seed: crate::appearance::parse_hex_color("#8B5000").unwrap(),
            variant: ColorSchemeVariant::TonalSpot,
            source: PaletteSource::Wallpaper,
            image: None,
        }
    }

    /// Every combination: dark/light x every
    /// `TextLegibility` x {no accent override, the shipped default
    /// `#4D8FEB`, a pale accent} x {no palette, a `Wallpaper` fixture}.
    #[test]
    fn theme_colors_match_direct_core_resolve_for_across_the_full_matrix() {
        let palette = fixture_palette();

        for dark_mode in [true, false] {
            for legibility in [
                TextLegibility::Standard,
                TextLegibility::Enhanced,
                TextLegibility::Maximum,
            ] {
                for accent_hex in [None, Some("#4D8FEB"), Some("#B8D4F5")] {
                    for use_palette in [false, true] {
                        let palette_arg = use_palette.then(|| palette.clone());
                        let source = if use_palette {
                            ColorSchemeSource::Wallpaper
                        } else {
                            ColorSchemeSource::Accent
                        };

                        let mut theme = HyprnuxTheme::new(true);
                        theme.set_dark(dark_mode);
                        theme.set_text_legibility(legibility);
                        theme.set_accent(accent_hex);
                        theme.set_color_scheme(source, palette_arg.clone());

                        let palette_rgba = palette_arg.as_ref().map(|p| p.map_colors(to_rgba));
                        let inputs = ResolveInputs {
                            dark_mode,
                            text_legibility: legibility,
                            accent_override: accent_hex.and_then(Rgba::parse_hex),
                            color_scheme_source: source,
                            palette: palette_rgba.as_ref(),
                        };
                        let expected = CoreSemanticColors::resolve_for(inputs)
                            .map(crate::appearance::from_rgba);

                        assert_eq!(
                            *theme.colors(),
                            expected,
                            "dark={dark_mode} legibility={legibility:?} accent={accent_hex:?} \
                             palette_set={use_palette}"
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod window_theme_tests {
    use super::*;
    use hyprnux_appearance::appearance::ThemeMode;

    fn desktop(mode: ThemeMode) -> Appearance {
        Appearance {
            theme: mode,
            ..Appearance::default()
        }
    }

    /// The window's own theme wins over every reload, even when
    /// the desktop's theme changes meanwhile, until the switch drops it.
    #[test]
    fn a_window_theme_wins_over_the_desktop_until_dropped() {
        let mut theme = HyprnuxTheme::new(true);
        theme.apply_appearance(&desktop(ThemeMode::Light), None);
        assert!(!theme.is_dark());
        assert_eq!(theme.window_theme(), None);

        assert!(theme.toggle_window_theme(), "the window goes dark");
        assert_eq!(theme.window_theme(), Some(true));
        theme.apply_appearance(&desktop(ThemeMode::Light), None);
        assert!(theme.is_dark(), "a reload keeps it");
        theme.apply_appearance(&desktop(ThemeMode::Dark), None);
        theme.apply_appearance(&desktop(ThemeMode::Light), None);
        assert!(theme.is_dark(), "so does a desktop change");

        assert!(!theme.toggle_window_theme(), "back to the desktop's light");
        assert_eq!(theme.window_theme(), None);
        theme.apply_appearance(&desktop(ThemeMode::Dark), None);
        assert!(theme.is_dark(), "and following it again");
    }

    /// The switch always offers the opposite of the desktop's, whatever
    /// the desktop is when it's pressed.
    #[test]
    fn the_window_switch_takes_the_opposite_of_the_desktop() {
        let mut theme = HyprnuxTheme::new(true);
        theme.apply_appearance(&desktop(ThemeMode::Dark), None);
        assert!(!theme.toggle_window_theme());
        assert_eq!(theme.window_theme(), Some(false));
        theme.set_window_theme(None);
        assert!(
            theme.is_dark(),
            "dropping it goes back to the desktop's dark"
        );
    }
}

#[cfg(test)]
mod light_glass_floor_tests {
    use super::*;

    #[test]
    fn the_floor_lifts_only_the_light_window_glass() {
        let shipped = |dark: bool, level: SurfaceLevel, opaque: bool| {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            theme.set_reduce_transparency(opaque);
            theme.resolve_tier_alpha(level)
        };
        let floored = |dark: bool, level: SurfaceLevel, opaque: bool| {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            theme.set_reduce_transparency(opaque);
            theme.set_light_glass_floor(Some(0.75));
            theme.resolve_tier_alpha(level)
        };
        // Light, Base, glass: never below the floor.
        let base = shipped(false, SurfaceLevel::Base, false);
        assert_eq!(floored(false, SurfaceLevel::Base, false), base.max(0.75));
        assert!(base < 0.75, "the floor must matter for this test: {base}");
        // Everything else keeps its shipped alpha.
        for (dark, level, opaque) in [
            (true, SurfaceLevel::Base, false),
            (false, SurfaceLevel::Regular, false),
            (false, SurfaceLevel::Thin, false),
            (false, SurfaceLevel::Base, true),
        ] {
            assert_eq!(
                floored(dark, level, opaque),
                shipped(dark, level, opaque),
                "{dark} {level:?} {opaque}"
            );
        }
    }
}

#[cfg(test)]
mod secondary_button_tests {
    use super::*;
    use crate::contrast::{composite, contrast_ratio};
    use iced::widget::button::Status;

    fn theme(dark: bool, style: SecondaryButtonStyle) -> HyprnuxTheme {
        let mut theme = HyprnuxTheme::new(true);
        theme.set_dark(dark);
        theme.set_secondary_button_style(style);
        theme
    }

    fn style(
        theme: &HyprnuxTheme,
        variant: ButtonVariant,
        status: Status,
    ) -> iced::widget::button::Style {
        theme.action_button_style(variant)(&theme.iced_theme(), status)
    }

    /// Without the compositor's glass, a glass secondary button is drawn
    /// raised; the appearance sets the style.
    #[test]
    fn glass_is_drawn_raised_without_the_compositor_and_the_appearance_sets_the_style() {
        let glass = theme(true, SecondaryButtonStyle::Glass);
        assert_eq!(glass.secondary_button_style(), SecondaryButtonStyle::Glass);
        assert!(!glass.secondary_on_glass(ButtonVariant::Secondary));
        let raised = theme(true, SecondaryButtonStyle::Raised);
        assert_eq!(
            style(&glass, ButtonVariant::Secondary, Status::Active),
            style(&raised, ButtonVariant::Secondary, Status::Active)
        );
        let mut t = HyprnuxTheme::new(true);
        let appearance = Appearance {
            secondary_button_style: SecondaryButtonStyle::Raised,
            ..Appearance::default()
        };
        t.apply_appearance(&appearance, None);
        assert_eq!(t.secondary_button_style(), SecondaryButtonStyle::Raised);
    }

    /// Flat is exactly the shipped secondary style; raised is a pill with a
    /// hairline and a shadow, halved when pressed and gone when disabled.
    /// Other variants never change.
    #[test]
    fn raised_is_a_pill_with_a_shadow_and_flat_is_unchanged() {
        for dark in [true, false] {
            let flat = theme(dark, SecondaryButtonStyle::Flat);
            for status in [
                Status::Active,
                Status::Hovered,
                Status::Pressed,
                Status::Disabled,
            ] {
                assert_eq!(
                    style(&flat, ButtonVariant::Secondary, status),
                    flat.button_style(ButtonVariant::Secondary)(&flat.iced_theme(), status)
                );
            }
            let raised = theme(dark, SecondaryButtonStyle::Raised);
            let rest = style(&raised, ButtonVariant::Secondary, Status::Active);
            assert_eq!(rest.border.radius, raised.radii().pill.into());
            assert_eq!(rest.border.width, 1.0);
            assert!(rest.shadow.blur_radius > 0.0 && rest.shadow.color.a > 0.0);
            let pressed = style(&raised, ButtonVariant::Secondary, Status::Pressed);
            assert!(pressed.shadow.color.a < rest.shadow.color.a);
            assert_eq!(
                style(&raised, ButtonVariant::Secondary, Status::Disabled).shadow,
                Shadow::default()
            );
            for variant in [
                ButtonVariant::Primary,
                ButtonVariant::Ghost,
                ButtonVariant::Danger,
            ] {
                assert_eq!(
                    style(&raised, variant, Status::Active),
                    raised.button_style(variant)(&raised.iced_theme(), Status::Active)
                );
            }
        }
    }

    /// The label reads on the raised fill at WCAG AA in both modes, the
    /// fill composited over the window's own ground.
    #[test]
    fn the_label_reads_on_the_raised_fill() {
        for dark in [true, false] {
            let t = theme(dark, SecondaryButtonStyle::Raised);
            let rest = style(&t, ButtonVariant::Secondary, Status::Active);
            let Some(iced::Background::Color(fill)) = rest.background else {
                panic!("a raised button has a color fill");
            };
            let under = composite(fill, t.opaque_base());
            let ratio = contrast_ratio(rest.text_color, under);
            assert!(ratio >= 4.5, "dark {dark}: {ratio:.2}");
        }
    }
}

#[cfg(test)]
mod graphic_tone_tests {
    use super::*;
    use crate::appearance::{
        ColorSchemeSource, ColorSchemeVariant, Palette, PaletteSource, SchemeRoles,
    };
    use crate::contrast::contrast_ratio;
    use std::collections::HashMap;

    fn sample_palette() -> Palette {
        let hex = |h: &str| crate::appearance::parse_hex_color(h).unwrap();
        Palette {
            light: SchemeRoles {
                primary: hex("#8B5000"),
                on_primary: Color::WHITE,
                primary_container: hex("#FFDCBB"),
                on_primary_container: hex("#2C1600"),
                other: HashMap::new(),
            },
            dark: SchemeRoles {
                primary: hex("#FFB870"),
                on_primary: hex("#4A2800"),
                primary_container: hex("#693C00"),
                on_primary_container: hex("#FFDCBB"),
                other: HashMap::new(),
            },
            seed: hex("#8B5000"),
            variant: ColorSchemeVariant::TonalSpot,
            source: PaletteSource::Wallpaper,
            image: None,
        }
    }

    /// The graphic tones (`accent_graphic` and the `_strong` status tones)
    /// reach WCAG 1.4.11's 3:1 against the opaque Base surface, in both
    /// modes: for the shipped theme, every `TextLegibility`, every accent
    /// the `accent_strong` tests use (plus the extremes), and a wallpaper
    /// palette. `strong_variants_are_tuned_to_the_graphic_not_the_text`
    /// below holds the other side: the text-bearing fill is left alone.
    #[test]
    fn graphic_tones_reach_3_to_1_on_the_base_surface_for_every_preset() {
        let accents = [
            None,
            Some("#4D8FEB"),
            Some("#FFEE33"),
            Some("#a6c8ff"),
            Some("#000000"),
            Some("#ffffff"),
        ];
        for dark in [true, false] {
            for legibility in [
                TextLegibility::Standard,
                TextLegibility::Enhanced,
                TextLegibility::Maximum,
            ] {
                for accent in accents {
                    for palette in [false, true] {
                        let mut theme = HyprnuxTheme::new(true);
                        theme.set_dark(dark);
                        theme.set_text_legibility(legibility);
                        theme.set_accent(accent);
                        if palette {
                            theme.set_color_scheme(
                                ColorSchemeSource::Wallpaper,
                                Some(sample_palette()),
                            );
                        }
                        let colors = theme.colors();
                        let surface = theme.opaque_base();
                        for (name, tone) in [
                            ("accent_graphic", colors.accent_graphic),
                            ("success_strong", colors.success_strong),
                            ("warning_strong", colors.warning_strong),
                            ("danger_strong", colors.danger_strong),
                        ] {
                            let ratio = contrast_ratio(tone, surface);
                            assert!(
                                ratio >= 3.0,
                                "{name} {ratio:.2} dark={dark} {legibility:?} accent={accent:?} \
                                 palette={palette}"
                            );
                        }
                    }
                }
            }
        }
    }

    /// The shipped look: a tone that already reads as a graphic is its own
    /// graphic (so nothing moves where nothing was wrong), and the three
    /// that did not move away from the surface.
    #[test]
    fn strong_variants_are_tuned_to_the_graphic_not_the_text() {
        let mut dark = HyprnuxTheme::new(true);
        dark.set_dark(true);
        let colors = dark.colors();
        assert_eq!(colors.success_strong, colors.success);
        assert_eq!(colors.warning_strong, colors.warning);
        assert_eq!(colors.danger_strong, colors.danger);
        // Dark: `accent_strong` is still `accent`, the fill under white text.
        assert_eq!(colors.accent_strong, colors.accent);
        assert_ne!(colors.accent_graphic, colors.accent);
        assert!(
            contrast_ratio(colors.accent_graphic, dark.opaque_base())
                > contrast_ratio(colors.accent, dark.opaque_base())
        );

        let mut light = HyprnuxTheme::new(true);
        light.set_dark(false);
        let colors = light.colors();
        assert_eq!(colors.accent_graphic, colors.accent);
        assert_eq!(colors.danger_strong, colors.danger);
        for (strong, plain) in [
            (colors.success_strong, colors.success),
            (colors.warning_strong, colors.warning),
        ] {
            assert_ne!(strong, plain);
            assert!(
                crate::contrast::relative_luminance(strong)
                    < crate::contrast::relative_luminance(plain)
            );
        }
    }
}
