//! The wallpaper library's pieces, as Settings' right side sheet
//! will hold them: the collection picker, a collection's grid with its
//! dynamic pictures marked, and the slideshow preview. The "Marks" and
//! "Slideshow preview" sections show each piece alone. The pictures are
//! drawn here, decoded once.

use iced::widget::image::Handle;
use iced::widget::{column, container, Space};
use iced::{Element, Length};

use hyprnux_ui::components::{
    self, GridTile, SlideshowPreviewOptions, TileGridOptions, TileMarker, TileMarkerKind,
};
use hyprnux_ui::primitives;
use hyprnux_ui::theme::{HeadingLevel, HyprnuxTheme};

use crate::Message;

/// The panel's width: Settings' side sheet at its usual size.
const PANEL_WIDTH: f32 = 380.0;

/// A picture of a collection: its name, whether it is dynamic, and its
/// handle.
pub struct Picture {
    name: &'static str,
    dynamic: bool,
    handle: Handle,
}

/// A collection: a display name, its source folder and its pictures.
pub struct Collection {
    name: &'static str,
    folder: &'static str,
    pictures: Vec<Picture>,
}

/// A collection's name in the picker, with how many pictures it holds.
#[derive(Debug, Clone, PartialEq)]
pub struct CollectionChoice {
    pub index: usize,
    label: String,
}

impl std::fmt::Display for CollectionChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

pub struct LibraryState {
    pub collection: usize,
    pub picked: usize,
    collections: Vec<Collection>,
}

impl LibraryState {
    pub fn new() -> Self {
        let set = |names: &[(&'static str, bool)], seed: u32| {
            names
                .iter()
                .enumerate()
                .map(|(n, &(name, dynamic))| Picture {
                    name,
                    dynamic,
                    handle: landscape(seed + n as u32),
                })
                .collect()
        };
        Self {
            collection: 0,
            picked: 0,
            collections: vec![
                Collection {
                    name: "Hyprnux",
                    folder: "/usr/share/backgrounds/hyprnux",
                    pictures: set(
                        &[
                            ("Default", true),
                            ("Dusk sunrise", true),
                            ("Dunes", false),
                            ("Glacier", false),
                        ],
                        0,
                    ),
                },
                Collection {
                    name: "Hyprnux Community",
                    folder: "/usr/share/backgrounds/hyprnux-community",
                    pictures: set(
                        &[
                            ("Harbour", false),
                            ("Forest at night", true),
                            ("Old town", false),
                            ("Lavender", false),
                            ("Coast", false),
                            ("Northern lights", true),
                            ("Rice fields", false),
                        ],
                        7,
                    ),
                },
                Collection {
                    name: "Wallpapers",
                    folder: "~/Pictures/Wallpapers",
                    pictures: set(&[("IMG_2041", false), ("IMG_2077", false)], 19),
                },
            ],
        }
    }

    fn choices(&self) -> Vec<CollectionChoice> {
        self.collections
            .iter()
            .enumerate()
            .map(|(index, set)| CollectionChoice {
                index,
                label: format!("{} ({})", set.name, set.pictures.len()),
            })
            .collect()
    }

    fn current(&self) -> &Collection {
        &self.collections[self.collection.min(self.collections.len() - 1)]
    }
}

/// A 320×200 landscape: a sky gradient, a sun and a ridge, its hues turned
/// by `seed` so each picture of a collection reads apart.
fn landscape(seed: u32) -> Handle {
    let (width, height) = (320u32, 200u32);
    let hue = (seed as f32 * 0.61).fract();
    let tint = |base: f32, shift: f32| ((base + 120.0 * (hue + shift).fract()).min(255.0)) as u8;
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let t = y as f32 / height as f32;
            let ridge = 0.62 + 0.08 * ((x as f32 / 37.0 + seed as f32).sin());
            let (dx, dy) = (x as f32 - 220.0, y as f32 - 70.0);
            let sun = (1.0 - (dx * dx + dy * dy).sqrt() / 34.0).clamp(0.0, 1.0);
            let (r, g, b) = if t > ridge {
                (tint(20.0, 0.5), tint(30.0, 0.7), tint(40.0, 0.9))
            } else {
                (
                    (tint(60.0, 0.0) as f32 * (1.0 - t) + 200.0 * sun).min(255.0) as u8,
                    (tint(70.0, 0.3) as f32 * (1.0 - t) + 170.0 * sun).min(255.0) as u8,
                    (tint(110.0, 0.6) as f32 + 40.0 * t).min(255.0) as u8,
                )
            };
            pixels.extend([r, g, b, 255]);
        }
    }
    Handle::from_rgba(width, height, pixels)
}

