//! A strip of screenshots and a viewer that opens on one. Two
//! pieces, because the viewer covers the window and the strip lives in the
//! page:
//!
//! - [`gallery`] is the strip: `remote_image` thumbnails in a horizontal
//!   scroll, each a Tab stop that opens the viewer on it;
//! - [`gallery_viewer`] is the viewer, `Some` while one is open: the app
//!   hands it to `modal_overlay_maybe(page, viewer, Some(on_close), ..)`,
//!   so the page keeps its scroll and Tab stays inside the viewer.
//!
//! ```ignore
//! let strip = components::gallery(&items, options, Message::OpenShot, phase, &theme);
//! let viewer = components::gallery_viewer(&items, state, Message::StepShot, Message::CloseShot, phase, &theme);
//! components::modal_overlay_maybe(page_with(strip), viewer, Some(Message::CloseShot), &theme)
//! ```
//!
//! In the viewer Left and Right step, Escape closes; the first and last
//! picture disable their arrow. Nothing advances by itself and nothing
//! slides, so reduce motion changes nothing here. To give focus back to
//! the thumbnail that opened the viewer, hand
//! `focus_into_view(gallery_thumbnail_id(prefix, index), &theme)` back
//! from `update()`: it also scrolls the strip to it. When `items` changes,
//! keep the state with [`GalleryState::clamped`].

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Shell};
use iced::keyboard::{self, key};
use iced::widget::{button, container, row, text, Space};
use iced::{Element, Event, Length, Rectangle, Size, Vector};

use crate::components::focus::Focusable;
use crate::components::remote_image::{
    remote_image, ImageFit, RemoteImageOptions, RemoteImageState,
};
use crate::icons::IconName;
use crate::internal::fill_between::fill_between;
use crate::primitives::{icon_button, icon_button_disabled};
use crate::theme::{HyprnuxTheme, SurfaceLevel};

/// One picture of the gallery.
#[derive(Debug, Clone, PartialEq)]
pub struct GalleryItem {
    pub image: RemoteImageState,
    /// What it shows: the viewer's caption, and the failed tile's text.
    pub description: Option<String>,
}

/// Which picture the viewer shows, if it is open. Owned by the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GalleryState {
    pub open: Option<usize>,
}

/// A step of the viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GalleryStep {
    Previous,
    Next,
}

impl GalleryState {
    /// The state after `step`, held at the first and last picture of
    /// `count`.
    pub fn stepped(self, step: GalleryStep, count: usize) -> Self {
        let open = self.open.map(|index| match step {
            GalleryStep::Previous => index.saturating_sub(1),
            GalleryStep::Next => (index + 1).min(count.saturating_sub(1)),
        });
        Self { open }
    }

    /// The state for a list now `count` long: closed if the open picture
    /// is gone. Apply it whenever `items` changes, or a viewer closed by a
    /// shorter list opens again by itself when the list grows back.
    pub fn clamped(self, count: usize) -> Self {
        Self {
            open: self.open.filter(|&index| index < count),
        }
    }
}

/// [`gallery`]'s options, built with `..Default::default()`.
#[derive(Debug, Clone, PartialEq)]
pub struct GalleryOptions {
    /// Prefix of the thumbnails' widget ids, unique per gallery on screen:
    /// see [`gallery_thumbnail_id`].
    pub id: String,
    /// A thumbnail's width; its height follows `aspect_ratio`.
    pub thumbnail_width: f32,
    /// Width over height of the thumbnails. Default 16:9. The viewer's
    /// stage is always 16:9 and fits each picture whole inside it, so the
    /// dialog keeps its size from one picture to the next.
    pub aspect_ratio: f32,
}

impl Default for GalleryOptions {
    fn default() -> Self {
        Self {
            id: "gallery".to_string(),
            thumbnail_width: 240.0,
            aspect_ratio: 16.0 / 9.0,
        }
    }
}

/// The strings the viewer shows by itself. `position` is the counter, with
/// `{current}` and `{total}` replaced ("3 of 8").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GalleryLabels {
    pub previous: String,
    pub next: String,
    pub close: String,
    pub position: String,
}

impl Default for GalleryLabels {
    fn default() -> Self {
        Self {
            previous: "Previous".to_string(),
            next: "Next".to_string(),
            close: "Close".to_string(),
            position: "{current} of {total}".to_string(),
        }
    }
}

impl GalleryLabels {
    fn position(&self, current: usize, total: usize) -> String {
        self.position
            .replace("{current}", &current.to_string())
            .replace("{total}", &total.to_string())
    }
}

/// The widget id of the `index`-th thumbnail of the gallery whose
/// [`GalleryOptions::id`] is `prefix`: focus it when the viewer closes.
pub fn gallery_thumbnail_id(prefix: &str, index: usize) -> iced::widget::Id {
    iced::widget::Id::from(format!("{prefix}-thumbnail-{index}"))
}

