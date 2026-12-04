//! Window Chrome showcase page — demos the real, shipped
//! `window_controls_cluster` (production code, no
//! reimplementation) across its states, plus a specimen board comparing
//! every `ChromeStyle` side by side with every hover state forced
//! (`ForcedHover`) for a deterministic, screenshottable grid.
//!
//! Every chrome glyph is drawn as centered vector geometry (canvas), never
//! a font glyph — see `components::window_chrome`'s "Vector glyph
//! rendering" section doc for why that guarantees centering. `Dots`
//! reveals glyphs in neutral ink on cluster-hover, with an item's own
//! semantic color per-item only.
//!
//! The live controls of this very window follow the appearance cascade
//! (`windowControlsStyle`, `windowControlsSide`), or `--chrome-style
//! handle|dots|menu|none` and `--chrome-side left|center|right` on top.

use iced::widget::{column, container, row, Space};
use iced::{Alignment, Element, Length};

use hyprnux_ui::chrome;
use hyprnux_ui::components::window_chrome::{
    specimen_cluster, specimen_cluster_with_labels, ChromeMenuLabels, ForcedHover,
};
use hyprnux_ui::components::{
    self, ChromeAction, ChromeConfig, ChromeState, ChromeStyle, ChromeVisibility,
    WindowControlsSide,
};
use hyprnux_ui::hyprland::window_control::DispatchBackend;
use hyprnux_ui::primitives;
use hyprnux_ui::theme::{Elevation, HyprnuxTheme, SurfaceLevel};

use crate::Message;

// -- "Window control styles" specimen board --
//
// Handle / Dots / Menu x Idle / Hover / Hover Close. Each cell is a strip
// painted like the real top of a window (the `Thin`/`Flat` surface
// `chrome::Controller::controls_overlay` sits on), the cluster at its right end. Cells are
// `Length::Shrink`-tall: `Menu`'s open cells hold the popover panel below
// the badge, in-flow (see `menu_cluster_inner`'s specimen branch), so rows
// align `Start` and every strip's top edge lines up across columns.
const BOARD_LABEL_WIDTH: f32 = 64.0;
/// Wide enough for `Menu`'s real 216px popover panel plus the strip's own
/// padding; three columns plus the label column fit the ~767px content
/// width of the 1055-wide QA bench.
const BOARD_COL_WIDTH: f32 = 224.0;
const BOARD_STRIP_H_PADDING: f32 = 4.0;

