//! The one action button of an app or a job, with its progress: a
//! full page button and a compact pill for cards. The caller chooses the
//! label ("Install", "Update", "Open") and only gets a press back: the
//! button does not know what pressing it does. Every state has its own
//! glyph or text, never colour alone, and every state of one size keeps
//! the width of its widest label, so a card does not reflow when a job
//! starts.

use iced::widget::text::{LineHeight, Wrapping};
use iced::widget::{button as iced_button, container, row, text, Space};
use iced::{Background, Border, Color, Element, Length};

use crate::components::focus::focusable;
use crate::components::tooltip::{tooltip, TooltipPosition};
use crate::contrast::composite;
use crate::icons::{icon_text, IconName};
use crate::internal::as_wide_as::as_wide_as;
use crate::internal::text_fade::{ellipsized, line_width};
use crate::primitives::button::button_ring_radius;
use crate::primitives::indicator::progress_ring;
use crate::theme::{ButtonVariant, HyprnuxTheme};

/// What the button's job is doing.
#[derive(Debug, Clone, PartialEq)]
pub enum InstallState {
    /// Nothing running: the label.
    Idle,
    /// Running. `progress` from 0 to 1 fills the ring; `None` spins it.
    /// `phase` ("Downloading") replaces the label on the full button.
    Working {
        progress: Option<f32>,
        phase: Option<String>,
    },
    /// Finished: a check and the label (usually "Open").
    Done,
    /// Failed: a warning glyph and the label (usually "Retry").
    Failed,
}

/// The two forms of [`install_button`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InstallButtonSize {
    /// The page's accent button.
    #[default]
    Full,
    /// The quiet pill of a card; the ring alone while working.
    Compact,
}

/// [`install_button`]'s options, built with `..Default::default()`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InstallButtonOptions<'a> {
    pub size: InstallButtonSize,
    /// `false` for the pill inside a tile card, which is a pointer shortcut
    /// beside the card's own Tab stop. Default `true`.
    pub tab_stop: bool,
    /// Keeps its footprint, takes no press, is no Tab stop.
    pub disabled: bool,
    /// The spinning arc's angle while working with no progress, driven by
    /// the caller's `primitives::spinner_ticks()`, as `spinner_animated`'s.
    pub spinner_angle: f32,
    /// The longest phase the caller will show ("Downloading 12 of 12
    /// packages"), so the full button is that wide from the start and keeps
    /// its width while the phase changes. A phase longer than the button
    /// is cut with an ellipsis; without this, the label's width is the cut.
    pub phase_envelope: Option<&'a str>,
}

impl Default for InstallButtonOptions<'_> {
    fn default() -> Self {
        Self {
            size: InstallButtonSize::Full,
            tab_stop: true,
            disabled: false,
            spinner_angle: 0.0,
            phase_envelope: None,
        }
    }
}

/// The strings [`install_button`] shows by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallButtonLabels {
    /// The compact pill's tooltip while it shows only its ring.
    pub working: String,
}

impl Default for InstallButtonLabels {
    fn default() -> Self {
        Self {
            working: "In progress".to_string(),
        }
    }
}

/// The install button, with the default English [`InstallButtonLabels`].
/// The press still fires while working, so the caller can open its
/// activity view.
pub fn install_button<'a, Message: Clone + 'a>(
    label: &str,
    state: InstallState,
    options: InstallButtonOptions<'_>,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    install_button_with_labels(
        label,
        state,
        options,
        on_press,
        &InstallButtonLabels::default(),
        theme,
    )
}

