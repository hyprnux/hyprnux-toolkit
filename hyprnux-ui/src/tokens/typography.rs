use iced::font::Weight;
use iced::{Font, Pixels};

/// The UI sans font family — DM Sans, vendored under `assets/fonts/` and
/// loaded via [`crate::fonts::load_fonts`]. Applied to every text primitive.
pub const FONT_SANS: Font = Font::with_name("DM Sans");

/// The monospace font family — JetBrains Mono, vendored under
/// `assets/fonts/` and loaded via [`crate::fonts::load_fonts`]. Applied by
/// `primitives::text::mono()`.
pub const FONT_MONO: Font = Font::with_name("JetBrains Mono");

/// [`FONT_SANS`]'s family name as a plain string — the vendored fallback
/// [`crate::theme::HyprnuxTheme::set_fonts`] resolves `fontFamily` to when
/// it's empty or not installed, and what `tools/design-tokens` exports.
pub const FONT_SANS_NAME: &str = "DM Sans";

/// [`FONT_MONO`]'s family name as a plain string — same role as
/// [`FONT_SANS_NAME`], for `fontFamilyMono`.
pub const FONT_MONO_NAME: &str = "JetBrains Mono";

/// Returns [`FONT_SANS`] at the given weight. DM Sans ships as three static
/// weights (Regular/Medium/SemiBold) — any other `Weight` falls back to
/// whichever of those the font backend matches closest.
pub const fn sans(weight: Weight) -> Font {
    // font-scan-allow: DM Sans's own weight, not a theme's resolved family — see this fn's doc.
    Font {
        weight,
        ..FONT_SANS
    }
}

/// `weight` as a CSS weight number (`Normal` = 400, `Semibold` = 600…):
/// `iced::font::Weight` has no numeric accessor of its own, and
/// `tools/design-tokens` exports [`FontWeights`] in these numbers.
pub const fn css_weight(weight: Weight) -> u16 {
    match weight {
        Weight::Thin => 100,
        Weight::ExtraLight => 200,
        Weight::Light => 300,
        Weight::Normal => 400,
        Weight::Medium => 500,
        Weight::Semibold => 600,
        Weight::Bold => 700,
        Weight::ExtraBold => 800,
        Weight::Black => 900,
    }
}

/// The three DM Sans weights the toolkit's own text roles use (`assets/fonts/`
/// embeds all nine, see [`crate::fonts::EMBEDDED`]).
#[derive(Debug, Clone, Copy)]
pub struct FontWeights {
    pub regular: Weight,
    pub medium: Weight,
    pub semibold: Weight,
}

impl FontWeights {
    pub(crate) fn default_scale() -> Self {
        Self {
            regular: Weight::Normal,
            medium: Weight::Medium,
            semibold: Weight::Semibold,
        }
    }
}

/// Whether title sizes (`heading_small`/`heading_large`/`display`) grow
/// **additively** or **proportionally** with `textScale` — see
/// [`Typography::derive`]'s doc for the exact formula. A design-system
/// token (`HyprnuxTheme::title_scaling`/`set_title_scaling`), not a literal
/// in code, so it can be synced to the shell (`tools/design-tokens` writes
/// it as `typography.titleScaling`) and A/B-tested from the showcase.
///
/// `Additive` is the shipped default: titles grow by the same
/// px as body text, so they stay larger than it at every scale, unlike
/// `Proportional` which can put a title *below* body size at large scales.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TitleScaling {
    #[default]
    Additive,
    Proportional,
}

impl TitleScaling {
    /// The design-token string this variant is synced to the shell as —
    /// `"additive"` / `"proportional"`.
    pub fn as_str(self) -> &'static str {
        match self {
            TitleScaling::Additive => "additive",
            TitleScaling::Proportional => "proportional",
        }
    }
}

