use iced::widget::{column, row, text};
use iced::Element;

use hyprnux_ui::components;
use hyprnux_ui::primitives;
use hyprnux_ui::theme::HyprnuxTheme;

use crate::Message;

pub fn view<'a>(
    progress_value: f32,
    spinner_angle: f32,
    indeterminate_phase: f32,
    cycle: u32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    column![
        spinner_section(spinner_angle, theme),
        progress_section(progress_value, indeterminate_phase, theme),
        circular_section(theme),
        stage_ring_section(indeterminate_phase, cycle, theme),
        icon_progress_section(indeterminate_phase, theme),
        signal_section(theme),
    ]
    .spacing(theme.spacing().lg)
    .into()
}

/// The stage ring, as the fingerprint enrollment draws it: one
/// segment per stage the reader asks for, around the Fingerprint glyph.
/// `phase` turns the rings of unknown extent; `cycle` (cycles of that phase
/// gone by) drives the live demo's stages, no timer of the section's own.
fn stage_ring_section<'a>(phase: f32, cycle: u32, theme: &HyprnuxTheme) -> Element<'a, Message> {
    use hyprnux_ui::primitives::StageTone;

    use super::fingerprint::{demo_frame, demo_pulse, glyph_ring};

    let sp = theme.spacing();
    let ring = |done: u32, total: Option<u32>, tone: StageTone, size: f32| {
        glyph_ring(done, total, tone, size, total.is_none(), theme).phase(phase)
    };
    let rings = |items: Vec<Element<'a, Message>>| {
        iced::widget::Row::with_children(items)
            .spacing(sp.lg)
            .align_y(iced::Alignment::Center)
            .wrap()
            .vertical_spacing(sp.md)
    };
    // A ring with its typical sentence under it.
    let captioned = |ring: Element<'a, Message>, sentence: &str| -> Element<'a, Message> {
        column![ring, primitives::caption(sentence, theme)]
            .spacing(sp.xs)
            .align_x(iced::Alignment::Center)
            .into()
    };

    let progress = rings(
        [
            (0, StageTone::Active),
            (1, StageTone::Active),
            (4, StageTone::Active),
            (7, StageTone::Active),
            (8, StageTone::Done),
        ]
        .into_iter()
        .map(|(done, tone)| ring(done, Some(8), tone, 96.0).into())
        .collect(),
    );
    let counts = rings(
        [3u32, 8, 15, 24, 40]
            .into_iter()
            .map(|total| ring(total / 2, Some(total), StageTone::Active, 96.0).into())
            .collect(),
    );
    let tones = rings(
        [
            (StageTone::Active, "Place your finger"),
            (StageTone::Retry, "Center your finger"),
            (StageTone::Error, "Failed"),
            (StageTone::Done, "Added"),
        ]
        .into_iter()
        .map(|(tone, sentence)| captioned(ring(5, Some(8), tone, 96.0).into(), sentence))
        .collect(),
    );
    let indeterminate = rings(
        [0u32, 3]
            .into_iter()
            .map(|done| ring(done, None, StageTone::Active, 96.0).into())
            .collect(),
    );
    let sizes = rings(
        [48.0, 64.0, 96.0, 128.0]
            .into_iter()
            .map(|size| ring(3, Some(8), StageTone::Active, size).into())
            .collect(),
    );
    let frame = demo_frame(cycle);
    let demo = glyph_ring(frame.done, Some(8), frame.tone, 96.0, false, theme)
        .phase(phase)
        .pulse(demo_pulse(phase, frame));

    components::section(
        "Stage Ring",
        column![
            progress,
            primitives::caption(
                "stage_ring(done, Some(8), theme).tone(..) — one segment per stage",
                theme,
            ),
            counts,
            primitives::caption(
                "stage_ring(total / 2, Some(total), theme) — 3, 8, 15 and 24 stages; past 24 (40 here) the gaps would be hair lines, so the ring is one arc filled in proportion",
                theme,
            ),
            tones,
            primitives::caption(
                "StageTone::Active | Retry | Error | Done — accent_graphic, warning_strong, danger_strong, success_strong (3:1 on the surface, where plain accent in dark and warning/success in light are not), each with the sentence it goes with; StageTone::color(theme) tints the glyph (Active leaves it text_secondary)",
                theme,
            ),
            indeterminate,
            primitives::caption(
                "stage_ring(done, None, theme).phase(p) — no total: a 30 % arc turning with phase = indeterminate_phase(since start), the presses counted under the glyph; --reduce-motion parks the arc at the top",
                theme,
            ),
            sizes,
            primitives::caption(
                "stage_ring(3, Some(8), theme).size(48 | 64 | 96 | 128) — the stroke is 4 px, 6 px from 96; the gap 6 degrees, 3 below 64 px",
                theme,
            ),
            iced::widget::Row::new().push(demo),
            primitives::caption(
                "Live demo: .pulse(p) — the segment just filled fades from 60 to 100 % and its stroke starts 2 px wider over PULSE_DURATION (200 ms), p from the same phase; one stage per cycle, Retry once at mid-course, then Done, then it restarts; --reduce-motion draws no pulse. .label(..) is what a screen reader says (\"Step 4 of 8\" by default)",
                theme,
            ),
        ]
        .spacing(sp.md),
        theme,
    )
}