/// [`install_button`] with the caller's translated [`InstallButtonLabels`].
pub fn install_button_with_labels<'a, Message: Clone + 'a>(
    label: &str,
    state: InstallState,
    options: InstallButtonOptions<'_>,
    on_press: Message,
    labels: &InstallButtonLabels,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let look = Look::of(options.size, &state, options.disabled, theme);
    let glyph = theme.sizing().icon_small;
    let size = match options.size {
        InstallButtonSize::Full => theme.typography().body,
        InstallButtonSize::Compact => theme.typography().caption,
    };
    let weight = match options.size {
        InstallButtonSize::Full => theme.typography().weights.medium,
        InstallButtonSize::Compact => theme.typography().weights.semibold,
    };
    let words = |line: String, ink: Color| {
        text(line)
            .size(size)
            .font(theme.text_at_weight(weight))
            .line_height(LineHeight::Relative(1.0))
            .wrapping(Wrapping::None)
            .style(theme.text_style(ink))
    };
    let ring = |progress: Option<f32>| {
        progress_ring(
            progress,
            options.spinner_angle,
            glyph,
            look.accent,
            theme.colors().border_subtle,
            theme,
        )
    };
    // In a `glyph`-wide box, the ring's width: a glyph's advance is not
    // always its size, and the states must keep one width.
    let shape = |name: IconName, ink: Color| -> Element<'a, Message> {
        container(
            icon_text(name, glyph)
                .line_height(LineHeight::Relative(1.0))
                .style(theme.text_style(ink)),
        )
        .center_x(Length::Fixed(glyph))
        .into()
    };

    let compact = options.size == InstallButtonSize::Compact;
    let shown: Element<'a, Message> = match &state {
        InstallState::Idle => words(label.to_string(), look.ink).into(),
        InstallState::Working { progress, .. } if compact => ring(*progress),
        InstallState::Working { progress, phase } => {
            let line = match phase {
                Some(phase) => {
                    let font = theme.text_at_weight(weight);
                    let measure = |line: &str| line_width(line, font, size);
                    let room = options
                        .phase_envelope
                        .map_or(0.0, measure)
                        .max(measure(label));
                    ellipsized(phase, room, measure)
                }
                None => label.to_string(),
            };
            row![ring(*progress), words(line, look.ink)]
                .spacing(theme.spacing().xs)
                .align_y(iced::Alignment::Center)
                .into()
        }
        InstallState::Done => row![
            shape(IconName::Check, look.ink),
            words(label.to_string(), look.ink)
        ]
        .spacing(theme.spacing().xs)
        .align_y(iced::Alignment::Center)
        .into(),
        InstallState::Failed => row![
            shape(IconName::Warning, look.alarm),
            words(label.to_string(), look.ink)
        ]
        .spacing(theme.spacing().xs)
        .align_y(iced::Alignment::Center)
        .into(),
    };
    // Every state takes the width of the label with a glyph before it, the
    // widest a state draws when the label is longer than its phase.
    // Every state takes the width of the label, or of the longest phase,
    // with a glyph before it.
    let measure = |line: &str| {
        row![
            Space::new().width(glyph),
            words(line.to_string(), Color::TRANSPARENT),
        ]
        .spacing(theme.spacing().xs)
    };
    let mut envelope = iced::widget::column![measure(label)];
    if let (Some(longest), false) = (options.phase_envelope, compact) {
        envelope = envelope.push(measure(longest));
    }
    let content = as_wide_as(envelope, shown);

    let (height, padding, radius) = match options.size {
        InstallButtonSize::Full => (
            theme.sizing().control_height,
            theme.spacing().md,
            button_ring_radius(theme),
        ),
        InstallButtonSize::Compact => {
            let height = theme.sizing().button_height_small;
            (height, theme.spacing().sm, height / 2.0)
        }
    };
    let content = container(content)
        .padding([0.0, padding])
        .center_y(Length::Fixed(height));

    let button = iced_button(content).padding(0);
    let button = match look.style {
        Style::Variant(variant) => button.style(theme.button_style(variant)),
        Style::Pill(pill) => button.style(move |_theme, status| pill.style(status, radius)),
    };
    if options.disabled {
        return button.into();
    }
    let activate = on_press.clone();
    let button = button.on_press(on_press);
    let button: Element<'a, Message> = if options.tab_stop {
        focusable(button, Some(activate), radius, theme)
    } else {
        button.into()
    };
    match state {
        InstallState::Working { .. } if compact => {
            tooltip(button, labels.working.clone(), TooltipPosition::Top, theme)
        }
        _ => button,
    }
}

/// The colors one state of one size draws with.
struct Look {
    style: Style,
    /// Label and glyph ink.
    ink: Color,
    /// The ring's arc.
    accent: Color,
    /// The failure glyph.
    alarm: Color,
}

#[derive(Clone, Copy)]
enum Style {
    Variant(ButtonVariant),
    Pill(Pill),
}

impl Look {
    fn of(
        size: InstallButtonSize,
        state: &InstallState,
        disabled: bool,
        theme: &HyprnuxTheme,
    ) -> Self {
        let colors = theme.colors();
        let alarm = if disabled {
            colors.text_disabled
        } else {
            colors.danger
        };
        match size {
            InstallButtonSize::Full => {
                let variant = if matches!(state, InstallState::Idle | InstallState::Done) {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                };
                let ink = match variant {
                    _ if disabled => colors.text_disabled,
                    ButtonVariant::Primary => colors.text_on_accent,
                    _ => colors.text_primary,
                };
                Self {
                    style: Style::Variant(variant),
                    ink,
                    accent: colors.accent,
                    alarm,
                }
            }
            InstallButtonSize::Compact => {
                let pill = Pill::of(theme, disabled);
                // The ring on the pill in the label's ink, which clears
                // the fill.
                Self {
                    style: Style::Pill(pill),
                    ink: pill.ink,
                    accent: pill.ink,
                    alarm,
                }
            }
        }
    }
}

/// The compact pill: an opaque accent tint with an accent label derived to
/// read on it.
#[derive(Clone, Copy)]
struct Pill {
    rest: Color,
    hover: Color,
    pressed: Color,
    ink: Color,
    disabled: bool,
}

