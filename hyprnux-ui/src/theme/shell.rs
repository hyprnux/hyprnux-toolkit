//! Window and shell settings: chrome, window controls, navigation and
//! composition, the window's own theme and state, and applying an `Appearance`.

use super::*;

impl HyprnuxTheme {
    /// Sets which chrome cluster visual family the window controls render
    /// as — see [`ChromeStyle`]. Normally set via
    /// [`Self::apply_appearance`] (`Appearance::window_controls_style`);
    /// exposed directly too so the showcase's `--chrome-style` QA flag can
    /// override the cascade for A/B screenshotting.
    pub fn set_chrome_style(&mut self, style: ChromeStyle) {
        self.chrome_style = style;
    }

    /// Sets how the SUPER key shows on a keycap — see [`SuperKeyStyle`].
    /// Normally set via [`Self::apply_appearance`]
    /// (`Appearance::super_key_style`); the showcase's `--super-key` QA
    /// flag overrides it.
    pub fn set_super_key_style(&mut self, style: SuperKeyStyle) {
        self.super_key_style = style;
    }

    /// How the SUPER key shows on a keycap (`superKeyStyle`).
    pub fn super_key_style(&self) -> SuperKeyStyle {
        self.super_key_style
    }

    /// Sets how a secondary action button is drawn — see
    /// [`SecondaryButtonStyle`]. Normally set via [`Self::apply_appearance`]
    /// (`Appearance::secondary_button_style`); the showcase's
    /// `--secondary-button` flag overrides it.
    pub fn set_secondary_button_style(&mut self, style: SecondaryButtonStyle) {
        self.secondary_button_style = style;
    }

    /// The chosen secondary-button style. `Glass` is drawn as a pill of
    /// the compositor's glass where that glass is available
    /// ([`Self::secondary_on_glass`]), and as `Raised` everywhere else.
    pub fn secondary_button_style(&self) -> SecondaryButtonStyle {
        self.secondary_button_style
    }

    /// Whether an action button of `variant` is drawn on the compositor's
    /// glass right now: a glass secondary button while that glass is
    /// available.
    pub(crate) fn secondary_on_glass(&self, variant: ButtonVariant) -> bool {
        variant == ButtonVariant::Secondary
            && self.secondary_button_style == SecondaryButtonStyle::Glass
            && crate::primitives::glass::compositor_glass_active()
    }

    /// Sets where the window controls sit — see [`WindowControlsSide`].
    /// Normally set via [`Self::apply_appearance`]
    /// (`Appearance::window_controls_side`); the showcase's `--chrome-side`
    /// QA flag overrides it.
    pub fn set_chrome_side(&mut self, side: WindowControlsSide) {
        self.chrome_side = side;
    }

    /// Whether the app shows its menus in its own window (`true`) or hands
    /// them to the desktop's menu bar — `Appearance::show_app_menus`, read
    /// by `app_menu::AppMenus::view`.
    pub fn show_app_menus(&self) -> bool {
        self.show_app_menus
    }

    /// Overrides [`Self::show_app_menus`] until the next
    /// [`Self::apply_appearance`].
    pub fn set_show_app_menus(&mut self, show: bool) {
        self.show_app_menus = show;
    }

    /// Sets whether Hyprnux apps show their window title (the sidebar's
    /// brand) — normally via
    /// [`Self::apply_appearance`] (`Appearance::show_window_title`).
    pub fn set_show_window_title(&mut self, show: bool) {
        self.show_window_title = show;
    }

    /// Sets when the window controls show (`windowControls`) — normally via
    /// [`Self::apply_appearance`] (`Appearance::window_controls`).
    pub fn set_window_controls(&mut self, visibility: ChromeVisibility) {
        self.window_controls = visibility;
    }

    /// Sets which element occupies the sidebar/rail slot — see
    /// [`Self::shell_layout`]. Normally set via [`Self::apply_appearance`]
    /// (`Appearance::navigation_style`); exposed directly too so the
    /// showcase's `--nav` QA flag can override the cascade.
    pub fn set_nav_style(&mut self, style: NavStyle) {
        self.nav_style = style;
    }

