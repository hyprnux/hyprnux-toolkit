//! Fonts and typography: font families and weights, text scale and the setting text roles.

use super::*;

impl HyprnuxTheme {
    /// Applies `prefs` — the runtime counterpart to the vendored defaults
    /// [`Self::new`] starts with (see [`FontFamilies::default`]). Normally
    /// reached only via [`Self::apply_appearance`] (`Appearance::fonts`).
    ///
    /// - Recomputes `typography()` via `Typography::derive(prefs,
    ///   self.title_scaling())` (see that fn's doc for the size formula),
    ///   then grows every text-bearing, explicitly-sized [`Sizing`] field
    ///   (control heights, the switch, the expanded sidebar) by `max(1.0,
    ///   body'/T.body)` and the chrome title strip by the window title's
    ///   extra px — see [`Sizing::grown_for_text`] — so a larger
    ///   `textScale` never clips or overflows. List rows and the segmented control size
    ///   from content + padding rather than one of these tokens, so they
    ///   already grow with the derived body/label sizes on their own,
    ///   without needing a change here.
    /// - Resolves each family through [`crate::fonts::family`]: `text`
    ///   falls back to the vendored [`FONT_SANS`], `mono` to [`FONT_MONO`];
    ///   `small`/`menu`/`window_title` fall back to the *resolved* `text`
    ///   family (not necessarily `FONT_SANS`) whenever the preference is
    ///   empty or unresolvable — matching [`FontPrefs`]'s `""`-means-"same
    ///   as text" convention.
    /// - Sets cosmic-text's generic `sans-serif`/`monospace` families to
    ///   whichever names actually resolved
    ///   (`fonts::set_generic_fallbacks`) — a safety net for bare, fontless
    ///   text from third-party widgets (every hyprnux-ui text carries an
    ///   explicit font, enforced by `tests/font_scan_guard.rs`; see that
    ///   function's own doc for why it's not a substitute).
    ///
    /// Keeps today's look byte-for-byte at `FontPrefs::default()`/
    /// `TitleScaling::default()` — guarded by
    /// `tokens::typography::tests::derive_of_default_prefs_matches_default_scale`.
    pub fn set_fonts(&mut self, prefs: &FontPrefs) {
        self.font_prefs = prefs.clone().clamped();
        self.typography = Typography::derive(&self.font_prefs, self.title_scaling);

        let token = Typography::default_scale();
        self.sizing = Sizing::grown_for_text(
            self.text_growth(),
            self.typography.window_title - token.window_title,
        )
        .with_chrome_dot(self.sizing.chrome_dot);

        // font-scan-allow: the vendored-fallback constants, passed as `resolve_family`'s fallback argument — its own sanctioned use, see `set_fonts`'s doc.
        let (text, text_name) = resolve_family(&self.font_prefs.family, FONT_SANS, FONT_SANS_NAME);
        let (mono, mono_name) = resolve_family(&self.font_prefs.mono, FONT_MONO, FONT_MONO_NAME); // font-scan-allow: see above
        let (small, small_name) = resolve_role_family(&self.font_prefs.small, text, &text_name);
        let (menu, menu_name) = resolve_role_family(&self.font_prefs.menu, text, &text_name);
        let (window_title, window_title_name) =
            resolve_role_family(&self.font_prefs.window_title, text, &text_name);

        self.fonts = FontFamilies {
            text,
            mono,
            small,
            menu,
            window_title,
        };
        // Recorded alongside each role's resolved family so
        // `font_at_weight` can snap a request to a weight the family
        // actually has, instead of handing cosmic-text one it doesn't (see
        // `fonts::nearest_weight`'s doc). Recomputed fresh every call —
        // never cached across `set_fonts` calls — so a later apply picks up
        // the vendored DM Sans/JetBrains Mono statics once `fonts::
        // load_fonts`'s `Task` has finished loading them, even if the very
        // first `set_fonts` ran before it did.
        self.font_weights = FontFamilyWeights {
            text: crate::fonts::available_weights(&text_name),
            mono: crate::fonts::available_weights(&mono_name),
            small: crate::fonts::available_weights(&small_name),
            menu: crate::fonts::available_weights(&menu_name),
            window_title: crate::fonts::available_weights(&window_title_name),
        };
        crate::fonts::set_generic_fallbacks(&text_name, &mono_name);
    }

    /// The resolved font faces — see [`FontFamilies`]'s doc. Set by
    /// [`Self::set_fonts`] (via [`Self::apply_appearance`]).
    pub fn fonts(&self) -> FontFamilies {
        self.fonts
    }

    /// How much bigger body text is than its token size, never below `1.0`
    /// — the factor [`Sizing::grown_for_text`] grows the text-bearing
    /// controls by, for any other text-sized dimension that must keep pace
    /// (the key column of `components::key_value`, the floating action
    /// bar's width).
    pub(crate) fn text_growth(&self) -> f32 {
        (self.typography.body / Typography::default_scale().body).max(1.0)
    }

    /// The last-applied `Appearance::fonts.scale` (`textScale`), clamped —
    /// the same value `typography()`'s derived sizes were grown from.
    /// Exposed directly so a consumer showing "125%" back to the user
    /// doesn't need to re-derive it from `typography().body`.
    pub fn text_scale(&self) -> f32 {
        self.font_prefs.scale
    }

