//! An image slot of a fixed shape that goes from loading to loaded or
//! failed without moving the page: screenshots, banners. No
//! network inside: the caller fetches and decodes the picture, builds its
//! `image::Handle` once and keeps it in its state (a handle built in
//! `view()` gets a new id and re-uploads every frame).
//!
//! Loading is a skeleton block, loaded the picture clipped to the corner
//! radius, failed a neutral tile with an image glyph, a short text and an
//! optional retry button. All three keep the ratio. There is no fade from
//! the placeholder to the picture, so reduce motion changes nothing here
//! but the skeleton's own sweep.

use iced::widget::text::Wrapping;
use iced::widget::{column, container, image, text};
use iced::{Background, Border, ContentFit, Element, Length};

use crate::icons::{icon_text, IconName};
use crate::internal::aspect::with_aspect;
use crate::primitives::skeleton::skeleton_block;
use crate::theme::{ButtonSize, ButtonVariant, HyprnuxTheme, SurfaceLevel};

/// Where the picture is.
#[derive(Debug, Clone, PartialEq)]
pub enum RemoteImageState {
    Loading,
    /// Decoded, kept by the caller.
    Loaded(image::Handle),
    Failed,
}

/// How a picture fills its slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageFit {
    /// Fills the slot, cropped: banners, cards.
    #[default]
    Cover,
    /// Whole, centered on the slot's tile: screenshots seen in full.
    Contain,
}

/// [`remote_image`]'s options, built with `..Default::default()`.
#[derive(Debug, Clone)]
pub struct RemoteImageOptions<Message> {
    /// Width over height (16:9 is `16.0 / 9.0`). Default 16:9.
    pub aspect_ratio: f32,
    pub fit: ImageFit,
    /// `None` is the theme's `Regular` radius.
    pub radius: Option<f32>,
    /// A retry button on the failed tile sends this.
    pub on_retry: Option<Message>,
    /// What the picture shows. The failed tile says it instead of the
    /// generic text; decorative when `None`.
    pub description: Option<String>,
}

impl<Message> Default for RemoteImageOptions<Message> {
    fn default() -> Self {
        Self {
            aspect_ratio: 16.0 / 9.0,
            fit: ImageFit::Cover,
            radius: None,
            on_retry: None,
            description: None,
        }
    }
}

/// The strings [`remote_image`] shows by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteImageLabels {
    /// The failed tile's text, when there is no description.
    pub failed: String,
    pub retry: String,
}

impl Default for RemoteImageLabels {
    fn default() -> Self {
        Self {
            failed: "Couldn't load the picture".to_string(),
            retry: "Retry".to_string(),
        }
    }
}

/// The image slot, with the default English [`RemoteImageLabels`]. `phase`
/// drives the loading skeleton (`primitives::skeleton_phase`).
pub fn remote_image<'a, Message: Clone + 'a>(
    state: &RemoteImageState,
    options: RemoteImageOptions<Message>,
    phase: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    remote_image_with_labels(state, options, phase, &RemoteImageLabels::default(), theme)
}

/// [`remote_image`] with the caller's translated [`RemoteImageLabels`].
pub fn remote_image_with_labels<'a, Message: Clone + 'a>(
    state: &RemoteImageState,
    options: RemoteImageOptions<Message>,
    phase: f32,
    labels: &RemoteImageLabels,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let radius = options
        .radius
        .unwrap_or_else(|| theme.radii_for(SurfaceLevel::Regular));
    let tile = theme.neutral_tile();
    let slot: Element<'a, Message> = match state {
        RemoteImageState::Loading => {
            skeleton_block(Length::Fill, Length::Fill, radius, phase, theme)
        }
        RemoteImageState::Loaded(handle) => {
            let picture = image(handle.clone())
                .width(Length::Fill)
                .height(Length::Fill)
                .content_fit(match options.fit {
                    ImageFit::Cover => ContentFit::Cover,
                    ImageFit::Contain => ContentFit::Contain,
                })
                .border_radius(radius);
            match options.fit {
                ImageFit::Cover => picture.into(),
                // The tile behind the bands a whole picture leaves.
                ImageFit::Contain => container(picture)
                    .style(move |_: &iced::Theme| tile_style(tile, radius))
                    .into(),
            }
        }
        RemoteImageState::Failed => {
            let ink = theme.text_secondary();
            let line = options
                .description
                .clone()
                .unwrap_or_else(|| labels.failed.clone());
            let mut content = column![
                icon_text(IconName::ImageBroken, theme.sizing().icon_large)
                    .style(theme.text_style(ink)),
                text(line)
                    .font(theme.fonts().text)
                    .size(theme.typography().caption)
                    .wrapping(Wrapping::WordOrGlyph)
                    .align_x(iced::alignment::Horizontal::Center)
                    .style(theme.text_style(ink)),
            ]
            .spacing(theme.spacing().xs)
            .align_x(iced::Alignment::Center);
            if let Some(on_retry) = options.on_retry.clone() {
                content = content.push(crate::primitives::button_sized(
                    labels.retry.clone(),
                    ButtonVariant::Secondary,
                    ButtonSize::Small,
                    on_retry,
                    theme,
                ));
            }
            container(content)
                .center(Length::Fill)
                .padding(theme.spacing().sm)
                .clip(true)
                .style(move |_: &iced::Theme| tile_style(tile, radius))
                .into()
        }
    };
    with_aspect(options.aspect_ratio, slot)
}

fn tile_style(fill: iced::Color, radius: f32) -> container::Style {
    container::Style {
        background: Some(Background::Color(fill)),
        border: Border {
            radius: radius.into(),
            ..Border::default()
        },
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::layout;
    use iced::advanced::widget::Tree;
    use iced::Size;

    /// The empty tile's ground is opaque in both modes, and the
    /// failed tile's words read on it.
    #[test]
    fn the_neutral_tile_is_opaque_and_its_words_read() {
        for dark in [true, false] {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            let tile = theme.neutral_tile();
            assert_eq!(tile.a, 1.0, "dark {dark}");
            for ink in [theme.text_primary(), theme.text_secondary()] {
                let ratio = crate::contrast::contrast_ratio(ink, tile);
                assert!(ratio >= 4.5, "{ratio} (dark {dark})");
            }
        }
    }

    fn size(state: RemoteImageState, on_retry: bool) -> Size {
        crate::fonts::load_vendored_for_tests();
        let theme = HyprnuxTheme::new(true);
        let options = RemoteImageOptions {
            aspect_ratio: 4.0 / 3.0,
            on_retry: on_retry.then_some(()),
            ..Default::default()
        };
        let mut element = remote_image(&state, options, 0.0, &theme);
        let mut tree = Tree::new(&element);
        let renderer = crate::internal::test_support::renderer();
        element
            .as_widget_mut()
            .layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, Size::new(240.0, 2000.0)),
            )
            .size()
    }

    /// The page never moves: every state is the ratio's size.
    #[test]
    fn every_state_keeps_the_ratio() {
        let handle = image::Handle::from_rgba(2, 1, vec![255; 8]);
        for (state, retry) in [
            (RemoteImageState::Loading, false),
            (RemoteImageState::Loaded(handle), false),
            (RemoteImageState::Failed, false),
            (RemoteImageState::Failed, true),
        ] {
            assert_eq!(
                size(state.clone(), retry),
                Size::new(240.0, 180.0),
                "{state:?}"
            );
        }
    }
}
