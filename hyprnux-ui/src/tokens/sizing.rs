/// The default [`Sizing::chrome_dot`] (px).
pub(crate) const DEFAULT_CHROME_DOT: f32 = 16.0;

/// Fixed sizing tokens for common UI element dimensions.
#[derive(Debug, Clone, Copy)]
pub struct Sizing {
    /// Small icon (16.0)
    pub icon_small: f32,
    /// Medium icon (20.0)
    pub icon_medium: f32,
    /// Large icon (24.0)
    pub icon_large: f32,
    /// Custom title bar height (40.0) — the whole chrome strip, control
    /// cluster vertically centered within it.
    pub title_bar_height: f32,
    /// Sidebar width, expanded (240.0)
    pub sidebar_width: f32,
    /// Sidebar width, collapsed to an icon rail (56.0)
    pub sidebar_collapsed_width: f32,
    /// `NavStyle::Rail` icon-only rail width (72.0) — a decided,
    /// user-selectable shell-composition setting, see `hyprnux-ui`'s
    /// CONTRIBUTING.md, "Layout and shell".
    pub sidebar_rail_width: f32,
    /// A wide rail's width (80.0): `sidebar_rail_width` and one
    /// `spacing.xs` more, so its filling entries' one-line labels have room
    /// for names longer than a word.
    pub sidebar_rail_width_wide: f32,
    /// `NavStyle::Rail` nav item width (56.0) — the selected-state pill's
    /// width in the icon-above-label rail layout: `nav_item_rail`'s width,
    /// and in the 72px rail the room a filling entry takes (the rail less
    /// `spacing.xs` on each side). For anything sized to match an entry of
    /// that rail (a divider between entries).
    pub nav_rail_item_width: f32,
    /// Scrollbar thumb width (8.0)
    pub scrollbar_width: f32,
    /// Generic control height — the height every interactive control
    /// (button, input, nav item) should render at unless it has a more
    /// specific token (32.0)
    pub control_height: f32,
    /// Standard input height (32.0)
    pub input_height: f32,
    /// Standard button height (36.0)
    pub button_height: f32,
    /// Small button height (28.0)
    pub button_height_small: f32,
    /// Navigation item height (32.0)
    pub nav_item_height: f32,
    /// Switch (`primitives::toggle`/`switch`) size (20.0) — iced's toggler
    /// height, the track width following from it. Equal to `icon_medium`
    /// at the default text size, but a separate token because a switch is a
    /// control that grows with the text next to it, while icons do not
    /// (see [`Self::grown_for_text`]).
    pub toggle_size: f32,
    /// Navigation item leading icon size (18.0) — between `icon_small`(16)
    /// and `icon_medium`(20); the elevation-model brief specifies this row
    /// height/icon-size pairing explicitly for `nav_item`/`nav_item_icon_only`.
    pub nav_icon: f32,
    /// Badge height (20.0)
    pub badge_height: f32,
    /// Height of a count badge on a nav item or an icon button (16.0,
    /// `primitives::count_badge`); a one-digit count is a circle this wide.
    /// Grows with the text, like the controls.
    pub count_badge: f32,
    /// Diameter of the dot badge on an icon button (8.0).
    pub badge_dot: f32,
    /// Size of the glyph in a status badge on an icon button (10.0).
    pub count_badge_glyph: f32,
    /// Size of the icon before a `components::source_badge`'s label (12.0).
    pub badge_icon: f32,
    /// The widest a `components::source_badge` grows (160.0); a longer
    /// label is cut with "…". Grows with the text.
    pub source_badge_max_width: f32,
    /// The icon of a tile `components::app_card` (56.0).
    pub app_card_tile_icon: f32,
    /// The icon of a row `components::app_card` (40.0).
    pub app_card_row_icon: f32,
    /// A tile card's width on a shelf, where it has no column to fill
    /// (200.0). Grows with the text.
    pub app_card_tile_width: f32,
    /// `ChromeStyle::Dots` circle diameter (16.0) — the visible dot. The
    /// window controls' other sizes follow it in macOS's proportions (see
    /// [`Self::with_chrome_dot`]). macOS draws 12pt: on a 3840px-wide 35cm
    /// panel at scale 1.6 a logical px is 0.146mm against a Mac point's
    /// 0.2mm, so 16px is a Mac's dot at its physical size.
    pub chrome_dot: f32,
    /// `ChromeStyle::Dots` hit-cell width (27.0, `chrome_dot * 5/3`, macOS's
    /// 20pt pitch for a 12pt dot) — wider than the visible dot, with zero
    /// spacing between adjacent cells: the visible gap between dots is
    /// entirely the cell/dot difference either side.
    pub chrome_cell: f32,
    /// From the window's side edge to the nearest dot's edge (11.0,
    /// `chrome_dot * 2/3`, macOS's 8pt).
    pub chrome_edge: f32,
    /// The band at the window's top the controls are centered in (37.0,
    /// `chrome_dot * 7/3`, macOS's 28pt title bar).
    pub chrome_band: f32,
    /// Standard outer page gutter (24.0)
    pub gutter: f32,
    /// Max content width for `Reading`-width pages/forms/dialogs (960.0)
    pub reading_width: f32,
}