    /// The last-applied `Appearance::fonts` (clamped) — the *requested*
    /// family names [`Self::fonts`]'s resolved [`FontFamilies`] were
    /// derived from. Exposed so a consumer (the showcase's type-ladder
    /// table, a future Settings preview) can show "requested vs resolved"
    /// without re-deriving anything or touching the font system's lock —
    /// this is a plain field read, unlike [`crate::fonts::family`].
    pub fn font_prefs(&self) -> &FontPrefs {
        &self.font_prefs
    }

    /// Which formula `typography()`'s `heading_small`/`heading_large`/
    /// `display` sizes were last grown with — see [`TitleScaling`]'s doc.
    pub fn title_scaling(&self) -> TitleScaling {
        self.title_scaling
    }

    /// Sets [`Self::title_scaling`] and immediately recomputes
    /// `typography()` from the last-applied `FontPrefs` (or the vendored
    /// defaults, if [`Self::set_fonts`] hasn't run yet) — mirrors
    /// [`Self::set_text_legibility`]'s set-then-recompute shape. Not driven
    /// by [`Self::apply_appearance`] (it's a design-system token, not an
    /// `Appearance` field — see [`TitleScaling`]'s doc); exposed directly
    /// so the showcase's future `--title-scaling` QA flag (H8) can
    /// override it.
    pub fn set_title_scaling(&mut self, scaling: TitleScaling) {
        self.title_scaling = scaling;
        self.typography = Typography::derive(&self.font_prefs, self.title_scaling);
    }

    /// A setting's label: body size, Medium weight, `text_primary`
    /// — the line that must dominate its row. `inactive` (the setting
    /// can't be changed right now) inks it `text_disabled`; size and weight
    /// stay, so a greyed row keeps the same hierarchy.
    pub fn setting_label(&self, inactive: bool) -> TextRole {
        TextRole {
            size: self.typography.body,
            font: self.font_at_weight(FontRole::Text, self.typography.weights.medium),
            color: if inactive {
                self.colors.text_disabled
            } else {
                self.colors.text_primary
            },
        }
    }

    /// A setting's description: caption size, the small font at
    /// Regular, `text_tertiary`, [`Self::setting_description_gap`] under
    /// its label — clearly quieter than [`Self::setting_label`]. `inactive`
    /// inks it `text_disabled` like the label, so it never outweighs a
    /// greyed label.
    pub fn setting_description(&self, inactive: bool) -> TextRole {
        TextRole {
            size: self.typography.caption,
            font: self.font_at_weight(FontRole::Small, self.typography.weights.regular),
            color: if inactive {
                self.colors.text_disabled
            } else {
                self.colors.text_tertiary
            },
        }
    }

    /// The space between a setting's label and its description: `xxs`.
    pub fn setting_description_gap(&self) -> f32 {
        self.spacing.xxs
    }

    /// Resolves `role`'s family at the nearest weight it actually has a
    /// face for to `weight`: `Weight::Medium` on a family that
    /// ships only Regular/Bold resolves to Regular, not to some other
    /// family entirely — see [`crate::fonts::nearest_weight`]'s doc for the
    /// exact CSS Fonts Level 4 §5.2 matching rule and
    /// [`FontFamilyWeights`]'s doc for where the "what does this family
    /// have" answer comes from.
    ///
    /// This is the one place every weighted font in this crate (and any
    /// consumer's own — `hyprnux-settings`' section titles/destructive
    /// labels, say) should build a `Font` from a role at a non-default
    /// weight; never construct `Font { weight, ..theme.fonts().<role> }` by
    /// hand (`tests/font_scan_guard.rs` keeps it that way). Cheap enough to
    /// call from `view()` — unlike [`crate::fonts::family`]/
    /// [`crate::fonts::available_weights`], it never touches the font
    /// system's lock; the weight list it reads was already computed at the
    /// last [`Self::set_fonts`] call.
    pub fn font_at_weight(&self, role: FontRole, weight: Weight) -> Font {
        let (base, available) = match role {
            FontRole::Text => (self.fonts.text, &self.font_weights.text),
            FontRole::Mono => (self.fonts.mono, &self.font_weights.mono),
            FontRole::Small => (self.fonts.small, &self.font_weights.small),
            FontRole::Menu => (self.fonts.menu, &self.font_weights.menu),
            FontRole::WindowTitle => (self.fonts.window_title, &self.font_weights.window_title),
        };
        // font-scan-allow: the one sanctioned raw weight override (see this fn's own doc above).
        Font {
            weight: crate::fonts::nearest_weight(weight, available),
            ..base
        }
    }

    /// [`Self::font_at_weight`] for [`FontRole::Text`] — the resolved
    /// `text` family (`fonts().text`, not hardcoded to [`FONT_SANS`]) at the
    /// nearest weight it actually has to `weight`. Replaces
    /// `tokens::typography::sans(weight)`, which is hardcoded to DM Sans.
    pub fn text_at_weight(&self, weight: Weight) -> Font {
        self.font_at_weight(FontRole::Text, weight)
    }

    // -- Token access --

    pub fn typography(&self) -> &Typography {
        &self.typography
    }
}