impl Pill {
    fn of(theme: &HyprnuxTheme, disabled: bool) -> Self {
        use crate::tokens::install_button::{PILL_TINT, PILL_TINT_HOVER, PILL_TINT_PRESSED};
        let colors = theme.colors();
        let tone = if disabled {
            colors.text_disabled
        } else {
            colors.accent
        };
        let ground = theme.opaque_base();
        let tint = |alpha: f32| composite(Color { a: alpha, ..tone }, ground);
        let pressed = tint(PILL_TINT_PRESSED);
        // Against the pressed fill, the one nearest the accent: the label
        // reads at rest and hovered too.
        let ink = if disabled {
            colors.text_disabled
        } else {
            use hyprnux_appearance::color::accent::with_contrast;
            let to = crate::appearance::to_rgba;
            crate::appearance::from_rgba(with_contrast(to(colors.accent), to(pressed), 4.7))
        };
        Self {
            rest: tint(PILL_TINT),
            hover: tint(PILL_TINT_HOVER),
            pressed,
            ink,
            disabled,
        }
    }

    fn style(self, status: iced_button::Status, radius: f32) -> iced_button::Style {
        let background = match status {
            _ if self.disabled => self.rest,
            iced_button::Status::Hovered => self.hover,
            iced_button::Status::Pressed => self.pressed,
            _ => self.rest,
        };
        iced_button::Style {
            background: Some(Background::Color(background)),
            border: Border {
                radius: radius.into(),
                ..Border::default()
            },
            ..iced_button::Style::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::layout;
    use iced::advanced::widget::Tree;
    use iced::Size;

    fn width(state: InstallState, size: InstallButtonSize, theme: &HyprnuxTheme) -> f32 {
        width_with(state, size, None, theme)
    }

    fn width_with(
        state: InstallState,
        size: InstallButtonSize,
        phase_envelope: Option<&str>,
        theme: &HyprnuxTheme,
    ) -> f32 {
        crate::fonts::load_vendored_for_tests();
        let options = InstallButtonOptions {
            size,
            phase_envelope,
            ..Default::default()
        };
        let mut element = install_button::<()>("Install", state, options, (), theme);
        let mut tree = Tree::new(&element);
        let renderer = crate::internal::test_support::renderer();
        element
            .as_widget_mut()
            .layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, Size::new(600.0, 100.0)),
            )
            .size()
            .width
    }

    /// A card does not reflow when its job starts or ends.
    #[test]
    fn every_state_keeps_the_width_of_its_label() {
        let theme = HyprnuxTheme::new(true);
        for size in [InstallButtonSize::Full, InstallButtonSize::Compact] {
            let idle = width(InstallState::Idle, size, &theme);
            for state in [
                InstallState::Working {
                    progress: Some(0.4),
                    phase: None,
                },
                InstallState::Working {
                    progress: None,
                    phase: None,
                },
                InstallState::Done,
                InstallState::Failed,
            ] {
                assert_eq!(
                    width(state.clone(), size, &theme),
                    idle,
                    "{size:?} {state:?}"
                );
            }
        }
    }

    /// The tinted pill's label clears 4.7:1 on its opaque fill, at rest
    /// and pressed, in both modes and for a pale accent.
    #[test]
    fn the_tinted_pill_label_reads_on_its_fill() {
        use crate::contrast::contrast_ratio;
        for dark in [true, false] {
            for accent in [None, Some("#F5D90A"), Some("#E9F5FF")] {
                let mut theme = HyprnuxTheme::new(true);
                theme.set_dark(dark);
                theme.set_accent(accent);
                let pill = Pill::of(&theme, false);
                for fill in [pill.rest, pill.hover, pill.pressed] {
                    let ratio = contrast_ratio(pill.ink, fill);
                    assert!(ratio >= 4.5, "{ratio} (dark {dark}, {accent:?})");
                }
            }
        }
    }

    /// A changing phase never moves the button: it is cut to the label
    /// without an envelope, and the envelope sets one width for every
    /// state and phase.
    #[test]
    fn a_phase_never_changes_the_width() {
        let theme = HyprnuxTheme::new(true);
        let full = InstallButtonSize::Full;
        let working = |phase: &str| InstallState::Working {
            progress: None,
            phase: Some(phase.into()),
        };
        let idle = width(InstallState::Idle, full, &theme);
        assert_eq!(
            width(working("Downloading 3 of 12 packages"), full, &theme),
            idle
        );
        let longest = Some("Downloading 12 of 12 packages");
        let wide = width_with(InstallState::Idle, full, longest, &theme);
        assert!(wide > idle);
        for phase in [
            "Downloading 3 of 12 packages",
            "Installing",
            "Configuring the very long package name",
        ] {
            assert_eq!(
                width_with(working(phase), full, longest, &theme),
                wide,
                "{phase}"
            );
        }
    }
}
