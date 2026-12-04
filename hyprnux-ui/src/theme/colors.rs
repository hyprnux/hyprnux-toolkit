//! Colors: light/dark, the color scheme source and palette, the accent and text legibility.

use super::*;

impl HyprnuxTheme {
    /// Explicitly set dark mode.
    ///
    /// Sets the *requested* scheme: [`Self::is_dark`] can still differ
    /// under an opaque "Solid color" background (see
    /// [`Self::set_background`]).
    pub fn set_dark(&mut self, dark: bool) {
        self.requested_dark = dark;
        self.apply_scheme();
    }

    /// Resolves `colors` from the current `dark_mode`/`text_legibility`/
    /// `accent_override`/`color_scheme_source`/`palette` quintuple — the one
    /// place `SemanticColors::dark()`/`light_tuned()` is chosen and every
    /// accent-derived field is applied on top, so
    /// `set_dark`/`toggle`/`set_text_legibility`/`set_accent`/
    /// `set_color_scheme` can never independently disagree on which values
    /// are live.
    ///
    /// The resolution itself is
    /// [`hyprnux_appearance::color::semantic::SemanticColors::resolve_for`]
    /// — a pure function of exactly these five inputs, so a non-`iced` tool
    /// (`hyprnux-desktop-sync`'s KDE/GTK color-scheme generator, later a
    /// portal daemon) can call it directly and reproduce the exact same
    /// `accent`/`accent_strong`/`accent_container`/`accent_glyph_fill`/
    /// `accent_graphic`/`border_focus`/`chrome_pin` this method resolves
    /// to. See that
    /// function's own doc for the full rule set (the `accent_override`
    /// darken-in-light-mode math, and the wallpaper-palette
    /// path once [`Self::color_scheme_source`] is
    /// [`ColorSchemeSource::Wallpaper`] and [`Self::palette`] is loaded).
    /// This method is just the `Rgba <-> iced::Color` bridge around it —
    /// see [`crate::tokens::colors::resolve_for`].
    pub(super) fn resolve_colors(&self) -> SemanticColors {
        crate::tokens::colors::resolve_for(
            self.dark_mode,
            self.text_legibility,
            self.accent_override,
            self.color_scheme_source,
            self.palette.as_ref(),
        )
    }

    /// Which accent source [`Self::resolve_colors`] reads, and the loaded
    /// palette (if any) it reads from — see that method's doc for exactly
    /// how `source == Wallpaper` with a loaded `palette` changes `accent`/
    /// `accent_strong`/`border_focus`/`chrome_pin`/`accent_container`.
    /// `source == Accent`, or `Wallpaper` with `palette: None` (no
    /// `palette.json` loaded yet — a missing, unreadable or malformed file,
    /// see [`crate::appearance::palette::load_palette`]), both fall back to
    /// exactly the `accent_override`/token-default path, unchanged.
    /// Normally set via [`Self::apply_appearance`]
    /// (`Appearance::color_scheme`/`Appearance::palette`); exposed directly
    /// too so the showcase's `--palette-file` QA flag can override the
    /// cascade, same convention as [`Self::set_accent`].
    pub fn set_color_scheme(&mut self, source: ColorSchemeSource, palette: Option<Palette>) {
        self.color_scheme_source = source;
        self.palette = palette;
        self.colors = self.resolve_colors();
    }

    /// The palette [`Self::resolve_colors`] currently reads, if any — for a
    /// consumer (the showcase's Color Scheme page) that wants the loaded
    /// palette's full role set (`primary_container`, and every role kept in
    /// [`crate::appearance::SchemeRoles::other`]) beyond the two
    /// [`SemanticColors`] derives.
    pub fn palette(&self) -> Option<&Palette> {
        self.palette.as_ref()
    }

    /// Which accent source [`Self::resolve_colors`] currently reads — see
    /// [`Self::set_color_scheme`].
    pub fn color_scheme_source(&self) -> ColorSchemeSource {
        self.color_scheme_source
    }

    /// The desktop-wide accent color override — see [`Self::resolve_colors`]'s
    /// doc for exactly which colors re-derive and how. `accent_color` is
    /// `"#rrggbb"`; `None` or an unparsable string clears the override
    /// (`accent`/`accent_strong`/`border_focus`/`chrome_pin` all fall back
    /// to their built-in token values) — same tolerant-degrade convention as
    /// [`Self::set_background`]. Normally set via [`Self::apply_appearance`]
    /// (`Appearance::accent_color`); exposed directly too so the showcase's
    /// `--accent` QA flag can override the cascade.
    pub fn set_accent(&mut self, accent_color: Option<&str>) {
        self.accent_override = accent_color.and_then(crate::appearance::parse_hex_color);
        self.colors = self.resolve_colors();
    }

    /// Which light-mode muted-ink tuning `colors()` currently resolves to —
    /// see [`TextLegibility`].
    pub fn text_legibility(&self) -> TextLegibility {
        self.text_legibility
    }

    /// Sets the light-mode muted-ink tuning and immediately rebuilds
    /// `colors()` so callers reading `theme.colors()` right after see it —
    /// normally set via [`Self::apply_appearance`]
    /// (`Appearance::text_legibility`); exposed directly too so the
    /// showcase's `--text-legibility` QA flag can override the cascade.
    pub fn set_text_legibility(&mut self, legibility: TextLegibility) {
        self.text_legibility = legibility;
        self.colors = self.resolve_colors();
    }
}
