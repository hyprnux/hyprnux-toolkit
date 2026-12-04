//! The Fingerprint page: how Settings shows a finger being
//! enrolled, a `primitives::stage_ring` around the Fingerprint glyph (one
//! segment per stage the reader asks for), and the Security sub-page that
//! holds the screen. French copy, as the Settings app writes it; the texts
//! mirror `Sécurité › Empreintes digitales`.
//!
//! Three sections: « Enregistrement » (the frames the enroll screen goes
//! through, each as its own card), « Démo » (one live frame running the
//! whole sequence on the page's indeterminate phase, no timer of its own)
//! and « Sécurité › Empreintes (maquette) » (the sub-page, drawn from
//! hyprnux-ui components only).
//!
//! To capture a section alone, give `--variant` a tens digit: `1x` shows
//! « Enregistrement » only, `2x` « Démo » only, `3x` the mock only
//! (`--variant 11`: the frames; `--variant 31`: the mock). The units digit
//! is ignored. `--page-scroll N` also works as on every page.

use std::time::Duration;

use iced::widget::{column, container, row, text, Space};
use iced::{Alignment, Element, Length};

use hyprnux_ui::components;
use hyprnux_ui::icons::{icon_text, IconName};
use hyprnux_ui::primitives::{
    self, ButtonVariant, HeadingLevel, StageRing, StageTone, INDETERMINATE_PERIOD, PULSE_DURATION,
};
use hyprnux_ui::theme::HyprnuxTheme;

use crate::Message;

/// How many stages the reader asks for in every frame and in the demo
/// (fprintd's `num-enroll-stages`: often 8 to 15).
const STAGES: u32 = 8;

/// A frame's width: four of them side by side in the showcase's usual
/// window.
const FRAME_WIDTH: f32 = 172.0;

/// The visual's side, as the enroll screen draws it.
const VISUAL: f32 = 96.0;

/// Which sections the page shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Focus {
    All,
    Frames,
    Demo,
    Mock,
}

/// `--variant N` read as a focus (tens: 1, 2, 3 are one section, else
/// all); the units digit is ignored.
fn decode(variant: u8) -> Focus {
    match variant / 10 {
        1 => Focus::Frames,
        2 => Focus::Demo,
        3 => Focus::Mock,
        _ => Focus::All,
    }
}

/// How many whole cycles of the page's indeterminate phase went by in
/// `elapsed`: the clock of the demos (one stage per cycle).
pub fn cycle(elapsed: Duration) -> u32 {
    (elapsed.as_millis() / INDETERMINATE_PERIOD.as_millis()) as u32
}

/// What one cycle of the demo shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DemoFrame {
    pub done: u32,
    pub tone: StageTone,
    /// A stage passed at the start of this cycle: its segment pulses.
    pub advanced: bool,
}

/// How many cycles the demo's sequence lasts before it starts over.
const DEMO_CYCLES: u32 = 11;

/// The demo at `cycle`: it starts empty, passes a stage per cycle, asks for
/// a try again once at mid-course (the stage does not count), goes on, ends
/// on Done for two cycles, then starts over.
pub fn demo_frame(cycle: u32) -> DemoFrame {
    let (done, tone, advanced) = match cycle % DEMO_CYCLES {
        0 => (0, StageTone::Active, false),
        step @ 1..=4 => (step, StageTone::Active, true),
        5 => (4, StageTone::Retry, false),
        step @ 6..=8 => (step - 1, StageTone::Active, true),
        9 => (STAGES, StageTone::Done, true),
        _ => (STAGES, StageTone::Done, false),
    };
    DemoFrame {
        done,
        tone,
        advanced,
    }
}

/// The pulse of the demo's newest piece at `phase` of its cycle: the
/// `PULSE_DURATION` it lasts is the first part of the cycle's
/// `INDETERMINATE_PERIOD`, and nothing pulses when no stage just passed.
pub fn demo_pulse(phase: f32, frame: DemoFrame) -> f32 {
    if !frame.advanced {
        return 1.0;
    }
    (phase * INDETERMINATE_PERIOD.as_secs_f32() / PULSE_DURATION.as_secs_f32()).min(1.0)
}