/// Typographic scale for all text in the design system.
/// Each level maps to a specific semantic use — never use raw float sizes.
#[derive(Debug, Clone, Copy)]
pub struct Typography {
    /// Page titles (32.0, weight `medium`)
    pub display: f32,
    /// Section titles (20.0, weight `semibold`)
    pub heading_large: f32,
    /// Subsection titles, card headers (16.0, weight `semibold`)
    pub heading_small: f32,
    /// Primary content (14.0, weight `regular`)
    pub body: f32,
    /// Secondary info, descriptions (12.0, weight `regular`)
    pub caption: f32,
    /// Metadata, subtle details (11.0, weight `medium`)
    pub label: f32,
    /// Monospace — code, paths, config values (13.0, `FONT_MONO`)
    pub mono: f32,
    /// Dropdown/menu rows — `components::menu_panel`, `menu_button`,
    /// context menus (14.0). KDE "Menu" size.
    pub menu: f32,
    /// The in-app window-chrome title — `components::window_chrome`
    /// (16.0, today rendered at `heading_small`). KDE "Window title" size.
    pub window_title: f32,
    /// The three DM Sans weights the text roles use.
    pub weights: FontWeights,
    /// Which formula [`Self::derive`] grew `heading_small`/`heading_large`/
    /// `display` with — carried on the derived scale itself so a consumer
    /// reading `theme.typography().title_scaling` can tell which mode
    /// produced these numbers without a separate query.
    pub title_scaling: TitleScaling,
    /// Optical top-padding (px) applied to a label centered by a
    /// `center_y`-sized wrapper (e.g. `components::layout::nav_item`), for
    /// when a font's ascent/descent isn't visually symmetric around its own
    /// line and the label reads slightly high/low even after
    /// `line_height(Relative(1.0))` removes the line-box leading. `0.0`
    /// by default (no correction applied for DM Sans) — a documented hook,
    /// deliberately not a magic literal at the call site.
    pub label_optical_offset_y: f32,
}

impl Typography {
    pub(crate) fn default_scale() -> Self {
        Self {
            display: 32.0,
            heading_large: 20.0,
            heading_small: 16.0,
            body: 14.0,
            caption: 12.0,
            label: 11.0,
            mono: 13.0,
            menu: 14.0,
            window_title: 16.0,
            weights: FontWeights::default_scale(),
            title_scaling: TitleScaling::default(),
            label_optical_offset_y: 0.0,
        }
    }

    /// Derives a full type scale from user font-size/scale preferences —
    /// the executable form of the type-scale size formula (see
    /// `docs/type-scale-vectors.json`, this function's own checked-in test
    /// vectors, generated by an independent float64 script).
    ///
    /// `title_scaling` is a theme-level token
    /// (`HyprnuxTheme::title_scaling`), not part of `prefs` itself, since
    /// it's a design decision shared by every consumer, not a per-user
    /// preference.
    ///
    /// Every intermediate below is computed in `f64`, evaluated left to
    /// right exactly as written here (and in that script), so this
    /// function and the shell's future JS port round the same way
    /// bit-for-bit. With `prefs == FontPrefs::default()` and
    /// `title_scaling == TitleScaling::Additive`, every `px()` below
    /// reduces to its own input's default size unchanged — guarded by
    /// [`default_scale`](Self::default_scale) equality
    /// (`typography::tests::derive_of_default_prefs_matches_default_scale`).
    pub fn derive(prefs: &crate::appearance::FontPrefs, title_scaling: TitleScaling) -> Self {
        /// `px(x) = max(9, floor(x + 0.5))` — a whole px, identical to the
        /// design doc's Rust/JS formula.
        fn px(x: f64) -> f32 {
            (x + 0.5).floor().max(9.0) as f32
        }

        let t = Self::default_scale();
        let prefs = prefs.clone().clamped();
        let a = prefs.sizes;
        let s = prefs.scale as f64;

        let body = px(a.body as f64 * s);
        let caption = px(a.caption as f64 * s);
        let label = px(a.caption as f64 * t.label as f64 / t.caption as f64 * s);
        let mono = px(a.mono as f64 * s);
        let menu = px(a.menu as f64 * s);
        let window_title = px(a.window_title as f64 * s);

        // Titles: `r(role) = T.role / T.heading_small`, `d = a.body * (s - 1)`.
        let d = a.body as f64 * (s - 1.0);
        let title = |role: f64| -> f32 {
            let r = role / t.heading_small as f64;
            match title_scaling {
                TitleScaling::Additive => px(a.heading as f64 * r + d),
                TitleScaling::Proportional => px(a.heading as f64 * r * s),
            }
        };
        let heading_small = title(t.heading_small as f64);
        let heading_large = title(t.heading_large as f64);
        let display = title(t.display as f64);

        Self {
            display,
            heading_large,
            heading_small,
            body,
            caption,
            label,
            mono,
            menu,
            window_title,
            weights: t.weights,
            title_scaling,
            label_optical_offset_y: t.label_optical_offset_y,
        }
    }

    pub fn display_px(&self) -> Pixels {
        self.display.into()
    }

    pub fn heading_large_px(&self) -> Pixels {
        self.heading_large.into()
    }

    pub fn heading_small_px(&self) -> Pixels {
        self.heading_small.into()
    }

    pub fn body_px(&self) -> Pixels {
        self.body.into()
    }

    pub fn caption_px(&self) -> Pixels {
        self.caption.into()
    }

    pub fn label_px(&self) -> Pixels {
        self.label.into()
    }

    pub fn mono_px(&self) -> Pixels {
        self.mono.into()
    }

    pub fn menu_px(&self) -> Pixels {
        self.menu.into()
    }

