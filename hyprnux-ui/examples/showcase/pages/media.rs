//! The store's editorial media: the hero, the gallery and remote
//! images.

use std::sync::OnceLock;

use iced::widget::image::Handle;
use iced::widget::{column, container, row};
use iced::Element;

use hyprnux_ui::components::{self, remote_image, ImageFit, RemoteImageOptions, RemoteImageState};
use hyprnux_ui::primitives;
use hyprnux_ui::theme::HyprnuxTheme;

use crate::Message;

pub fn view<'a>(
    skeleton_phase: f32,
    hero_slides: [usize; HERO_COUNT],
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    column![
        hero_section(skeleton_phase, hero_slides, theme),
        gallery_section(skeleton_phase, theme),
        states_section(skeleton_phase, theme),
        fit_section(theme),
    ]
    .spacing(theme.spacing().lg)
    .into()
}

/// A `width`×`height` diagonal gradient, decoded once: a handle built in
/// `view()` re-uploads every frame.
fn gradient(width: u32, height: u32) -> Handle {
    let pixels: Vec<u8> = (0..width * height)
        .flat_map(|i| {
            let (x, y) = (i % width, i / width);
            let t = (x + y) as f32 / (width + height) as f32;
            [
                (40.0 + 200.0 * t) as u8,
                (90.0 + 80.0 * (1.0 - t)) as u8,
                (200.0 - 120.0 * t) as u8,
                255,
            ]
        })
        .collect();
    Handle::from_rgba(width, height, pixels)
}

fn wide() -> Handle {
    static WIDE: OnceLock<Handle> = OnceLock::new();
    WIDE.get_or_init(|| gradient(1600, 500)).clone()
}

fn tall() -> Handle {
    static TALL: OnceLock<Handle> = OnceLock::new();
    TALL.get_or_init(|| gradient(400, 1200)).clone()
}

fn slot<'a>(
    state: RemoteImageState,
    aspect_ratio: f32,
    fit: ImageFit,
    retry: bool,
    phase: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let options = RemoteImageOptions {
        aspect_ratio,
        fit,
        on_retry: retry.then_some(Message::NoOp),
        ..Default::default()
    };
    container(remote_image(&state, options, phase, theme))
        .width(200.0)
        .into()
}

