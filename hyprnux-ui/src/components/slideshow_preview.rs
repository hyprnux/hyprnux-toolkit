//! `slideshow_preview` — a small preview of a slideshow, for the row or
//! the panel where a collection is chosen: the pictures it will show, at a
//! glance.
//!
//! ```ignore
//! components::slideshow_preview(&collection.handles, state.slide, SlideshowPreviewOptions::default(), &theme)
//! ```
//!
//! A mosaic: the `current` picture large, the next two beside it, and how
//! many more on the last one. Nothing moves by itself: there is no timer
//! in here. The caller says which picture is `current`, from its own
//! clock and only while the preview shows; a new `current` redraws it.
//!
//! With no picture it shows an empty well with the slideshow glyph, so
//! the panel does not jump when the collection arrives. The view never
//! builds an `image::Handle`: the caller decodes each picture once.

use iced::widget::image::Handle;
use iced::widget::{column, container, image, row, stack, text};
use iced::{Background, Border, ContentFit, Element, Length};

use crate::icons::{icon_text, IconName};
use crate::primitives::count_badge::neutral_pill;
use crate::theme::{FontRole, HyprnuxTheme};

/// The preview's height (its width follows its parent).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlideshowPreviewOptions {
    pub height: f32,
}

impl Default for SlideshowPreviewOptions {
    fn default() -> Self {
        Self { height: 140.0 }
    }
}

/// The mosaic's pictures from `current` on (at most three) and how many of
/// the collection that leaves unseen.
fn mosaic_cells(count: usize, current: usize) -> (Vec<usize>, usize) {
    if count == 0 {
        return (Vec::new(), 0);
    }
    let shown = count.min(3);
    let cells = (0..shown).map(|step| (current + step) % count).collect();
    (cells, count - shown)
}

/// A picture filling its cell, cropped, corners rounded.
fn picture<'a, Message: 'a>(handle: &Handle, height: f32, radius: f32) -> Element<'a, Message> {
    image(handle.clone())
        .width(Length::Fill)
        .height(Length::Fixed(height))
        .content_fit(ContentFit::Cover)
        .border_radius(radius)
        .into()
}

/// The empty well: the slideshow glyph on the hover tint.
fn empty<'a, Message: 'a>(height: f32, radius: f32, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let well = theme.colors().hover_overlay;
    let glyph = icon_text(IconName::Slideshow, theme.sizing().icon_large)
        .line_height(1.0)
        .color(theme.colors().text_disabled);
    container(glyph)
        .width(Length::Fill)
        .height(Length::Fixed(height))
        .center_x(Length::Fill)
        .center_y(Length::Fixed(height))
        .style(move |_: &iced::Theme| container::Style {
            background: Some(Background::Color(well)),
            border: Border {
                radius: radius.into(),
                ..Border::default()
            },
            ..container::Style::default()
        })
        .into()
}

/// "+N" on an opaque pill, bottom right of the last mosaic cell.
fn more_pill<'a, Message: 'a>(extra: usize, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let label = text(format!("+{extra}"))
        .font(theme.font_at_weight(FontRole::Small, theme.typography().weights.medium))
        .size(theme.typography().label)
        .color(theme.text_primary());
    container(neutral_pill(label, [0.0, theme.spacing().xs], theme))
        .padding(theme.spacing().xs)
        .align_right(Length::Fill)
        .align_bottom(Length::Fill)
        .into()
}

fn mosaic<'a, Message: 'a>(
    images: &[Handle],
    current: usize,
    height: f32,
    radius: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let (cells, extra) = mosaic_cells(images.len(), current);
    let gap = theme.spacing().xxs;
    let big = picture(&images[cells[0]], height, radius);
    if cells.len() == 1 {
        return big;
    }
    let small_height = if cells.len() == 2 {
        height
    } else {
        (height - gap) / 2.0
    };
    let mut side = column![].spacing(gap).width(Length::FillPortion(1));
    for (place, &index) in cells.iter().enumerate().skip(1) {
        let cell = picture(&images[index], small_height, radius);
        side = if place == cells.len() - 1 && extra > 0 {
            side.push(stack![cell, more_pill(extra, theme)])
        } else {
            side.push(cell)
        };
    }
    row![container(big).width(Length::FillPortion(2)), side]
        .spacing(gap)
        .into()
}

/// The preview — see this module's doc. `current` wraps around the
/// collection.
pub fn slideshow_preview<'a, Message: 'a>(
    images: &[Handle],
    current: usize,
    options: SlideshowPreviewOptions,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let radius = theme.radii().small;
    if images.is_empty() {
        return empty(options.height, radius, theme);
    }
    mosaic(images, current, options.height, radius, theme)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mosaic_shows_three_from_current_and_counts_the_rest() {
        assert_eq!(mosaic_cells(0, 0), (vec![], 0));
        assert_eq!(mosaic_cells(1, 0), (vec![0], 0));
        assert_eq!(mosaic_cells(2, 1), (vec![1, 0], 0));
        assert_eq!(mosaic_cells(6, 0), (vec![0, 1, 2], 3));
        assert_eq!(mosaic_cells(6, 5), (vec![5, 0, 1], 3));
        assert_eq!(mosaic_cells(6, 13), (vec![1, 2, 3], 3));
    }
}