/// Which picture the slideshow shows after `elapsed` seconds: one picture
/// every 3.5 s.
pub fn slide_at(elapsed: f32) -> usize {
    const PERIOD: f32 = 3.5;
    (elapsed.max(0.0) / PERIOD) as usize
}

/// A tile's picture: the collection's thumbnail, cropped, in a fixed well.
fn well<'a>(handle: &Handle, dimmed: bool, theme: &HyprnuxTheme) -> Element<'a, Message> {
    iced::widget::image(handle.clone())
        .width(Length::Fill)
        .height(Length::Fixed(72.0))
        .content_fit(iced::ContentFit::Cover)
        .border_radius(theme.radii().small)
        .opacity(if dimmed { 0.45_f32 } else { 1.0_f32 })
        .into()
}

/// `set`'s tiles, the dynamic ones marked, `picked` selected.
fn tiles(set: &Collection, picked: Option<usize>) -> Vec<GridTile<(usize, Handle)>> {
    set.pictures
        .iter()
        .enumerate()
        .map(|(index, picture)| {
            let tile = GridTile::new(
                (index, picture.handle.clone()),
                picture.name,
                picked == Some(index),
            );
            if picture.dynamic {
                tile.with_marker(TileMarker::new(TileMarkerKind::Dynamic, "Dynamic"))
            } else {
                tile
            }
        })
        .collect()
}

const GRID: TileGridOptions = TileGridOptions {
    min_tile_width: 104.0,
    max_columns: 3,
};

/// The side sheet's content: picker, collection header, grid, slideshow.
fn panel<'a>(state: &LibraryState, slide: usize, theme: &'a HyprnuxTheme) -> Element<'a, Message> {
    let set = state.current();
    let choices = state.choices();
    let selected = choices.get(state.collection).cloned();
    let picker = primitives::pick_list(
        choices,
        selected.as_ref(),
        |choice: CollectionChoice| Message::LibraryCollection(choice.index),
        theme,
    );
    let header = column![
        primitives::heading(set.name, HeadingLevel::Small, theme),
        primitives::caption(
            &format!("{} pictures · {}", set.pictures.len(), set.folder),
            theme
        ),
    ]
    .spacing(theme.spacing().xxs);
    let grid = components::tile_grid(
        tiles(set, Some(state.picked)),
        GRID,
        move |(_, handle): &(usize, Handle), dimmed| well(handle, dimmed, theme),
        |(index, _)| Message::LibraryPicked(*index),
        theme,
    );
    let handles: Vec<Handle> = set.pictures.iter().map(|p| p.handle.clone()).collect();
    let slideshow =
        components::slideshow_preview(&handles, slide, SlideshowPreviewOptions::default(), theme);
    let content = column![
        primitives::caption("Collection", theme),
        picker,
        header,
        grid,
        primitives::heading("Slideshow", HeadingLevel::Small, theme),
        slideshow,
    ]
    .spacing(theme.spacing().sm);
    container(components::card(content, theme))
        .width(Length::Fixed(PANEL_WIDTH))
        .into()
}

