//! The iced style adapters: buttons, inputs, scrollbars, progress, togglers,
//! sliders, pick lists, checkboxes and radios.

use super::*;

impl HyprnuxTheme {
    /// Produce the iced `Theme` matching the current mode.
    /// Uses the Glass Dark / Glass Light custom palette.
    pub fn iced_theme(&self) -> Theme {
        let name = if self.dark_mode {
            "Hyprnux Dark"
        } else {
            "Hyprnux Light"
        };
        Theme::custom(
            name.to_string(),
            iced::theme::Palette {
                background: Color::TRANSPARENT,
                text: self.colors.text_primary,
                primary: self.colors.accent,
                success: self.colors.success,
                danger: self.colors.danger,
                warning: self.colors.warning,
            },
        )
    }

    // -- Internal style helpers (used by primitives/components) --

    /// Returns a container style closure for a material tier at a given
    /// elevation. The fill alpha comes from `resolve_tier_alpha`, which
    /// picks glass or opaque per `material_mode()` — see that fn's doc.
    /// Public so a consumer can build a bespoke `container` at a specific
    /// tier/elevation pairing that none of `components::surfaces`' named
    /// presets cover.
    pub fn surface_style(
        &self,
        level: SurfaceLevel,
        elevation: Elevation,
    ) -> impl Fn(&Theme) -> container::Style {
        materials::surface_style(
            level,
            elevation,
            self.dark_mode,
            self.surface_tint_for(level),
            self.resolve_tier_alpha(level),
            self.radii_for(level),
        )
    }

    /// The fill [`Self::surface_style`] draws for `level`, as a color: for a
    /// control that layers a hover over the surface itself.
    pub(crate) fn surface_fill(&self, level: SurfaceLevel) -> Color {
        materials::surface_fill(self.surface_tint_for(level), self.resolve_tier_alpha(level))
    }

    /// An action button's style: [`Self::button_style`], except that a
    /// `Secondary` button follows [`Self::secondary_button_style`]: a raised
    /// pill when it isn't flat (a glass one is drawn raised wherever the
    /// compositor's glass isn't there to hold it). Only buttons that run an
    /// action take it; chips, segmented controls and pickers keep
    /// [`Self::button_style`].
    pub fn action_button_style(&self, variant: ButtonVariant) -> ButtonStyleFn {
        if variant == ButtonVariant::Secondary
            && self.secondary_button_style != SecondaryButtonStyle::Flat
        {
            Box::new(self.raised_secondary_style())
        } else {
            Box::new(self.button_style(variant))
        }
    }