impl Sizing {
    /// A copy of [`Self::default_scale`] grown for a larger `textScale`, so
    /// text never clips or overflows its container — see
    /// `HyprnuxTheme::set_fonts`, this function's one caller:
    ///
    /// - every explicitly fixed, text-bearing control height
    ///   (`control_height`/`input_height`/`button_height`/
    ///   `button_height_small`/`nav_item_height`), the switch
    ///   (`toggle_size`, so it keeps its proportion to the label beside it)
    ///   and the expanded `sidebar_width` (its nav labels and footer rows
    ///   would otherwise spill into the content at 200 %) scale by `growth`;
    /// - `title_bar_height` grows by `window_title_extra` px, how much the
    ///   derived window-title size exceeds its token size, so the chrome
    ///   title (`components::window_chrome`) always fits its strip. Every
    ///   strip that aligns with it (`components::layout`'s sidebar and page
    ///   headers) reads the same token, so they stay level.
    ///
    /// Every other field (icon sizes, rail widths, the scrollbar, gutter,
    /// reading width, chrome dot/cell, `nav_rail_item_width`) is left at its
    /// default: they don't hold text. List rows (`components::lists::list_row`) and
    /// `primitives::selection::segmented_control` aren't backed by a
    /// dedicated height token at all — they size from content + padding,
    /// so they already grow with the derived body/label sizes without
    /// needing a token here.
    ///
    /// `growth` and `window_title_extra` are clamped to never shrink below
    /// the shipped default — callers pass `max(1.0, body'/T.body)`, but
    /// this is a second, belt-and-suspenders floor rather than trusting
    /// every call site to remember that.
    pub(crate) fn grown_for_text(growth: f32, window_title_extra: f32) -> Self {
        let growth = growth.max(1.0);
        let base = Self::default_scale();
        Self {
            control_height: base.control_height * growth,
            input_height: base.input_height * growth,
            button_height: base.button_height * growth,
            button_height_small: base.button_height_small * growth,
            nav_item_height: base.nav_item_height * growth,
            count_badge: base.count_badge * growth,
            source_badge_max_width: base.source_badge_max_width * growth,
            app_card_tile_width: base.app_card_tile_width * growth,
            toggle_size: base.toggle_size * growth,
            sidebar_width: base.sidebar_width * growth,
            title_bar_height: base.title_bar_height + window_title_extra.max(0.0),
            ..base
        }
    }

    pub(crate) fn default_scale() -> Self {
        Self {
            icon_small: 16.0,
            icon_medium: 20.0,
            icon_large: 24.0,
            title_bar_height: 40.0,
            sidebar_width: 240.0,
            sidebar_collapsed_width: 56.0,
            sidebar_rail_width: 72.0,
            sidebar_rail_width_wide: 80.0,
            nav_rail_item_width: 56.0,
            scrollbar_width: 8.0,
            control_height: 32.0,
            input_height: 32.0,
            button_height: 36.0,
            button_height_small: 28.0,
            nav_item_height: 32.0,
            toggle_size: 20.0,
            nav_icon: 18.0,
            badge_height: 20.0,
            count_badge: 16.0,
            badge_dot: 8.0,
            count_badge_glyph: 10.0,
            badge_icon: 12.0,
            source_badge_max_width: 160.0,
            app_card_tile_icon: 56.0,
            app_card_row_icon: 40.0,
            app_card_tile_width: 200.0,
            chrome_dot: 0.0,
            chrome_cell: 0.0,
            chrome_edge: 0.0,
            chrome_band: 0.0,
            gutter: 24.0,
            reading_width: 960.0,
        }
        .with_chrome_dot(DEFAULT_CHROME_DOT)
    }

    /// A copy with the window controls sized from a `dot` diameter in
    /// macOS's proportions (12pt dot, 20pt pitch, 8pt from the edge, a
    /// 28pt band), rounded to whole px: 12 gives exactly those, 16 (the
    /// default) 27/11/37.
    pub(crate) fn with_chrome_dot(self, dot: f32) -> Self {
        Self {
            chrome_dot: dot,
            chrome_cell: (dot * 5.0 / 3.0).round(),
            chrome_edge: (dot * 2.0 / 3.0).round(),
            chrome_band: (dot * 7.0 / 3.0).round(),
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The wide rail is the rail and one `spacing.xs` more.
    #[test]
    fn the_wide_rail_is_one_step_wider() {
        let sizing = Sizing::default_scale();
        let xs = crate::tokens::spacing::Spacing::default_scale().xs;
        assert_eq!(
            sizing.sidebar_rail_width_wide,
            sizing.sidebar_rail_width + xs
        );
    }

    /// A 12px dot is macOS's title bar exactly, in points.
    #[test]
    fn the_controls_keep_macos_proportions() {
        let mac = Sizing::default_scale().with_chrome_dot(12.0);
        assert_eq!(
            (
                mac.chrome_dot,
                mac.chrome_cell,
                mac.chrome_edge,
                mac.chrome_band
            ),
            (12.0, 20.0, 8.0, 28.0)
        );
        let shipped = Sizing::default_scale();
        assert_eq!(
            (
                shipped.chrome_dot,
                shipped.chrome_cell,
                shipped.chrome_edge,
                shipped.chrome_band
            ),
            (16.0, 27.0, 11.0, 37.0)
        );
    }
}