/// An icon button with a progress ring: known fraction, finished, and
/// unknown extent turning with the page's indeterminate phase.
fn icon_progress_section<'a>(phase: f32, theme: &HyprnuxTheme) -> Element<'a, Message> {
    use hyprnux_ui::icons::IconName;
    use hyprnux_ui::primitives::IconBadge;
    let ring = |fraction, count| {
        primitives::icon_button_with_badge_phase(
            IconName::DownloadSimple,
            IconBadge::Progress { fraction, count },
            phase,
            Message::Noop,
            theme,
        )
    };
    components::section(
        "Icon Button Progress",
        column![
            row![
                ring(Some(0.4), Some(3)),
                ring(Some(1.0), None),
                ring(None, Some(3)),
                ring(None, None),
            ]
            .spacing(theme.spacing().xs),
            primitives::caption(
                "icon_button_with_badge_phase(icon, IconBadge::Progress { fraction, count }, phase, on_press, theme) — a ring around the icon: Some(f) fills from the top (0.4 + 3, 1.0), None turns with phase = indeterminate_phase(since start), redrawn by spinner_ticks(); a count pill on the corner; same size as icon_button; --reduce-motion shows the static spinner glyph for None",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn signal_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Signal / Connection Glyphs",
        column![
            row![
                primitives::signal_bars(0, 28.0, theme),
                primitives::signal_bars(1, 28.0, theme),
                primitives::signal_bars(2, 28.0, theme),
                primitives::signal_bars(3, 28.0, theme),
                primitives::signal_bars(4, 28.0, theme),
                primitives::ethernet_glyph(28.0, theme),
            ]
            .spacing(theme.spacing().lg)
            .align_y(iced::Alignment::Center),
            primitives::caption(
                "signal_bars(level, size, theme) — level 0..=4, 0 draws a crossed-out \
                 \"no signal\" glyph | ethernet_glyph(size, theme) — vector RJ45 port, \
                 no Phosphor equivalent exists",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn spinner_section<'a>(spinner_angle: f32, theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Spinner",
        column![
            row![
                primitives::spinner(theme.sizing().icon_small, theme),
                primitives::spinner(theme.sizing().icon_medium, theme),
                primitives::spinner(theme.sizing().icon_large, theme),
                primitives::spinner(32.0, theme),
            ]
            .spacing(theme.spacing().md)
            .align_y(iced::Alignment::Center),
            primitives::caption(
                "spinner(size, theme) — static CircleNotch icon at various sizes",
                theme
            ),
            row![
                primitives::spinner_animated(spinner_angle, theme.sizing().icon_medium, theme),
                primitives::spinner_animated(spinner_angle, theme.sizing().icon_large, theme),
                primitives::spinner_animated(spinner_angle, 32.0, theme),
            ]
            .spacing(theme.spacing().md)
            .align_y(iced::Alignment::Center),
            primitives::caption(
                "spinner_animated(angle_deg, size, theme) — driven by spinner_ticks() \
                 (iced::window::frames(), no timer), only subscribed on pages that show one",
                theme
            ),
            primitives::caption(
                "--reduce-motion (or Appearance::reduceMotion) renders spinner_animated as \
                 the static glyph above instead of a rotating arc — no motion at all",
                theme
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn progress_section<'a>(value: f32, phase: f32, theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Progress Bar",
        column![
            primitives::caption("Determinate (0%, 25%, 65%, 100%):", theme),
            primitives::progress_bar(0.0, theme),
            primitives::progress_bar(0.25, theme),
            primitives::progress_bar(value, theme),
            primitives::progress_bar(1.0, theme),
            primitives::caption("Indeterminate:", theme),
            primitives::progress_bar_indeterminate(phase, theme),
            primitives::caption(
                "progress_bar(value, theme) | progress_bar_indeterminate(phase, theme) — phase = indeterminate_phase(since start), redrawn by spinner_ticks(); --reduce-motion parks the segment at the centre",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn circular_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Circular Progress",
        column![
            row![
                primitives::circular_progress(
                    0.25,
                    80.0,
                    column![text("25%")
                        .font(theme.fonts().text)
                        .size(theme.typography().heading_small)
                        .style(theme.text_style(theme.colors().text_primary)),]
                    .align_x(iced::Alignment::Center),
                    theme,
                ),
                primitives::circular_progress(
                    0.65,
                    80.0,
                    column![text("65%")
                        .font(theme.fonts().text)
                        .size(theme.typography().heading_small)
                        .style(theme.text_style(theme.colors().text_primary)),]
                    .align_x(iced::Alignment::Center),
                    theme,
                ),
                primitives::circular_progress(
                    0.80,
                    100.0,
                    column![
                        text("80%")
                            .font(theme.fonts().text)
                            .size(theme.typography().heading_large)
                            .style(theme.text_style(theme.colors().accent)),
                        text("Intensity")
                            .font(theme.fonts().small)
                            .size(theme.typography().label)
                            .style(theme.text_style(theme.colors().text_secondary)),
                    ]
                    .align_x(iced::Alignment::Center),
                    theme,
                ),
                primitives::circular_progress(
                    1.0,
                    80.0,
                    column![text("100%")
                        .font(theme.fonts().text)
                        .size(theme.typography().heading_small)
                        .style(theme.text_style(theme.colors().success)),]
                    .align_x(iced::Alignment::Center),
                    theme,
                ),
            ]
            .spacing(theme.spacing().lg)
            .align_y(iced::Alignment::Center),
            primitives::caption(
                "circular_progress(value, size, center_content, theme)",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}