    /// Sets how the sidebar/rail and content column meet the window glass
    /// and each other — see [`Self::shell_layout`]. Normally set via
    /// [`Self::apply_appearance`] (`Appearance::shell_composition`);
    /// exposed directly too so the showcase's `--composition` QA flag can
    /// override the cascade.
    pub fn set_shell_composition(&mut self, composition: ShellComposition) {
        self.shell_composition = composition;
    }

    /// The resolved `(NavStyle, ShellComposition)` pair `Appearance` last
    /// applied (see [`Self::apply_appearance`]) — a consumer builds its
    /// `app_shell_composed` call from this instead of hard-coding a
    /// layout, so `hyprnux-settings`'s Design System page toggle takes
    /// effect without an app-level code change. Both axes are decided,
    /// user-selectable settings — see CONTRIBUTING.md, "Layout and shell".
    pub fn shell_layout(&self) -> (NavStyle, ShellComposition) {
        (self.nav_style, self.shell_composition)
    }

    /// Applies every field of a loaded [`Appearance`] at once — the
    /// runtime-configurable counterpart to [`Self::new`].
    /// Every `hyprnux-ui` consumer calls this once at startup (after
    /// loading `appearance::cascade::load()`) and again on every
    /// `appearance::watch::subscription()`/
    /// `appearance::system_color_scheme_subscription()` emission.
    ///
    /// `system_scheme` resolves `ThemeMode::System` — the day/night
    /// rhythm computed by `appearance::daynight` (sunrise/sunset at
    /// the resolved location, or a fixed custom time window), not the
    /// desktop portal. Pass `None` if the system-theme
    /// subscription/one-shot hasn't answered yet — this falls back to
    /// `ColorScheme::Dark`, the same documented fallback
    /// `daynight`/`system_theme` themselves use, so a consumer is never
    /// left without an answer.
    pub fn apply_appearance(
        &mut self,
        appearance: &Appearance,
        system_scheme: Option<ColorScheme>,
    ) {
        // The shared rule (`hyprnux_appearance::appearance::scheme`):
        // `System` follows the day/night answer; the background has its say
        // in `apply_scheme`.
        self.system_dark = scheme::requested_dark(appearance.theme, system_scheme);
        self.set_dark(self.window_dark.unwrap_or(self.system_dark));
        self.set_roundness(appearance.roundness);
        self.set_increase_contrast(appearance.increase_contrast);
        // "Reduce Transparency" forces solid surfaces (`MaterialMode::Opaque`)
        // whatever the compositor can do — a user preference, independent of
        // the blur-capability probe (`HyprnuxTheme::new`'s `has_blur`, from
        // `hyprland::has_compositor_blur`), which already falls back to
        // `Opaque` on its own when hyprglass isn't loaded.
        self.set_reduce_transparency(appearance.reduce_transparency);
        self.set_reduce_motion(appearance.reduce_motion);
        self.set_background(&appearance.background);
        if let BackgroundMode::LiquidPreset { preset } = &appearance.background {
            if let Some(intensity) = GlassIntensity::from_preset_name(preset.as_str()) {
                self.set_glass_intensity(intensity);
            }
        }
        self.window_controls = appearance.window_controls;
        self.show_window_title = appearance.show_window_title;
        self.show_app_menus = appearance.show_app_menus;
        self.set_chrome_style(appearance.window_controls_style);
        self.set_chrome_side(appearance.window_controls_side);
        self.set_super_key_style(appearance.super_key_style);
        self.set_secondary_button_style(appearance.secondary_button_style);
        self.set_nav_style(appearance.navigation_style);
        self.set_shell_composition(appearance.shell_composition);
        self.set_text_legibility(appearance.text_legibility);
        self.set_accent(appearance.accent_color.as_deref());
        self.set_color_scheme(appearance.color_scheme.source, appearance.palette.clone());
        self.set_fonts(&appearance.fonts);
        self.glass_looks = appearance.glass_looks.clone();
        self.glass_dialog = appearance.glass_dialog.clone();
        self.recompute_glass_cache();
    }