    /// The raised secondary button: a pill of `hyprnux_appearance::button`'s
    /// fill, lift, hairline and shadow, at the control's own height.
    fn raised_secondary_style(
        &self,
    ) -> impl Fn(&Theme, iced::widget::button::Status) -> iced::widget::button::Style {
        use iced::widget::button::{Status, Style};

        let spec = hyprnux_appearance::button::raised_button(self.dark_mode);
        let tier = self.surface_fill(SurfaceLevel::from_tier(spec.fill));
        let fill = mix(
            tier,
            Color {
                a: tier.a,
                ..Color::WHITE
            },
            spec.lift,
        );
        let edge = if self.dark_mode {
            Color::WHITE
        } else {
            Color::BLACK
        };
        let edge = Color {
            a: spec.border_alpha,
            ..edge
        };
        let shadow = Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, spec.shadow.alpha),
            offset: iced::Vector::new(0.0, spec.shadow.offset_y),
            blur_radius: spec.shadow.blur,
        };
        let colors = self.colors;
        let radius = self.radii.pill;
        // Hover moves the fill away from the page: toward white in dark
        // mode, toward black in light mode.
        let hover_toward = if self.dark_mode {
            Color::WHITE
        } else {
            Color::BLACK
        };
        move |_theme: &Theme, status: Status| {
            let (background, shadow) = match status {
                Status::Active => (fill, shadow),
                Status::Hovered => (mix(fill, hover_toward, spec.hover_mix), shadow),
                // Pressed sinks toward the page: a smaller shadow.
                Status::Pressed => (
                    mix(fill, Color::BLACK, spec.pressed_mix),
                    Shadow {
                        color: scale_alpha(shadow.color, spec.pressed_shadow_scale),
                        offset: shadow.offset * spec.pressed_shadow_scale,
                        ..shadow
                    },
                ),
                Status::Disabled => (scale_alpha(fill, spec.disabled_alpha), Shadow::default()),
            };
            let text_color = if status == Status::Disabled {
                colors.text_disabled
            } else {
                colors.text_primary
            };
            Style {
                background: Some(background.into()),
                text_color,
                border: Border {
                    color: edge,
                    width: 1.0,
                    radius: radius.into(),
                },
                shadow,
                snap: true,
            }
        }
    }

    /// Maps a `ButtonVariant` to the corresponding token-driven button style,
    /// with a full idle/hover/pressed/disabled matrix. Radius always comes
    /// from `radii_for(SurfaceLevel::Regular)` so `roundness` applies to
    /// every button uniformly, regardless of variant.
    ///
    /// Keyboard focus: iced 0.14's `button::Status` has no `Focused`
    /// variant — only `text_input`/`text_editor` implement the focus
    /// operation in this iced version — so a `border_focus` ring on Tab
    /// isn't representable here. Deferred to whichever phase adds a custom
    /// focus-management layer (now `components::focus`).
    pub fn button_style(
        &self,
        variant: ButtonVariant,
    ) -> impl Fn(&Theme, iced::widget::button::Status) -> iced::widget::button::Style {
        use iced::widget::button::{Status, Style};

        let colors = self.colors;
        let dark = self.dark_mode;
        let radius = self.radii_for(SurfaceLevel::Regular);
        let tint = self.surface_tint_for(SurfaceLevel::Regular);
        let regular_alpha = self.resolve_tier_alpha(SurfaceLevel::Regular);
        let regular_fill = Color::from_rgba(tint.r, tint.g, tint.b, regular_alpha);
        let lighten = if dark { Color::WHITE } else { Color::BLACK };
        let darken = Color::BLACK;

        move |_theme: &Theme, status: Status| {
            let (background, text_color, border_color, border_width) = match variant {
                ButtonVariant::Primary => {
                    // `accent_strong`, not plain `accent`: this fill always
                    // carries a `text_on_accent` label (this button's own
                    // text, `chip`'s selected pill, `segmented_control`'s
                    // active segment) — see `SemanticColors::accent_strong`'s
                    // doc.
                    let base = colors.accent_strong;
                    let bg = match status {
                        Status::Active => base,
                        Status::Hovered => mix(base, lighten, 0.12),
                        Status::Pressed => mix(base, darken, 0.16),
                        Status::Disabled => scale_alpha(base, 0.35),
                    };
                    let text = if status == Status::Disabled {
                        colors.text_disabled
                    } else {
                        colors.text_on_accent
                    };
                    (bg, text, Color::TRANSPARENT, 0.0)
                }
                ButtonVariant::Danger => {
                    let base = colors.danger;
                    let bg = match status {
                        Status::Active => base,
                        Status::Hovered => mix(base, lighten, 0.12),
                        Status::Pressed => mix(base, darken, 0.16),
                        Status::Disabled => scale_alpha(base, 0.35),
                    };
                    let text = if status == Status::Disabled {
                        colors.text_disabled
                    } else {
                        colors.text_on_accent
                    };
                    (bg, text, Color::TRANSPARENT, 0.0)
                }
                ButtonVariant::Secondary => {
                    let (bg, border) = match status {
                        Status::Active => (regular_fill, colors.border_subtle),
                        Status::Hovered => {
                            (mix(regular_fill, lighten, 0.06), colors.border_emphasis)
                        }
                        Status::Pressed => {
                            (mix(regular_fill, darken, 0.08), colors.border_emphasis)
                        }
                        Status::Disabled => (scale_alpha(regular_fill, 0.6), colors.border_subtle),
                    };
                    let text = if status == Status::Disabled {
                        colors.text_disabled
                    } else {
                        colors.text_primary
                    };
                    (bg, text, border, 1.0)
                }
                ButtonVariant::Ghost => {
                    let bg = match status {
                        Status::Active => Color::TRANSPARENT,
                        Status::Hovered => colors.hover_overlay,
                        Status::Pressed => colors.pressed_overlay,
                        Status::Disabled => Color::TRANSPARENT,
                    };
                    let text = if status == Status::Disabled {
                        colors.text_disabled
                    } else {
                        colors.text_primary
                    };
                    (bg, text, Color::TRANSPARENT, 0.0)
                }
            };

            Style {
                background: Some(background.into()),
                text_color,
                border: Border {
                    color: border_color,
                    width: border_width,
                    radius: radius.into(),
                },
                shadow: Shadow::default(),
                snap: true,
            }
        }
    }

    /// Returns the text input style closure. Thick-tier fill, `border_subtle`
    /// idle -> `border_emphasis` hover -> `border_focus` (2px) focused;
    /// placeholder `text_disabled`, about half-way between the value's ink
    /// and the field (the GNOME and macOS convention), so a hint such as
    /// "eng+fra" never reads like a typed value (`text_tertiary` is too
    /// close to `text_primary`); selection accent at
    /// 30% alpha; disabled dims the fill and switches value text to
    /// `text_disabled`.
    ///
    /// `invalid`: the shared error state for `text_field_validated` and
    /// `password_field` (`Status::Disabled` is unaffected — a disabled field
    /// never also renders as an error). Border swaps to `colors.danger` at
    /// every non-disabled status (idle/hover keep 1px, focused keeps 2px —
    /// same widths as the non-error path, so the error state never shifts
    /// layout), and the fill gets a faint `danger` tint mixed in (`mix`,
    /// 10%) so the "border/tint" error cue reads even where the border
    /// alone would be easy to miss (low-vibrancy glass, colorblind users).
    pub(crate) fn input_style(
        &self,
        invalid: bool,
    ) -> impl Fn(&Theme, iced::widget::text_input::Status) -> iced::widget::text_input::Style {
        use iced::widget::text_input::{Status, Style};

        let colors = self.colors;
        let radius = self.radii_for(SurfaceLevel::Regular);
        let tint = self.surface_tint_for(SurfaceLevel::Thick);
        let thick_alpha = self.resolve_tier_alpha(SurfaceLevel::Thick);
        let base_fill = Color::from_rgba(tint.r, tint.g, tint.b, thick_alpha);
        let fill = if invalid {
            mix(base_fill, colors.danger, 0.10)
        } else {
            base_fill
        };
        let selection = scale_alpha(colors.accent, 0.30);
        let placeholder = self.placeholder_ink();
        let idle_border = if invalid {
            colors.danger
        } else {
            colors.border_subtle
        };
        let hover_border = if invalid {
            colors.danger
        } else {
            colors.border_emphasis
        };
        let focus_border = if invalid {
            colors.danger
        } else {
            colors.border_focus
        };

        move |_theme: &Theme, status: Status| {
            let (background, border_color, border_width, value) = match status {
                Status::Active => (fill, idle_border, 1.0, colors.text_primary),
                Status::Hovered => (fill, hover_border, 1.0, colors.text_primary),
                Status::Focused { .. } => (fill, focus_border, 2.0, colors.text_primary),
                Status::Disabled => (
                    scale_alpha(fill, 0.6),
                    colors.border_subtle,
                    1.0,
                    colors.text_disabled,
                ),
            };
            Style {
                background: background.into(),
                border: Border {
                    color: border_color,
                    width: border_width,
                    radius: radius.into(),
                },
                icon: colors.text_secondary,
                placeholder,
                value,
                selection,
            }
        }
    }

    /// Returns the scrollable style closure. A 6px rounded scroller drawn
    /// with `border_subtle` idle / `border_emphasis` hover or dragged, over a
    /// fully transparent rail (no visible track background or border).
    ///
    /// Note: iced 0.14 fixes scrollbar geometry (width/margin/scroller
    /// width) at widget-construction time in `components::scrollbar` — it
    /// cannot grow on hover via a `Style` alone, so "widens on hover" is
    /// approximated with a fixed 10px hit target
    /// containing a 6px visual scroller, differentiated by color instead.
    pub(crate) fn scrollbar_style(
        &self,
    ) -> impl Fn(&Theme, iced::widget::scrollable::Status) -> iced::widget::scrollable::Style {
        use iced::widget::scrollable::{Rail, Scroller, Status, Style};

        let colors = self.colors;

        move |_theme: &Theme, status: Status| {
            let scroller_color = match status {
                Status::Active { .. } => colors.border_subtle,
                Status::Hovered { .. } | Status::Dragged { .. } => colors.border_emphasis,
            };
            let rail = Rail {
                background: None,
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: 3.0.into(),
                },
                scroller: Scroller {
                    background: scroller_color.into(),
                    border: Border {
                        color: Color::TRANSPARENT,
                        width: 0.0,
                        radius: 3.0.into(),
                    },
                },
            };
            Style {
                container: container::Style::default(),
                vertical_rail: rail,
                horizontal_rail: rail,
                gap: None,
                auto_scroll: iced::widget::scrollable::AutoScroll {
                    background: Color::TRANSPARENT.into(),
                    border: Border::default(),
                    shadow: Shadow::default(),
                    icon: colors.text_secondary,
                },
            }
        }
    }

    /// Returns the progress bar style closure. 6px pill-radius rail
    /// (`hover_overlay` tint) with an `accent` fill bar.
    pub(crate) fn progress_style(&self) -> impl Fn(&Theme) -> iced::widget::progress_bar::Style {
        let colors = self.colors;
        let radius = self.radii.pill;
        move |_theme: &Theme| iced::widget::progress_bar::Style {
            background: colors.hover_overlay.into(),
            bar: colors.accent.into(),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: radius.into(),
            },
        }
    }

    /// Returns the iced toggler style closure.
    /// Accent track when active, `toggle_track_off` when inactive; disabled
    /// dims whichever track color would otherwise show.
    ///
    /// Light mode's off-track (`toggle_track_off`) is an opaque,
    /// Apple-style mid-grey, the user's pick (see that token's doc for the
    /// accepted contrast trade-off over translucent glass); the white knob
    /// additionally gets a `border_emphasis` hairline in that state, in
    /// light mode only, so it stays visually separated from the track
    /// under `increase_contrast`/disabled dimming rather than relying on
    /// fill contrast alone. Dark mode's off-track is the token's 24 % white,
    /// with no hairline: the knob already stands out from it.
    pub(crate) fn toggler_style(
        &self,
    ) -> impl Fn(&Theme, iced::widget::toggler::Status) -> iced::widget::toggler::Style {
        // A white knob on the on-track: `accent_glyph_fill` keeps it at
        // 3:1 even with a pale (palette) accent.
        let accent = self.colors.accent_glyph_fill;
        let track_off = self.colors.toggle_track_off;
        let knob_hairline = self.colors.border_emphasis;
        let is_dark = self.dark_mode;
        move |_theme: &Theme, status: iced::widget::toggler::Status| {
            let (is_toggled, is_disabled) = match status {
                iced::widget::toggler::Status::Active { is_toggled } => (is_toggled, false),
                iced::widget::toggler::Status::Hovered { is_toggled } => (is_toggled, false),
                iced::widget::toggler::Status::Disabled { is_toggled } => (is_toggled, true),
            };
            let mut bg = if is_toggled { accent } else { track_off };
            let mut fg = Color::WHITE;
            let mut fg_border_color = Color::TRANSPARENT;
            let mut fg_border_width = 0.0;
            if !is_dark && !is_toggled {
                fg_border_color = knob_hairline;
                fg_border_width = 1.0;
            }
            if is_disabled {
                bg = scale_alpha(bg, 0.5);
                fg = scale_alpha(fg, 0.5);
                fg_border_color = scale_alpha(fg_border_color, 0.5);
            }
            iced::widget::toggler::Style {
                background: bg.into(),
                background_border_width: 0.0,
                background_border_color: Color::TRANSPARENT,
                foreground: fg.into(),
                foreground_border_width: fg_border_width,
                foreground_border_color: fg_border_color,
                text_color: None,
                border_radius: None,
                padding_ratio: 0.2,
            }
        }
    }

    /// Returns the iced slider style closure.
    /// Accent-filled rail with glass-style handle.
    ///
    /// Note: iced 0.14's `slider::Status` has no `Disabled` variant (the
    /// widget requires `on_change` unconditionally), so a disabled-alpha
    /// state isn't representable through this closure — the disabled look is
    /// [`Self::slider_disabled_style`], drawn by `primitives::slider_disabled`.
    pub(crate) fn slider_style(
        &self,
    ) -> impl Fn(&Theme, iced::widget::slider::Status) -> iced::widget::slider::Style {
        let accent = self.colors.accent;
        let rail_bg = self.colors.hover_overlay;
        let handle_color = Color::WHITE;
        let border_subtle = self.colors.border_subtle;
        let border_focus = self.colors.border_focus;
        move |_theme: &Theme, status: iced::widget::slider::Status| {
            let (handle_scale, handle_border) = match status {
                iced::widget::slider::Status::Active => (1.0, border_subtle),
                iced::widget::slider::Status::Hovered => (1.15, border_subtle),
                iced::widget::slider::Status::Dragged => (1.25, border_focus),
            };
            slider_style_with(
                accent.into(),
                rail_bg.into(),
                handle_color.into(),
                SLIDER_HANDLE_RADIUS * handle_scale,
                handle_border,
            )
        }
    }

    /// The disabled slider look, as a plain [`iced::widget::slider::Style`]
    /// (a fixed value, not a closure: there is no status to react to) for
    /// `primitives::slider_disabled`'s own widget. Same geometry as
    /// [`Self::slider_style`]'s `Active` state (shared constants), dimmed the
    /// way `button_style`/`input_style` dim their disabled states: filled
    /// rail `accent` x0.35, empty rail `hover_overlay` x0.6, handle fill
    /// white x0.6 with a `border_subtle` hairline, no hover scale.
    pub(crate) fn slider_disabled_style(&self) -> iced::widget::slider::Style {
        slider_style_with(
            scale_alpha(self.colors.accent, 0.35).into(),
            scale_alpha(self.colors.hover_overlay, 0.6).into(),
            scale_alpha(Color::WHITE, 0.6).into(),
            SLIDER_HANDLE_RADIUS,
            self.colors.border_subtle,
        )
    }

    /// Returns the iced pick_list style closure.
    /// Glass surface background with `border_focus` while open.
    ///
    /// Note: iced 0.14's `pick_list::Status` has no `Disabled` variant, so a
    /// disabled-alpha state isn't representable through this closure.
    pub fn pick_list_style(
        &self,
    ) -> impl Fn(&Theme, iced::widget::pick_list::Status) -> iced::widget::pick_list::Style {
        let text_primary = self.colors.text_primary;
        let text_secondary = self.colors.text_secondary;
        let placeholder = self.placeholder_ink();
        let border_subtle = self.colors.border_subtle;
        let border_emphasis = self.colors.border_emphasis;
        let border_focus = self.colors.border_focus;
        let surface_bg = self.colors.hover_overlay;
        let hover_bg = self.colors.pressed_overlay;
        let radius = self.radii_for(SurfaceLevel::Regular);
        move |_theme: &Theme, status: iced::widget::pick_list::Status| {
            let (bg, border_color, border_width) = match status {
                iced::widget::pick_list::Status::Active => (surface_bg, border_subtle, 1.0),
                iced::widget::pick_list::Status::Hovered => (hover_bg, border_emphasis, 1.0),
                iced::widget::pick_list::Status::Opened { .. } => (hover_bg, border_focus, 2.0),
            };
            iced::widget::pick_list::Style {
                text_color: text_primary,
                placeholder_color: placeholder,
                handle_color: text_secondary,
                background: bg.into(),
                border: Border {
                    color: border_color,
                    width: border_width,
                    radius: radius.into(),
                },
            }
        }
    }

    /// Returns the checkbox style closure. 18px box (set by
    /// `primitives::checkbox`), `radii().small` corner: `border_subtle`
    /// idle / `border_emphasis` hover while unchecked, `accent` fill
    /// (hover lightens it, same `mix` treatment as `ButtonVariant::Primary`)
    /// with the caller's glyph color (`text_on_accent`) while checked.
    /// Disabled dims the checked fill and keeps the unchecked outline at
    /// its idle `border_subtle`, so an empty disabled box stays visible —
    /// checkbox is the one form control here whose iced `Status` has a real
    /// `Disabled` variant reachable with no interactive path
    /// (`on_toggle_maybe(None)`, mirroring `toggler_style`/`input_style`).
    pub(crate) fn checkbox_style(
        &self,
    ) -> impl Fn(&Theme, iced::widget::checkbox::Status) -> iced::widget::checkbox::Style {
        use iced::widget::checkbox::{Status, Style};

        let colors = self.colors;
        let dark = self.dark_mode;
        let radius = self.radii().small;
        let lighten = if dark { Color::WHITE } else { Color::BLACK };

        move |_theme: &Theme, status: Status| {
            let (background, border_color, icon_color, text_color) = match status {
                Status::Active { is_checked } => {
                    if is_checked {
                        (
                            colors.accent_glyph_fill,
                            Color::TRANSPARENT,
                            colors.text_on_accent,
                            colors.text_primary,
                        )
                    } else {
                        (
                            Color::TRANSPARENT,
                            colors.border_subtle,
                            colors.text_on_accent,
                            colors.text_primary,
                        )
                    }
                }
                Status::Hovered { is_checked } => {
                    if is_checked {
                        (
                            mix(colors.accent_glyph_fill, lighten, 0.12),
                            Color::TRANSPARENT,
                            colors.text_on_accent,
                            colors.text_primary,
                        )
                    } else {
                        (
                            Color::TRANSPARENT,
                            colors.border_emphasis,
                            colors.text_on_accent,
                            colors.text_primary,
                        )
                    }
                }
                Status::Disabled { is_checked } => {
                    if is_checked {
                        (
                            scale_alpha(colors.accent_glyph_fill, 0.35),
                            Color::TRANSPARENT,
                            scale_alpha(colors.text_on_accent, 0.6),
                            colors.text_disabled,
                        )
                    } else {
                        // The enabled box's own outline, not a dimmed one:
                        // at half `border_subtle` the empty box vanishes in
                        // light mode. The dimmed label says
                        // it's disabled; the box only says it's empty.
                        (
                            Color::TRANSPARENT,
                            colors.border_subtle,
                            colors.text_on_accent,
                            colors.text_disabled,
                        )
                    }
                }
            };
            Style {
                background: background.into(),
                icon_color,
                border: Border {
                    color: border_color,
                    width: 1.5,
                    radius: radius.into(),
                },
                text_color: Some(text_color),
            }
        }
    }

    /// Returns the radio-button style closure. 18px circle (set by
    /// `primitives::radio_group`), transparent fill always — only the ring
    /// and dot carry state: `border_subtle` idle / `border_emphasis` hover
    /// while unselected, `accent` ring while selected in either status.
    /// `accent` dot is drawn by iced itself only when selected (see
    /// `iced_widget::radio`'s `draw`).
    ///
    /// Note: iced 0.14's `radio::Status` has no `Disabled` variant —
    /// `Radio::new` bakes its `on_click` message in unconditionally (no
    /// `on_click_maybe`), so a disabled radio option isn't representable
    /// through this closure — the same kind of gap already documented for
    /// `slider`/`pick_list` above.
    pub(crate) fn radio_style(
        &self,
    ) -> impl Fn(&Theme, iced::widget::radio::Status) -> iced::widget::radio::Style {
        use iced::widget::radio::{Status, Style};

        let colors = self.colors;

        move |_theme: &Theme, status: Status| {
            let border_color = match status {
                Status::Active { is_selected } => {
                    if is_selected {
                        colors.accent
                    } else {
                        colors.border_subtle
                    }
                }
                Status::Hovered { is_selected } => {
                    if is_selected {
                        colors.accent
                    } else {
                        colors.border_emphasis
                    }
                }
            };
            Style {
                background: Color::TRANSPARENT.into(),
                dot_color: colors.accent,
                border_width: 1.5,
                border_color,
                text_color: Some(colors.text_primary),
            }
        }
    }
}