/// The strip. `phase` drives the loading thumbnails' skeleton.
pub fn gallery<'a, Message: Clone + 'a>(
    items: &[GalleryItem],
    options: GalleryOptions,
    on_open: impl Fn(usize) -> Message,
    phase: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let radius = theme.radii_for(SurfaceLevel::Regular);
    let thumbnails = items.iter().enumerate().map(|(index, item)| {
        let picture = remote_image(
            &item.image,
            RemoteImageOptions {
                aspect_ratio: options.aspect_ratio,
                fit: ImageFit::Cover,
                description: item.description.clone(),
                ..Default::default()
            },
            phase,
            theme,
        );
        let message = on_open(index);
        let press = button(container(picture).width(options.thumbnail_width))
            .padding(0)
            .style(|_: &iced::Theme, _| button::Style::default())
            .on_press(message.clone());
        Focusable::new(press, radius, theme)
            .on_activate(message)
            .id(gallery_thumbnail_id(&options.id, index))
            .into()
    });
    let strip = row(thumbnails).spacing(theme.spacing().sm);
    // Room under the thumbnails for the horizontal scrollbar.
    crate::components::scrollbar::themed_scrollable_horizontal(
        container(strip).padding(iced::Padding {
            bottom: theme.spacing().sm,
            ..iced::Padding::ZERO
        }),
        theme,
    )
}

/// The viewer while one picture is open, with the default English
/// [`GalleryLabels`]; `None` while closed. See the module doc.
pub fn gallery_viewer<'a, Message: Clone + 'a>(
    items: &[GalleryItem],
    state: GalleryState,
    on_step: impl Fn(GalleryStep) -> Message,
    on_close: Message,
    phase: f32,
    theme: &HyprnuxTheme,
) -> Option<Element<'a, Message>> {
    gallery_viewer_with_labels(
        items,
        state,
        on_step,
        on_close,
        phase,
        &GalleryLabels::default(),
        theme,
    )
}

/// [`gallery_viewer`] with the caller's translated [`GalleryLabels`].
pub fn gallery_viewer_with_labels<'a, Message: Clone + 'a>(
    items: &[GalleryItem],
    state: GalleryState,
    on_step: impl Fn(GalleryStep) -> Message,
    on_close: Message,
    phase: f32,
    labels: &GalleryLabels,
    theme: &HyprnuxTheme,
) -> Option<Element<'a, Message>> {
    let index = state.open?;
    let item = items.get(index)?;
    let previous = (index > 0).then(|| on_step(GalleryStep::Previous));
    let next = (index + 1 < items.len()).then(|| on_step(GalleryStep::Next));
    let arrow = |name: IconName, message: Option<Message>, tip: &str| -> Element<'a, Message> {
        let control = match message {
            Some(message) => icon_button(name, message, theme),
            None => icon_button_disabled(name, theme),
        };
        crate::components::tooltip::tooltip(
            control,
            tip.to_string(),
            crate::components::tooltip::TooltipPosition::Top,
            theme,
        )
    };
    let counter = text(labels.position(index + 1, items.len()))
        .font(theme.fonts().text)
        .size(theme.typography().caption)
        .style(theme.text_style(theme.text_secondary()));
    let top = row![
        counter,
        Space::new().width(Length::Fill),
        arrow(IconName::X, Some(on_close.clone()), &labels.close),
    ]
    .align_y(iced::Alignment::Center);
    let picture = remote_image(
        &item.image,
        RemoteImageOptions {
            aspect_ratio: 16.0 / 9.0,
            fit: ImageFit::Contain,
            description: item.description.clone(),
            ..Default::default()
        },
        phase,
        theme,
    );
    let middle = row![
        arrow(IconName::CaretLeft, previous.clone(), &labels.previous),
        container(picture).center_x(Length::Fill),
        arrow(IconName::CaretRight, next.clone(), &labels.next),
    ]
    .spacing(theme.spacing().sm)
    .align_y(iced::Alignment::Center);
    let caption = item.description.as_ref().map(|description| {
        text(description.clone())
            .font(theme.fonts().text)
            .size(theme.typography().body)
            .style(theme.text_style(theme.text_primary()))
            .into()
    });
    // On a short window the picture shrinks, never the caption, and the
    // dialog keeps a margin to the window's edges.
    let body = fill_between(
        top,
        middle,
        caption,
        theme.spacing().sm,
        2.0 * theme.spacing().xl,
    );
    let panel =
        crate::components::feedback::dialog_panel(body, theme.sizing().reading_width, theme);
    Some(Element::new(ViewerKeys {
        content: panel,
        previous,
        next,
        close: on_close,
    }))
}

/// The viewer, with Left, Right and Escape: steps where there is a
/// picture, closing on Escape.
struct ViewerKeys<'a, Message> {
    content: Element<'a, Message>,
    previous: Option<Message>,
    next: Option<Message>,
    close: Message,
}