    /// Resolves `Appearance::background` into the internal form
    /// `glass_config` reads. An absent, empty or malformed `Custom` hex
    /// color falls back to the current theme's own glass tint (see
    /// [`Self::default_background_tint`]) rather than erroring —
    /// `SolidBackground::from_custom` parses and clamps it.
    pub fn set_background(&mut self, mode: &BackgroundMode) {
        self.background_override = Some(match mode {
            BackgroundMode::LiquidPreset { preset } => BackgroundResolved::Preset(*preset),
            BackgroundMode::Custom { color, alpha } => {
                BackgroundResolved::Custom(SolidBackground::from_custom(color, *alpha))
            }
        });
        // An opaque solid color can change the rendered scheme, and
        // recolors `Role::Menu`/`Role::Dialog`'s glass tint too — see
        // `Self::glass`'s doc; `apply_scheme` refreshes both.
        self.apply_scheme();
    }

    /// Resolves [`Self::dark_mode`] from [`Self::requested_dark`] and the
    /// background: a "Solid color" at alpha >= 0.5 renders in the
    /// scheme whose text reads on it, whatever was asked —
    /// [`hyprnux_appearance::appearance::solid_color_scheme`], the rule the
    /// shell mirrors. Then re-resolves every token and the glass cache
    /// against it.
    pub(super) fn apply_scheme(&mut self) {
        self.dark_mode = match &self.background_override {
            Some(BackgroundResolved::Custom(solid)) => solid.scheme(self.requested_dark),
            _ => self.requested_dark,
        };
        self.colors = self.resolve_colors();
        self.recompute_glass_cache();
    }

    /// The color a "Solid color" background (`BackgroundMode::Custom`)
    /// uses when its `color` is absent, `""` or unparsable, as `"#RRGGBB"`:
    /// the theme's own glass tint, which differs between dark and light, so
    /// `appearance.json` ships no fixed default for it. For a settings UI
    /// that shows the effective color of an unset `background.color`.
    pub fn default_background_tint(dark: bool) -> String {
        let tint = internal_colors::glass_tint(dark);
        crate::appearance::format_hex_color(Color::from_rgb(tint.r, tint.g, tint.b))
    }

    /// The window-chrome configuration `Appearance` currently resolves to
    /// (`windowControls`/`showWindowTitle`/style/side), which
    /// `chrome::Controller::controls_overlay` and the sidebar's brand row
    /// render. `state` (live floating/pinned/fullscreen) is left at its
    /// default: `chrome::Controller::config` merges its own in, and the
    /// sidebar reads [`Self::window_state`].
    pub fn chrome_config(&self) -> ChromeConfig {
        ChromeConfig {
            show_title: self.show_window_title,
            visibility: self.window_controls,
            state: ChromeState::default(),
            hovered: false,
            style: self.chrome_style,
            side: self.chrome_side,
        }
    }

    /// Hands the theme the window's live state, so the sidebar's top row
    /// knows whether the window controls really show there (`Auto` hides
    /// them on a tiled window) and takes their room only then.
    /// Set through `chrome::Controller::sync_theme`, which an app calls
    /// after each `Controller::update`. Until then, the row keeps the
    /// floating window's room.
    pub fn set_window_state(&mut self, state: ChromeState) {
        self.window_state = Some(state);
    }

    /// See [`Self::set_window_state`].
    pub fn window_state(&self) -> Option<ChromeState> {
        self.window_state
    }

    /// Sets this window's own light/dark choice over the desktop's:
    /// `Some(dark)` wins over every later [`Self::apply_appearance`], even
    /// when the desktop's theme changes meanwhile; `None` goes back to the
    /// desktop's. Kept in memory only: nothing is written, so the desktop,
    /// the shell and the other apps never see it, and it's gone when the
    /// app closes. The desktop's own setting stays Settings › Appearance.
    pub fn set_window_theme(&mut self, dark: Option<bool>) {
        self.window_dark = dark;
        self.set_dark(dark.unwrap_or(self.system_dark));
    }

    /// See [`Self::set_window_theme`].
    pub fn window_theme(&self) -> Option<bool> {
        self.window_dark
    }

    /// What the window's light/dark switch does: the opposite of
    /// the desktop's theme for this window while it follows the desktop,
    /// and back to the desktop's once it has its own. Returns whether the
    /// window is now dark, for the compositor's theme tag
    /// (`hyprland::signal_theme`).
    pub fn toggle_window_theme(&mut self) -> bool {
        let next = match self.window_dark {
            Some(_) => None,
            None => Some(!self.system_dark),
        };
        self.set_window_theme(next);
        self.is_dark()
    }
}