/// A `stage_ring` with the Fingerprint glyph in its centre, as the enroll
/// screen draws it: the glyph in the tone's colour, except for the active
/// tone, where it stays `text_secondary` (the ring already says "going
/// well"). With `count` the number of presses sits under the glyph, for a
/// reader that gives no number of stages. The caller adds what it needs
/// (`phase`, `pulse`, `label`) and converts it.
pub fn glyph_ring<'a>(
    done: u32,
    total: Option<u32>,
    tone: StageTone,
    size: f32,
    count: bool,
    theme: &HyprnuxTheme,
) -> StageRing<'a, Message> {
    let ink = match tone {
        StageTone::Active => theme.colors().text_secondary,
        other => other.color(theme),
    };
    let glyph =
        icon_text(IconName::Fingerprint, (size * 0.42).round()).style(theme.text_style(ink));
    let centre: Element<'a, Message> = if count && done > 0 {
        column![
            glyph,
            text(done.to_string())
                .font(theme.fonts().small)
                .size(theme.typography().caption)
                .style(theme.text_style(theme.colors().text_secondary)),
        ]
        .align_x(Alignment::Center)
        .into()
    } else {
        glyph.into()
    };
    primitives::stage_ring(done, total, theme)
        .tone(tone)
        .size(size)
        .center(centre)
}

/// What a frame shows: how far, in which tone, what it says and its
/// buttons.
struct Frame {
    done: u32,
    total: Option<u32>,
    tone: StageTone,
    sentence: &'static str,
    hint: &'static str,
    buttons: &'static [(&'static str, ButtonVariant)],
}

const FRAMES: [Frame; 7] = [
    Frame {
        done: 0,
        total: Some(STAGES),
        tone: StageTone::Active,
        sentence: "Posez le doigt sur le lecteur",
        hint: "Gardez le doigt immobile un instant.",
        buttons: &[],
    },
    Frame {
        done: 3,
        total: Some(STAGES),
        tone: StageTone::Active,
        sentence: "Soulevez, puis reposez le doigt",
        hint: "Étape 3 sur 8",
        buttons: &[],
    },
    Frame {
        done: 5,
        total: Some(STAGES),
        tone: StageTone::Active,
        sentence: "Encore un peu : changez légèrement l'angle",
        hint: "Étape 5 sur 8",
        buttons: &[],
    },
    Frame {
        done: 5,
        total: Some(STAGES),
        tone: StageTone::Retry,
        sentence: "Pas assez net : reposez le doigt",
        hint: "Cette étape n'est pas comptée.",
        buttons: &[],
    },
    Frame {
        done: 6,
        total: Some(STAGES),
        tone: StageTone::Error,
        sentence: "L'enregistrement a échoué. Réessayez.",
        hint: "Rien n'a été enregistré.",
        buttons: &[
            ("Réessayer", ButtonVariant::Primary),
            ("Fermer", ButtonVariant::Secondary),
        ],
    },
    Frame {
        done: 8,
        total: Some(STAGES),
        tone: StageTone::Done,
        sentence: "Doigt ajouté. Vous pouvez maintenant déverrouiller l’écran avec ce doigt.",
        hint: "Étape 8 sur 8",
        buttons: &[("Terminé", ButtonVariant::Primary)],
    },
    Frame {
        done: 3,
        total: None,
        tone: StageTone::Active,
        sentence: "Soulevez, puis reposez le doigt",
        hint: "3 appuis",
        buttons: &[],
    },
];

/// What a screen reader says of a frame, in French: « Étape 3 sur 8 »,
/// « 3 appuis », « Terminé ».
fn spoken(done: u32, total: Option<u32>, tone: StageTone) -> String {
    if tone == StageTone::Done {
        return "Terminé".to_string();
    }
    match total.filter(|total| *total > 0) {
        Some(total) => format!("Étape {} sur {total}", done.min(total)),
        None if done == 1 => "1 appui".to_string(),
        None => format!("{done} appuis"),
    }
}