fn chrome_style_board<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    // Floating, so Pin shows in every cell.
    let state = ChromeState {
        floating: true,
        pinned: false,
        fullscreen: false,
    };

    let columns: [(&str, ForcedHover); 3] = [
        ("Idle", ForcedHover::None),
        ("Hover", ForcedHover::Cluster),
        ("Hover Close", ForcedHover::Item(ChromeAction::Close)),
    ];
    // The left corner mirrors the dots: close first, at the edge.
    let rows: [(&str, ChromeStyle, WindowControlsSide); 4] = [
        ("Handle", ChromeStyle::Handle, WindowControlsSide::Right),
        ("Dots", ChromeStyle::Dots, WindowControlsSide::Right),
        ("Dots, left", ChromeStyle::Dots, WindowControlsSide::Left),
        ("Menu", ChromeStyle::Menu, WindowControlsSide::Right),
    ];

    let mut header = row![Space::new().width(BOARD_LABEL_WIDTH)].spacing(theme.spacing().xs);
    for (label, _) in columns {
        header = header.push(
            container(primitives::caption(label, theme))
                .width(BOARD_COL_WIDTH)
                .align_x(Alignment::Center),
        );
    }

    let mut grid = column![header].spacing(theme.spacing().xs);
    for (row_label, style, side) in rows {
        let mut r = row![container(primitives::label_text(row_label, theme))
            .width(BOARD_LABEL_WIDTH)
            .height(theme.sizing().chrome_band)
            .align_y(Alignment::Center)]
        .spacing(theme.spacing().xs)
        .align_y(Alignment::Start);

        for &(_, forced) in &columns {
            let cluster = specimen_cluster(
                style,
                state,
                theme.sizing().chrome_band,
                side,
                theme,
                forced,
                &|_| Message::Noop,
            );
            let strip = container(
                if side == WindowControlsSide::Left {
                    row![cluster, Space::new().width(Length::Fill)]
                } else {
                    row![Space::new().width(Length::Fill), cluster]
                }
                .width(Length::Fill)
                .align_y(Alignment::Start),
            )
            .width(BOARD_COL_WIDTH)
            .padding(iced::Padding {
                top: 0.0,
                bottom: BOARD_STRIP_H_PADDING,
                left: BOARD_STRIP_H_PADDING,
                right: BOARD_STRIP_H_PADDING,
            })
            .style(theme.surface_style(SurfaceLevel::Thin, Elevation::Flat));

            r = r.push(strip);
        }
        grid = grid.push(r);
    }

    components::section(
        "Window control styles (Handle / Dots / Menu)",
        column![
            grid,
            primitives::caption(
                "Handle / Dots / Menu (ChromeStyle) x Idle / Hover / Hover Close, forced per-cell \
                 via specimen_cluster's ForcedHover — not a real pointer. The handle's hover \
                 shows the dots in the handle's own zone, the same size as the dots'. In the \
                 left corner close comes first, at the edge. Try the \
                 real thing on this window with --chrome-style handle|dots|menu|none and \
                 --chrome-side left|center|right.",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

pub fn view<'a>(theme: &HyprnuxTheme, controller: &chrome::Controller) -> Element<'a, Message> {
    column![
        chrome_style_board(theme),
        live_controller_section(theme, controller),
        chrome_states_section(theme),
        menu_localized_section(theme),
        visibility_modes_section(theme),
        drag_region_section(theme),
    ]
    .spacing(theme.spacing().lg)
    .into()
}

/// Live state read straight from the real `chrome::Controller` driving
/// this app's own top bar — floating/pinned/fullscreen as last fetched
/// from `hyprctl clients -j`, the resolved window handle (if any), and
/// which `DispatchBackend` this process detected (made visible rather
/// than only provable via `strace`).
fn live_controller_section<'a>(
    theme: &HyprnuxTheme,
    controller: &chrome::Controller,
) -> Element<'a, Message> {
    let state = controller.state();
    let backend = match controller.backend() {
        DispatchBackend::LuaRepl => {
            "LuaRepl — hyprctl repl \"return hl.dispatch(hl.dsp.window.…)\""
        }
        DispatchBackend::Classic => "Classic — hyprctl dispatch <name> <args>",
    };
    let handle = controller
        .handle()
        .map(|_| "resolved".to_string())
        .unwrap_or_else(|| "not yet resolved".to_string());

    components::section(
        "Live Controller State (chrome::Controller)",
        column![
            components::key_value("Detected backend", backend, theme),
            components::key_value(
                "Floating",
                if state.floating { "true" } else { "false" },
                theme
            ),
            components::key_value(
                "Pinned",
                if state.pinned { "true" } else { "false" },
                theme
            ),
            components::key_value(
                "Fullscreen",
                if state.fullscreen { "true" } else { "false" },
                theme
            ),
            components::key_value("Window handle", &handle, theme),
            primitives::caption(
                "Fetched once on window-open/focus-gain and once after every chrome-button press — never per-frame. Hover the cluster on the app's own top bar above to see the idle-neutral -> colored+glyph reveal live.",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

/// The real cluster (`window_controls_cluster`, through `specimen_cluster`)
/// across its states: idle-neutral, hovered (colors + glyphs), no Pin (tiled), and each
/// of floating/pinned/fullscreen's own icon/enabled changes. `Pressed`
/// (6% darken) isn't included — it's a transient per-click visual with no
/// static config to render it from; press and hold any dot on the live top
/// bar above to see it.
fn chrome_states_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let states: [(&str, ChromeState, bool); 6] = [
        (
            "Tiled — idle (neutral, no glyph; no Pin: only a floating window pins)",
            ChromeState {
                floating: false,
                pinned: false,
                fullscreen: false,
            },
            false,
        ),
        (
            "Tiled — hovered",
            ChromeState {
                floating: false,
                pinned: false,
                fullscreen: false,
            },
            true,
        ),
        (
            "Floating — idle",
            ChromeState {
                floating: true,
                pinned: false,
                fullscreen: false,
            },
            false,
        ),
        (
            "Floating — hovered",
            ChromeState {
                floating: true,
                pinned: false,
                fullscreen: false,
            },
            true,
        ),
        (
            "Floating + Pinned — hovered",
            ChromeState {
                floating: true,
                pinned: true,
                fullscreen: false,
            },
            true,
        ),
        (
            "Fullscreen — hovered",
            ChromeState {
                floating: true,
                pinned: false,
                fullscreen: true,
            },
            true,
        ),
    ];

    let mut col = column![].spacing(theme.spacing().md);
    for (label, state, hovered) in states {
        let hover = if hovered {
            ForcedHover::Cluster
        } else {
            ForcedHover::None
        };
        let cluster = specimen_cluster(
            ChromeStyle::Dots,
            state,
            28.0,
            WindowControlsSide::Right,
            theme,
            hover,
            &|_| Message::Noop,
        );
        col = col.push(
            column![
                primitives::label_text(label, theme),
                corner_band(cluster, theme),
            ]
            .spacing(theme.spacing().xs),
        );
    }

    components::section(
        "Control Cluster — States",
        column![
            col,
            primitives::caption(
                "window_controls_cluster / specimen_cluster — the right-corner cluster, Fullscreen/Pin/Float/Close (no Pin while tiled), Close outermost at the trailing edge. A window places it with chrome::Controller::controls_overlay.",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// French localization example for `ChromeStyle::Menu`'s popover — see
/// `ChromeMenuLabels`'s doc and `chrome::Controller::controls_overlay_with_labels`. Both cells force
/// `ForcedHover::Cluster` (panel open, no row hovered) via
/// `specimen_cluster_with_labels` so the comparison is static and
/// screenshottable; a live, hover-driven `Menu` cluster is this window's own
/// (`--chrome-style menu`).
fn menu_localized_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let fr_labels = ChromeMenuLabels::new("Plein écran", "Épingler", "Flottant", "Fermer");
    let state = ChromeState {
        floating: true,
        pinned: false,
        fullscreen: false,
    };

    let cell = |content: Element<'a, Message>, caption: &'a str| {
        column![
            container(content)
                .padding(theme.spacing().md)
                .style(theme.surface_style(SurfaceLevel::Thin, Elevation::Flat)),
            primitives::caption(caption, theme),
        ]
        .spacing(theme.spacing().xs)
    };

    let boards = row![
        cell(
            specimen_cluster(
                ChromeStyle::Menu,
                state,
                28.0,
                WindowControlsSide::Right,
                theme,
                ForcedHover::Cluster,
                &|_| Message::Noop,
            ),
            "English (default)",
        ),
        cell(
            specimen_cluster_with_labels(
                ChromeStyle::Menu,
                state,
                28.0,
                WindowControlsSide::Right,
                &fr_labels,
                theme,
                ForcedHover::Cluster,
                &|_| Message::Noop,
            ),
            "fr-FR (specimen_cluster_with_labels)",
        ),
    ]
    .spacing(theme.spacing().lg);

    components::section(
        "Menu Popover — Localized Labels (ChromeMenuLabels)",
        column![
            boards,
            primitives::caption(
                "chrome::Controller::controls_overlay_with_labels(theme, &labels, on_action) — the window's own controls with caller-owned copy for the Menu popover.",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn visibility_modes_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let modes: [(&str, ChromeConfig); 4] = [
        (
            "Always",
            ChromeConfig {
                show_title: false,
                visibility: ChromeVisibility::Always,
                state: ChromeState::default(),
                hovered: false,
                style: ChromeStyle::Dots,
                side: WindowControlsSide::Right,
            },
        ),
        (
            "Auto — tiled (collapses to nothing)",
            ChromeConfig {
                show_title: false,
                visibility: ChromeVisibility::Auto,
                state: ChromeState::default(),
                hovered: false,
                style: ChromeStyle::Dots,
                side: WindowControlsSide::Right,
            },
        ),
        (
            "Auto — floating (renders)",
            ChromeConfig {
                show_title: false,
                visibility: ChromeVisibility::Auto,
                state: ChromeState {
                    floating: true,
                    ..ChromeState::default()
                },
                hovered: false,
                style: ChromeStyle::Dots,
                side: WindowControlsSide::Right,
            },
        ),
        (
            "Hidden",
            ChromeConfig {
                show_title: false,
                visibility: ChromeVisibility::Hidden,
                state: ChromeState::default(),
                hovered: false,
                style: ChromeStyle::Dots,
                side: WindowControlsSide::Right,
            },
        ),
    ];

    let mut col = column![].spacing(theme.spacing().md);
    for (label, config) in modes {
        let content: Element<'a, Message> = if config.controls_shown() {
            corner_band(
                specimen_cluster(
                    config.style,
                    config.state,
                    28.0,
                    config.side,
                    theme,
                    ForcedHover::None,
                    &|_| Message::Noop,
                ),
                theme,
            )
        } else {
            container(primitives::caption(
                "(controls_shown() is false — controls_overlay returns None)",
                theme,
            ))
            .padding(theme.spacing().sm)
            .width(380.0)
            .into()
        };
        col = col.push(
            column![primitives::label_text(label, theme), content].spacing(theme.spacing().xs),
        );
    }

    components::section("Visibility Modes", col, theme)
}

/// A cluster at the right end of a 380px band on the window's top strip
/// tint, as it sits in a window's corner.
fn corner_band<'a>(cluster: Element<'a, Message>, theme: &HyprnuxTheme) -> Element<'a, Message> {
    container(cluster)
        .width(380.0)
        .height(theme.sizing().title_bar_height)
        .padding([0.0, 12.0])
        .align_x(Alignment::End)
        .align_y(Alignment::Center)
        .style(theme.surface_style(SurfaceLevel::Thin, Elevation::Flat))
        .into()
}

fn drag_region_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Drag Region",
        column![
            components::drag_region(
                primitives::body_secondary("← Click and drag this area to move the window →", theme),
                Message::DragWindow,
                theme,
            ),
            primitives::caption(
                "drag_region(content, on_drag, theme) — MouseArea wrapper that emits on_press for window dragging",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}