    pub fn window_title_px(&self) -> Pixels {
        self.window_title.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shipped weights export as the CSS numbers the shell reads.
    #[test]
    fn the_shipped_weights_are_400_500_600() {
        let weights = FontWeights::default_scale();
        assert_eq!(css_weight(weights.regular), 400);
        assert_eq!(css_weight(weights.medium), 500);
        assert_eq!(css_weight(weights.semibold), 600);
    }
    use crate::appearance::{FontPrefs, FontSizes};

    #[test]
    fn derive_of_default_prefs_matches_default_scale() {
        let derived = Typography::derive(&FontPrefs::default(), TitleScaling::Additive);
        let default = Typography::default_scale();
        assert_eq!(derived.display, default.display);
        assert_eq!(derived.heading_large, default.heading_large);
        assert_eq!(derived.heading_small, default.heading_small);
        assert_eq!(derived.body, default.body);
        assert_eq!(derived.caption, default.caption);
        assert_eq!(derived.label, default.label);
        assert_eq!(derived.mono, default.mono);
        assert_eq!(derived.menu, default.menu);
        assert_eq!(derived.window_title, default.window_title);
    }

    /// Runs `docs/type-scale-vectors.json` — computed independently by
    /// an independent script (float64, same left-to-right
    /// evaluation order), not derived from this file — against
    /// [`Typography::derive`], the same convention
    /// `cascade::tests::merge_vectors_match_expected` uses for the
    /// appearance-cascade merge.
    #[test]
    fn type_scale_vectors_match_expected() {
        #[derive(serde::Deserialize)]
        struct VectorFile {
            vectors: Vec<Vector>,
        }
        #[derive(serde::Deserialize)]
        struct Vector {
            name: String,
            #[serde(rename = "textScale")]
            text_scale: f32,
            #[serde(rename = "fontSizes")]
            font_sizes: VectorSizes,
            #[serde(rename = "titleScaling")]
            title_scaling: String,
            expected: VectorExpected,
        }
        #[derive(serde::Deserialize)]
        struct VectorSizes {
            body: f32,
            caption: f32,
            heading: f32,
            mono: f32,
            menu: f32,
            #[serde(rename = "windowTitle")]
            window_title: f32,
        }
        #[derive(serde::Deserialize)]
        struct VectorExpected {
            display: f32,
            #[serde(rename = "headingLarge")]
            heading_large: f32,
            #[serde(rename = "headingSmall")]
            heading_small: f32,
            body: f32,
            caption: f32,
            label: f32,
            mono: f32,
            menu: f32,
            #[serde(rename = "windowTitle")]
            window_title: f32,
        }

        let text = include_str!("../../docs/type-scale-vectors.json");
        let file: VectorFile = serde_json::from_str(text).expect("vectors file is valid JSON");
        assert!(!file.vectors.is_empty(), "vectors file must not be empty");

        for vector in file.vectors {
            let title_scaling = match vector.title_scaling.as_str() {
                "additive" => TitleScaling::Additive,
                "proportional" => TitleScaling::Proportional,
                other => panic!("vector {:?}: unknown titleScaling {other:?}", vector.name),
            };
            let prefs = FontPrefs {
                scale: vector.text_scale,
                sizes: FontSizes {
                    body: vector.font_sizes.body,
                    caption: vector.font_sizes.caption,
                    heading: vector.font_sizes.heading,
                    mono: vector.font_sizes.mono,
                    menu: vector.font_sizes.menu,
                    window_title: vector.font_sizes.window_title,
                },
                ..FontPrefs::default()
            };

            let derived = Typography::derive(&prefs, title_scaling);
            assert_eq!(
                derived.display, vector.expected.display,
                "vector {:?}: display",
                vector.name
            );
            assert_eq!(
                derived.heading_large, vector.expected.heading_large,
                "vector {:?}: heading_large",
                vector.name
            );
            assert_eq!(
                derived.heading_small, vector.expected.heading_small,
                "vector {:?}: heading_small",
                vector.name
            );
            assert_eq!(
                derived.body, vector.expected.body,
                "vector {:?}: body",
                vector.name
            );
            assert_eq!(
                derived.caption, vector.expected.caption,
                "vector {:?}: caption",
                vector.name
            );
            assert_eq!(
                derived.label, vector.expected.label,
                "vector {:?}: label",
                vector.name
            );
            assert_eq!(
                derived.mono, vector.expected.mono,
                "vector {:?}: mono",
                vector.name
            );
            assert_eq!(
                derived.menu, vector.expected.menu,
                "vector {:?}: menu",
                vector.name
            );
            assert_eq!(
                derived.window_title, vector.expected.window_title,
                "vector {:?}: window_title",
                vector.name
            );
        }
    }
}