/// The mark on two tiles: a dynamic picture and a slideshow.
fn marks_section<'a>(state: &LibraryState, theme: &'a HyprnuxTheme) -> Element<'a, Message> {
    let set = &state.collections[0];
    let marks = [
        (TileMarkerKind::Dynamic, "Dynamic"),
        (TileMarkerKind::Slideshow, "Slideshow"),
    ];
    let tiles: Vec<_> = set
        .pictures
        .iter()
        .zip(marks)
        .enumerate()
        .map(|(index, (picture, (kind, label)))| {
            GridTile::new((index, picture.handle.clone()), picture.name, false)
                .with_marker(TileMarker::new(kind, label))
        })
        .collect();
    components::section(
        "Marks",
        column![
            container(components::tile_grid(
                tiles,
                TileGridOptions {
                    min_tile_width: 104.0,
                    max_columns: 2,
                },
                move |(_, handle): &(usize, Handle), dimmed| well(handle, dimmed, theme),
                |(index, _)| Message::LibraryPicked(*index),
                theme,
            ))
            .width(Length::Fixed(250.0)),
            primitives::caption(
                "GridTile::with_marker(TileMarker::new(TileMarkerKind::Dynamic, label)) — the grid draws the mark in the preview's top right corner, on an opaque round ground, its label as the tooltip; a mark never changes the tile's size",
                theme,
            ),
            kinds(set, theme),
            primitives::caption(
                "TileMarkerKind::DynamicAppearance | DynamicTime | DynamicSolar | Slideshow — one glyph per sort (light/dark, time of day, sun, slideshow); Dynamic for a sort the caller does not know",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

/// One tile per sort of mark.
fn kinds<'a>(set: &Collection, theme: &'a HyprnuxTheme) -> Element<'a, Message> {
    let sorts = [
        (TileMarkerKind::DynamicAppearance, "Light / dark"),
        (TileMarkerKind::DynamicTime, "Time of day"),
        (TileMarkerKind::DynamicSolar, "Sun"),
        (TileMarkerKind::Slideshow, "Slideshow"),
    ];
    let tiles: Vec<_> = set
        .pictures
        .iter()
        .cycle()
        .zip(sorts)
        .enumerate()
        .map(|(index, (picture, (kind, label)))| {
            GridTile::new((index, picture.handle.clone()), label, false)
                .with_marker(TileMarker::new(kind, label))
        })
        .collect();
    components::tile_grid(
        tiles,
        TileGridOptions {
            min_tile_width: 104.0,
            max_columns: 4,
        },
        move |(_, handle): &(usize, Handle), dimmed| well(handle, dimmed, theme),
        |(index, _)| Message::LibraryPicked(*index),
        theme,
    )
}

/// The slideshow preview of a seven-picture collection.
fn slideshow_section<'a>(
    state: &LibraryState,
    slide: usize,
    theme: &'a HyprnuxTheme,
) -> Element<'a, Message> {
    let handles: Vec<Handle> = state.collections[1]
        .pictures
        .iter()
        .map(|p| p.handle.clone())
        .collect();
    components::section(
        "Slideshow preview",
        column![
            container(components::slideshow_preview(
                &handles,
                slide,
                SlideshowPreviewOptions::default(),
                theme,
            ))
            .width(Length::Fixed(300.0)),
            primitives::caption(
                "slideshow_preview(images, current, SlideshowPreviewOptions { height }, theme) — the current picture large, the next two beside it, \"+N\" for the rest; no timer inside: the caller gives the picture",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

/// Loading and empty: the grid's placeholder and the empty preview.
fn states_section<'a>(theme: &'a HyprnuxTheme) -> Element<'a, Message> {
    let loading = (0..3).map(|n| GridTile::new(n, "", false)).collect();
    components::section(
        "Loading and empty",
        column![
            container(components::tile_grid_placeholder(
                loading,
                GRID,
                |_: &i32, _| Space::new()
                    .width(Length::Fill)
                    .height(Length::Fixed(72.0))
                    .into(),
                theme,
            ))
            .width(Length::Fixed(PANEL_WIDTH)),
            container(components::slideshow_preview(
                &[],
                0,
                SlideshowPreviewOptions::default(),
                theme,
            ))
            .width(Length::Fixed(300.0)),
            primitives::caption(
                "tile_grid_placeholder while a collection is read; slideshow_preview with no picture is an empty well",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

pub fn view<'a>(
    state: &LibraryState,
    slide: usize,
    theme: &'a HyprnuxTheme,
) -> Element<'a, Message> {
    column![
        components::section(
            "Library panel",
            column![
                panel(state, slide, theme),
                primitives::caption(
                    "Settings › Wallpaper, right side sheet: the collection picker (pick_list), the collection's header, its grid (tile_grid, dynamic pictures marked) and its slideshow",
                    theme,
                ),
            ]
            .spacing(theme.spacing().sm),
            theme,
        ),
        marks_section(state, theme),
        slideshow_section(state, slide, theme),
        states_section(theme),
    ]
    .spacing(theme.spacing().lg)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_picture_every_three_and_a_half_seconds() {
        assert_eq!(slide_at(0.0), 0);
        assert_eq!(slide_at(3.4), 0);
        assert_eq!(slide_at(3.6), 1);
        assert_eq!(slide_at(7.1), 2);
        assert_eq!(slide_at(-1.0), 0);
    }
}