impl<Message: Clone> ViewerKeys<'_, Message> {
    fn message_for(&self, key: &keyboard::Key) -> Option<Message> {
        match key {
            keyboard::Key::Named(key::Named::ArrowLeft) => self.previous.clone(),
            keyboard::Key::Named(key::Named::ArrowRight) => self.next.clone(),
            keyboard::Key::Named(key::Named::Escape) => Some(self.close.clone()),
            _ => None,
        }
    }
}

impl<Message: Clone> Widget<Message, iced::Theme, iced::Renderer> for ViewerKeys<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        if shell.is_event_captured() {
            return;
        }
        if let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event {
            if modifiers.is_empty() {
                if let Some(message) = self.message_for(key) {
                    shell.publish(message);
                    shell.capture_event();
                }
            }
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_stops_at_either_end() {
        let open = |index| GalleryState { open: Some(index) };
        assert_eq!(open(0).stepped(GalleryStep::Previous, 3), open(0));
        assert_eq!(open(1).stepped(GalleryStep::Next, 3), open(2));
        assert_eq!(open(2).stepped(GalleryStep::Next, 3), open(2));
        assert_eq!(
            GalleryState::default().stepped(GalleryStep::Next, 3),
            GalleryState::default()
        );
    }

    /// A list that shrinks under the open picture closes the viewer, so it
    /// does not open again by itself when the list grows back.
    #[test]
    fn a_shorter_list_closes_the_viewer_for_good() {
        let open = GalleryState { open: Some(4) };
        assert_eq!(open.clamped(5), open);
        let closed = open.clamped(2);
        assert_eq!(closed, GalleryState::default());
        assert_eq!(closed.clamped(6), GalleryState::default());
    }

    /// On a short window the picture shrinks and the caption under
    /// it stays inside the window. The viewer in a 1100 x 700 window: the
    /// dialog fits with its margin, and every row in it too.
    #[test]
    fn the_viewer_fits_a_short_window() {
        crate::fonts::load_vendored_for_tests();
        let renderer = crate::internal::test_support::renderer();
        for dark in [true, false] {
            let theme = HyprnuxTheme::new(dark);
            let items = vec![GalleryItem {
                image: RemoteImageState::Loading,
                description: Some("The main window".into()),
            }];
            let mut viewer: Element<'_, ()> = gallery_viewer(
                &items,
                GalleryState { open: Some(0) },
                |_| (),
                (),
                0.0,
                &theme,
            )
            .expect("open");
            let mut tree = Tree::new(&viewer);
            let window = Size::new(1100.0, 700.0);
            let node = viewer.as_widget_mut().layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, window),
            );
            assert!(
                node.size().height <= window.height - 2.0 * theme.spacing().xl + 0.5,
                "dialog {:?} in {window:?}",
                node.size()
            );
            fn deepest_bottom(node: &layout::Node, origin: f32) -> f32 {
                let top = origin + node.bounds().y;
                node.children()
                    .iter()
                    .map(|child| deepest_bottom(child, top))
                    .fold(top + node.bounds().height, f32::max)
            }
            assert!(deepest_bottom(&node, 0.0) <= node.size().height + 0.5);
        }
    }

    #[test]
    fn the_counter_fills_its_template() {
        let labels = GalleryLabels {
            position: "Image {current} sur {total}".into(),
            ..Default::default()
        };
        assert_eq!(labels.position(3, 8), "Image 3 sur 8");
    }

    #[derive(Debug, Clone, PartialEq)]
    enum Msg {
        Step(GalleryStep),
        Close,
    }

    /// The viewer: Left and Right step where there is a picture, Escape
    /// closes, and the viewer is `None` while closed.
    #[test]
    fn the_viewer_keys_step_and_close() {
        use key::Named::{ArrowLeft, ArrowRight, Escape};
        let theme = HyprnuxTheme::new(true);
        let items: Vec<GalleryItem> = (0..3)
            .map(|_| GalleryItem {
                image: RemoteImageState::Loading,
                description: None,
            })
            .collect();
        assert!(gallery_viewer(
            &items,
            GalleryState::default(),
            Msg::Step,
            Msg::Close,
            0.0,
            &theme
        )
        .is_none());
        let at = |index| {
            let viewer = gallery_viewer(
                &items,
                GalleryState { open: Some(index) },
                Msg::Step,
                Msg::Close,
                0.0,
                &theme,
            )
            .expect("open");
            let mut ui = iced_test::simulator(viewer);
            ui.tap_key(ArrowLeft);
            ui.tap_key(ArrowRight);
            ui.tap_key(Escape);
            ui.into_messages().collect::<Vec<_>>()
        };
        assert_eq!(at(0), [Msg::Step(GalleryStep::Next), Msg::Close]);
        assert_eq!(
            at(1),
            [
                Msg::Step(GalleryStep::Previous),
                Msg::Step(GalleryStep::Next),
                Msg::Close
            ]
        );
        assert_eq!(at(2), [Msg::Step(GalleryStep::Previous), Msg::Close]);
    }
}