/// The visual for `done` of `total` in `tone`: the ring around the glyph.
/// `phase` turns an unknown extent, `pulse` plays on the newest segment.
fn visual<'a>(
    done: u32,
    total: Option<u32>,
    tone: StageTone,
    phase: f32,
    pulse: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    glyph_ring(done, total, tone, VISUAL, total.is_none(), theme)
        .phase(phase)
        .pulse(pulse)
        .label(spoken(done, total, tone))
        .into()
}

/// The enroll screen's content: the visual, the one big sentence, a small
/// hint line and the buttons the state offers.
fn enroll_card<'a>(
    visual: Element<'a, Message>,
    sentence: &str,
    hint: &str,
    buttons: &[(&'static str, ButtonVariant)],
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let sentence = text(sentence.to_string())
        .font(theme.fonts().text)
        .size(theme.typography().heading_small)
        .style(theme.text_style(theme.colors().text_primary))
        .width(Length::Fill)
        .align_x(Alignment::Center);
    let hint = text(hint.to_string())
        .font(theme.fonts().small)
        .size(theme.typography().caption)
        .style(theme.text_style(theme.colors().text_tertiary))
        .width(Length::Fill)
        .align_x(Alignment::Center);
    let mut content = column![visual, sentence, hint]
        .spacing(theme.spacing().sm)
        .align_x(Alignment::Center)
        .width(Length::Fill);
    if !buttons.is_empty() {
        let actions = buttons
            .iter()
            .map(|&(label, variant)| primitives::button(label, variant, Message::Noop, theme));
        content = content.push(
            iced::widget::Row::with_children(actions)
                .spacing(theme.spacing().xs)
                .wrap()
                .align_x(Alignment::Center),
        );
    }
    components::card(content, theme)
}

fn frames_section<'a>(phase: f32, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let cards = FRAMES.iter().map(|frame| {
        let visual = visual(frame.done, frame.total, frame.tone, phase, 1.0, theme);
        container(enroll_card(
            visual,
            frame.sentence,
            frame.hint,
            frame.buttons,
            theme,
        ))
        .width(Length::Fixed(FRAME_WIDTH))
        .into()
    });
    let legend = "stage_ring(done, Some(8), theme).tone(tone).center(glyph) — un segment par \
                  étape, la teinte dit où l'on en est (accent, orange pour une reprise, rouge \
                  pour un échec, vert pour la fin). Le dernier cadre n'a pas de total : un arc \
                  qui tourne avec la phase et le nombre d'appuis sous le glyphe.";
    components::section(
        "Enregistrement",
        column![
            iced::widget::Row::with_children(cards)
                .spacing(theme.spacing().sm)
                .wrap()
                .vertical_spacing(theme.spacing().sm),
            primitives::caption(legend, theme),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// What the demo's frame says: the sentence and the hint under the visual.
fn demo_texts(frame: DemoFrame) -> (&'static str, String) {
    let sentence = match (frame.tone, frame.done) {
        (StageTone::Done, _) => {
            "Doigt ajouté. Vous pouvez maintenant déverrouiller l’écran avec ce doigt."
        }
        (StageTone::Retry, _) => "Pas assez net : reposez le doigt",
        (_, 0) => "Posez le doigt sur le lecteur",
        (_, done) if done * 2 >= STAGES => "Encore un peu : changez légèrement l'angle",
        _ => "Soulevez, puis reposez le doigt",
    };
    (sentence, format!("Étape {} sur {STAGES}", frame.done))
}

fn demo_section<'a>(phase: f32, cycle: u32, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let frame = demo_frame(cycle);
    let pulse = demo_pulse(phase, frame);
    let (sentence, hint) = demo_texts(frame);
    let visual = visual(frame.done, Some(STAGES), frame.tone, phase, pulse, theme);
    let buttons: &[(&'static str, ButtonVariant)] = if frame.tone == StageTone::Done {
        &[("Terminé", ButtonVariant::Primary)]
    } else {
        &[]
    };
    components::section(
        "Démo",
        column![
            container(enroll_card(visual, sentence, &hint, buttons, theme))
                .width(Length::Fixed(FRAME_WIDTH + 40.0)),
            primitives::caption(
                "Une étape par cycle de la phase de la page (1,4 s) : huit étapes, une reprise à \
                 mi-parcours (l'étape ne compte pas), la fin, puis on recommence. La pulsation de \
                 la dernière pièce remplie suit la même phase ; avec --reduce-motion, ni \
                 pulsation ni arc qui tourne.",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// The Security sub-page as Settings draws it, from hyprnux-ui components
/// only: the header, the two switches, the fingers' card with its footer and
/// the information line.
fn mock_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let spacing = theme.spacing();
    let header = row![
        icon_text(IconName::Fingerprint, 40.0).style(theme.text_style(theme.colors().accent)),
        column![
            primitives::heading("Empreintes digitales", HeadingLevel::Large, theme),
            primitives::body_secondary(
                "Posez le doigt pour déverrouiller. La connexion demande le mot de passe.",
                theme,
            ),
        ]
        .spacing(spacing.xxs)
        .width(Length::Fill),
    ]
    .spacing(spacing.md)
    .align_y(Alignment::Center);

    let switches = column![
        primitives::toggle(
            "Déverrouiller l’écran avec l’empreinte digitale",
            Some("Au lieu de taper le mot de passe. 5 échecs le redemandent."),
            true,
            |_| Message::Noop,
            theme,
        ),
        primitives::toggle(
            "Redemander le mot de passe après 48 heures sans l’avoir tapé",
            Some("Le taper une fois réactive l’empreinte digitale."),
            false,
            |_| Message::Noop,
            theme,
        ),
    ]
    .spacing(spacing.sm);

    let fingers = column![
        components::group_header("Doigts enregistrés", theme),
        components::grouped_list(
            vec![
                components::list_row(
                    IconName::Fingerprint,
                    "Index droit",
                    None,
                    primitives::icon_button(IconName::Trash, Message::Noop, theme),
                    theme,
                ),
                components::list_row_pressable(
                    IconName::Plus,
                    "Ajouter un doigt…",
                    None,
                    Space::new(),
                    Some(Message::Noop),
                    theme,
                ),
            ],
            theme,
        ),
    ]
    .spacing(spacing.xs);

    let info = primitives::caption_with_icon(
        IconName::Info,
        "Ajouter ou supprimer un doigt demande une fois le mot de passe.",
        theme,
    );

    column![
        primitives::heading(
            "Sécurité › Empreintes (maquette)",
            HeadingLevel::Large,
            theme
        ),
        column![header, switches, fingers, info].spacing(spacing.lg),
        primitives::caption(
            "La sous-page de Réglages : en-tête, deux interrupteurs (le second éteint), chacun \
             avec son explication, la carte des doigts avec « Ajouter un doigt… » en pied, et la \
             ligne d'information. Rien n'agit ici.",
            theme,
        ),
    ]
    .spacing(spacing.md)
    .into()
}

/// The page. `phase` is the page's indeterminate phase and `cycle` the
/// cycles it has been through (see [`cycle`]); `variant` picks the
/// sections, see the module doc.
pub fn view<'a>(phase: f32, cycle: u32, variant: u8, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let focus = decode(variant);
    let mut page = column![].spacing(theme.spacing().lg);
    if matches!(focus, Focus::All | Focus::Frames) {
        page = page.push(frames_section(phase, theme));
    }
    if matches!(focus, Focus::All | Focus::Demo) {
        page = page.push(demo_section(phase, cycle, theme));
    }
    if matches!(focus, Focus::All | Focus::Mock) {
        page = page.push(mock_section(theme));
    }
    page.into()
}