/// Loading, loaded and failed (with and without retry) at 16:9,
/// 4:3 and 1:1, every state the same size.
fn states_section<'a>(phase: f32, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let mut rows = column![].spacing(theme.spacing().sm);
    for ratio in [16.0 / 9.0, 4.0 / 3.0, 1.0] {
        rows = rows.push(
            row![
                slot(
                    RemoteImageState::Loading,
                    ratio,
                    ImageFit::Cover,
                    false,
                    phase,
                    theme
                ),
                slot(
                    RemoteImageState::Loaded(wide()),
                    ratio,
                    ImageFit::Cover,
                    false,
                    phase,
                    theme
                ),
                slot(
                    RemoteImageState::Failed,
                    ratio,
                    ImageFit::Cover,
                    true,
                    phase,
                    theme
                ),
            ]
            .spacing(theme.spacing().sm),
        );
    }
    components::section(
        "Remote Image",
        column![
            rows,
            primitives::caption(
                "remote_image(&RemoteImageState::{Loading, Loaded(handle), Failed}, RemoteImageOptions { aspect_ratio, fit, radius, on_retry, description }, phase, theme) — one shape in every state; no network inside, the caller keeps the decoded handle",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// A wide and a tall picture, cover and contain.
fn fit_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let ratio = 16.0 / 9.0;
    components::section(
        "Remote Image — Fit",
        column![
            row![
                slot(RemoteImageState::Loaded(wide()), ratio, ImageFit::Cover, false, 0.0, theme),
                slot(RemoteImageState::Loaded(wide()), ratio, ImageFit::Contain, false, 0.0, theme),
            ]
            .spacing(theme.spacing().sm),
            row![
                slot(RemoteImageState::Loaded(tall()), ratio, ImageFit::Cover, false, 0.0, theme),
                slot(RemoteImageState::Loaded(tall()), ratio, ImageFit::Contain, false, 0.0, theme),
            ]
            .spacing(theme.spacing().sm),
            primitives::caption(
                "ImageFit::Cover fills the slot, cropped; ImageFit::Contain shows it whole on the slot's neutral tile (wide, then tall picture)",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// The Media page's gallery id prefix (thumbnail focus on close).
pub const GALLERY_ID: &str = "media-gallery";

/// Six pictures: four loaded, one failed, one still loading (slow).
pub fn gallery_items() -> Vec<components::GalleryItem> {
    let loaded = |handle: Handle, what: &str| components::GalleryItem {
        image: RemoteImageState::Loaded(handle),
        description: Some(what.to_string()),
    };
    vec![
        loaded(wide(), "The main window, in dark mode"),
        loaded(tall(), "Settings on a narrow window"),
        components::GalleryItem {
            image: RemoteImageState::Failed,
            description: Some("The editor's split view".to_string()),
        },
        loaded(wide(), "Export dialog"),
        components::GalleryItem {
            image: RemoteImageState::Loading,
            description: None,
        },
        loaded(tall(), "The mobile layout"),
    ]
}

/// The strip; a thumbnail opens the viewer over the window
/// (`--open-viewer N` opens it on picture N).
fn gallery_section<'a>(phase: f32, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let options = components::GalleryOptions {
        id: GALLERY_ID.to_string(),
        thumbnail_width: 200.0,
        ..Default::default()
    };
    components::section(
        "Gallery",
        column![
            components::gallery(&gallery_items(), options, Message::GalleryOpen, phase, theme),
            primitives::caption(
                "gallery(&items, GalleryOptions { id, thumbnail_width, aspect_ratio }, on_open, phase, theme) is the strip; gallery_viewer(&items, state, on_step, on_close, phase, theme) -> Option<Element> goes to the app's modal_overlay_maybe. Left/Right step, Escape closes, Tab stays inside; focus returns to gallery_thumbnail_id(id, n)",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// How many heroes the Media page shows (five slides, two, one).
pub const HERO_COUNT: usize = 3;

/// Five slides (a long title, a failed and a loading picture),
/// two, and one (no arrows, no dots). `--hero-slide N` starts the first on
/// slide N.
fn hero_section<'a>(
    phase: f32,
    slides: [usize; HERO_COUNT],
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let see = |theme: &HyprnuxTheme| -> Element<'a, Message> {
        primitives::button(
            "See app",
            hyprnux_ui::theme::ButtonVariant::Primary,
            Message::HeroShow(0, 0),
            theme,
        )
    };
    let slide = |image: RemoteImageState, title: &str, subtitle: Option<&str>, action: bool| {
        components::HeroSlide {
            image,
            title: title.to_string(),
            subtitle: subtitle.map(str::to_string),
            action: action.then(|| see(theme)),
        }
    };
    let five = vec![
        slide(
            RemoteImageState::Loaded(wide()),
            "Draw anything",
            Some("A vector editor that stays out of your way"),
            true,
        ),
        slide(
            RemoteImageState::Loaded(tall()),
            "A very long featured title that has to wrap onto a second line on a narrow window",
            Some("The subtitle wraps too, and the panel grows with it, never over the dots"),
            true,
        ),
        slide(
            RemoteImageState::Failed,
            "Offline picture",
            Some("The failed tile keeps the slide's shape"),
            false,
        ),
        slide(RemoteImageState::Loading, "Still loading", None, true),
        slide(
            RemoteImageState::Loaded(wide()),
            "Last slide",
            Some("Next is off here: nothing wraps"),
            false,
        ),
    ];
    let two = vec![
        slide(
            RemoteImageState::Loaded(tall()),
            "Two slides",
            Some("First"),
            false,
        ),
        slide(
            RemoteImageState::Loaded(wide()),
            "Two slides",
            Some("Second"),
            false,
        ),
    ];
    let one = vec![slide(
        RemoteImageState::Loaded(wide()),
        "One slide",
        Some("No arrows and no dots"),
        true,
    )];
    components::section(
        "Hero",
        column![
            components::hero(five, slides[0], |n| Message::HeroShow(0, n), phase, theme),
            components::hero(two, slides[1], |n| Message::HeroShow(1, n), phase, theme),
            components::hero(one, slides[2], |n| Message::HeroShow(2, n), phase, theme),
            primitives::caption(
                "hero(slides, current, on_select, phase, theme): the caller owns current; nothing advances by itself. Arrows step and stop at the ends; the dots are one Tab stop that Left/Right move. Text sits on a Regular panel, never on the picture. Reduce motion cuts instead of sliding",
                theme,
            ),
        ]
        .spacing(theme.spacing().lg),
        theme,
    )
}
