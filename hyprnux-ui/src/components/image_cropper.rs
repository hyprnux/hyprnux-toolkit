//! Image cropper: pick the square part of a photo an avatar shows,
//! through a round mask. The caller owns the state ([`ImageCrop`]: the
//! source's size, the zoom, where the crop is centered) and reads the
//! result from [`ImageCrop::region`], a square in source pixels; saving it
//! (scaling, format, metadata) is the caller's job.
//!
//! [`image_cropper`] draws the photo with the crop's circle cut out of the
//! theme's `scrim`, which dims the rest, and a zoom slider under it. The photo is dragged to pan, the
//! wheel zooms around the pointer, and while it's focused the arrow keys
//! move the photo and `+`/`-` zoom. Every input becomes a [`CropEvent`]
//! that the caller hands to [`ImageCrop::update`], which keeps the crop
//! inside the photo.
//!
//! The circle is iced's image shader clipping the photo to a rounded
//! rectangle whose radius is half its side, so its edge is antialiased
//! like any rounded corner (no canvas mesh, no MSAA).

use std::rc::Rc;

use iced::advanced::image::{self as advanced_image, FilterMethod};
use iced::advanced::widget::{tree, Tree, Widget};
use iced::advanced::{layout, mouse, renderer, Clipboard, Layout, Shell};
use iced::keyboard::key::{self, Key};
use iced::widget::image::Handle;
use iced::widget::{column, row};
use iced::{
    touch, Border, Color, Element, Event, Length, Point, Radians, Rectangle, Size, Theme, Vector,
};

use crate::components::focus::Focusable;
use crate::icons::{icon_text, IconName};
use crate::primitives::{slider, slider_disabled};
use crate::theme::HyprnuxTheme;

/// The most a crop zooms in: the crop's side is the photo's short side
/// divided by this.
const MAX_ZOOM: f32 = 8.0;

/// The smallest crop side, in source pixels: a small photo zooms in less
/// than [`MAX_ZOOM`], so the crop never shrinks to a few pixels.
const MIN_CROP_SIDE: f32 = 64.0;

/// The gap between the viewport's edge and the circle, as a fraction of
/// the viewport's side: the photo around the crop shows there, dimmed.
const CIRCLE_INSET: f32 = 0.08;

/// How far one arrow key moves the photo, as a fraction of the circle.
const KEY_NUDGE: f32 = 0.05;

/// How much one `+`/`-` press zooms.
const KEY_ZOOM: f32 = 1.25;

/// How much one wheel notch zooms.
const WHEEL_ZOOM: f32 = 1.1;

/// Pixels of touchpad scrolling that count as one wheel notch.
const PIXELS_PER_NOTCH: f32 = 40.0;

/// The zoom slider's step.
const ZOOM_STEP: f64 = 0.01;

const OUTLINE_WIDTH: f32 = 1.5;

/// A crop of a photo: which square of it an avatar shows. Starts centered
/// at zoom 1 (the crop's side is the photo's short side); every change
/// goes through [`update`](Self::update), which keeps the crop inside the
/// photo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImageCrop {
    width: u32,
    height: u32,
    zoom: f32,
    /// The crop's center, in source pixels.
    center: Point,
}

impl ImageCrop {
    /// A centered crop of a `width` × `height` photo, in pixels (the
    /// photo as displayed: apply its EXIF orientation before measuring).
    /// A zero size counts as 1.
    pub fn new(width: u32, height: u32) -> Self {
        let (width, height) = (width.max(1), height.max(1));
        Self {
            width,
            height,
            zoom: 1.0,
            center: Point::new(width as f32 / 2.0, height as f32 / 2.0),
        }
    }

    /// The photo's size, in pixels.
    pub fn source_size(&self) -> Size<u32> {
        Size::new(self.width, self.height)
    }

    /// The zoom, from `1.0` (the crop's side is the photo's short side) to
    /// [`max_zoom`](Self::max_zoom).
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// The most this photo zooms in: [`MAX_ZOOM`], less for a photo whose
    /// short side is under `MAX_ZOOM` × [`MIN_CROP_SIDE`] (`1.0`, no zoom,
    /// for one at or under `MIN_CROP_SIDE`).
    pub fn max_zoom(&self) -> f32 {
        (self.short_side() / MIN_CROP_SIDE).clamp(1.0, MAX_ZOOM)
    }

    /// The crop, in source pixels: a square, always inside the photo.
    pub fn region(&self) -> Rectangle<u32> {
        let side = (self.crop_side().round() as u32).clamp(1, self.width.min(self.height));
        let origin = |center: f32, extent: u32| {
            ((center - side as f32 / 2.0).round().max(0.0) as u32).min(extent - side)
        };
        Rectangle {
            x: origin(self.center.x, self.width),
            y: origin(self.center.y, self.height),
            width: side,
            height: side,
        }
    }

    /// Applies one input from [`image_cropper`], then brings the crop back
    /// inside the photo and the zoom into `1.0..=max_zoom`.
    pub fn update(&mut self, event: CropEvent) {
        match event {
            CropEvent::Center(center) => self.center = center,
            CropEvent::Nudge(by) => self.center -= by * self.crop_side(),
            CropEvent::Zoom(zoom) => self.zoom = zoom,
            CropEvent::ZoomBy { factor, anchor } => {
                if factor.is_finite() && factor > 0.0 {
                    let pinned = self.center + anchor * self.crop_side();
                    self.zoom = self.clamped_zoom(self.zoom * factor);
                    self.center = pinned - anchor * self.crop_side();
                }
            }
        }
        self.clamp();
    }

    fn short_side(&self) -> f32 {
        self.width.min(self.height) as f32
    }

    /// The crop's side, in source pixels.
    fn crop_side(&self) -> f32 {
        self.short_side() / self.zoom
    }

    fn clamped_zoom(&self, zoom: f32) -> f32 {
        if zoom.is_finite() {
            zoom.clamp(1.0, self.max_zoom())
        } else {
            1.0
        }
    }

    fn clamp(&mut self) {
        self.zoom = self.clamped_zoom(self.zoom);
        let half = self.crop_side() / 2.0;
        self.center = Point::new(
            clamp_axis(self.center.x, half, self.width as f32),
            clamp_axis(self.center.y, half, self.height as f32),
        );
    }
}

/// `value` within `half..=extent - half` (the middle when that range is
/// empty or `value` isn't a number).
fn clamp_axis(value: f32, half: f32, extent: f32) -> f32 {
    if !value.is_finite() || half * 2.0 >= extent {
        return extent / 2.0;
    }
    value.clamp(half, extent - half)
}

/// One input from [`image_cropper`], for [`ImageCrop::update`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CropEvent {
    /// A drag: the crop's new center, in source pixels.
    Center(Point),
    /// An arrow key: the photo moves by this fraction of the circle (it
    /// follows the arrow, as it follows a drag).
    Nudge(Vector),
    /// The slider: a new zoom.
    Zoom(f32),
    /// The wheel or `+`/`-`: the zoom times `factor`, keeping the photo
    /// still at `anchor`, the offset from the circle's center as a
    /// fraction of its diameter (`Vector::ZERO` zooms around the center).
    ZoomBy { factor: f32, anchor: Vector },
}

/// A photo cropper, `side` px square with a zoom slider under it: the
/// crop's circle shows `crop` of `photo` (the handle of the photo
/// [`ImageCrop::new`] measured), the rest of the photo dimmed around it.
/// Every drag, wheel turn, key and slider move publishes
/// `on_event(event)`; pass it to [`ImageCrop::update`] and read the
/// result from [`ImageCrop::region`].
///
/// One Tab stop: the photo. While it's focused, the arrow keys move the
/// photo and `+`/`-` zoom; the slider is its own Tab stop. A photo too
/// small to zoom ([`ImageCrop::max_zoom`] is `1.0`) shows a disabled
/// slider and can still be moved.
pub fn image_cropper<'a, Message: Clone + 'a>(
    photo: &Handle,
    crop: &ImageCrop,
    side: f32,
    on_event: impl Fn(CropEvent) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let on_event: Rc<dyn Fn(CropEvent) -> Message + 'a> = Rc::new(on_event);
    let radius = theme.radii().large;

    let viewport = CropViewport {
        photo: photo.clone(),
        crop: *crop,
        side,
        radius,
        well: theme.colors().hover_overlay,
        scrim: theme.colors().scrim,
        on_event: on_event.clone(),
    };
    let on_key = on_event.clone();
    let viewport = Focusable::new(viewport, radius, theme)
        .on_key(move |key| key_event(key).map(|event| on_key(event)));

    let max_zoom = f64::from(crop.max_zoom());
    let zoom = f64::from(crop.zoom());
    let zoom_slider = if max_zoom > 1.0 {
        let on_zoom = on_event.clone();
        slider(
            1.0,
            max_zoom,
            zoom,
            ZOOM_STEP,
            move |value| on_zoom(CropEvent::Zoom(value as f32)),
            theme,
        )
    } else {
        slider_disabled(1.0, max_zoom, zoom, theme)
    };
    let zoom_icon = |icon| {
        icon_text(icon, theme.sizing().icon_small)
            .style(theme.text_style(theme.colors().text_secondary))
    };

    column![
        viewport,
        row![
            zoom_icon(IconName::MagnifyingGlassMinus),
            zoom_slider,
            zoom_icon(IconName::MagnifyingGlassPlus),
        ]
        .spacing(theme.spacing().xs)
        .align_y(iced::Alignment::Center),
    ]
    .spacing(theme.spacing().sm)
    .width(side)
    .into()
}

/// What a key does to a focused cropper, if anything.
fn key_event(key: &Key) -> Option<CropEvent> {
    let nudge = |x, y| Some(CropEvent::Nudge(Vector::new(x, y)));
    let zoom_by = |factor| {
        Some(CropEvent::ZoomBy {
            factor,
            anchor: Vector::ZERO,
        })
    };
    match key.as_ref() {
        Key::Named(key::Named::ArrowLeft) => nudge(-KEY_NUDGE, 0.0),
        Key::Named(key::Named::ArrowRight) => nudge(KEY_NUDGE, 0.0),
        Key::Named(key::Named::ArrowUp) => nudge(0.0, -KEY_NUDGE),
        Key::Named(key::Named::ArrowDown) => nudge(0.0, KEY_NUDGE),
        Key::Character("+" | "=") => zoom_by(KEY_ZOOM),
        Key::Character("-" | "_") => zoom_by(1.0 / KEY_ZOOM),
        _ => None,
    }
}

/// The circle inside a viewport.
fn circle_bounds(viewport: Rectangle) -> Rectangle {
    let inset = viewport.width * CIRCLE_INSET;
    Rectangle {
        x: viewport.x + inset,
        y: viewport.y + inset,
        width: viewport.width - inset * 2.0,
        height: viewport.height - inset * 2.0,
    }
}

/// Screen pixels per source pixel, for a crop filling `circle`.
fn screen_scale(crop: &ImageCrop, circle: Rectangle) -> f32 {
    circle.width / crop.crop_side()
}

/// Where the whole photo lands on screen, for a crop filling `circle`.
fn photo_bounds(crop: &ImageCrop, circle: Rectangle) -> Rectangle {
    let scale = screen_scale(crop, circle);
    let center = circle.center();
    Rectangle {
        x: center.x - crop.center.x * scale,
        y: center.y - crop.center.y * scale,
        width: crop.width as f32 * scale,
        height: crop.height as f32 * scale,
    }
}

/// The photo and its circle: the widget [`image_cropper`] wraps in a
/// [`Focusable`]. Pointer input only; the keys come through the wrapper.
struct CropViewport<'a, Message> {
    photo: Handle,
    crop: ImageCrop,
    side: f32,
    radius: f32,
    /// Behind the photo, where a zoomed-out photo leaves the viewport bare.
    well: Color,
    /// Over the photo outside the circle.
    scrim: Color,
    on_event: Rc<dyn Fn(CropEvent) -> Message + 'a>,
}

/// A drag in progress: where it started, and the crop and scale then, so
/// every move maps to an absolute center (moves that arrive before the
/// next view can't add up wrong). Positions are the events' own, in window
/// coordinates: inside a scrollable, the `cursor` a widget gets is shifted
/// by the scroll offset but a `CursorMoved`'s position isn't, so the press
/// is taken from the last move, never from the cursor.
#[derive(Debug, Clone, Copy)]
struct Drag {
    press: Point,
    center: Point,
    scale: f32,
    /// The zoom the drag is anchored at: a zoom from the keys or the
    /// slider mid-drag re-anchors it, so the photo doesn't jump.
    zoom: f32,
    /// The finger dragging, for a touch drag: other fingers are ignored.
    finger: Option<touch::Finger>,
}

impl Drag {
    fn start(press: Point, crop: &ImageCrop, scale: f32, finger: Option<touch::Finger>) -> Self {
        Self {
            press,
            center: crop.center,
            scale,
            zoom: crop.zoom,
            finger,
        }
    }
}

impl Drag {
    /// The crop's center with the pointer at `position`.
    fn target(&self, position: Point) -> Point {
        self.center - (position - self.press) * (1.0 / self.scale)
    }
}

/// Re-anchors `drag` at the pointer's `previous` position (or `position`)
/// when the zoom changed since it was anchored (a key or the slider moved
/// it mid-drag), so the photo carries on from where it is now.
fn drag_to(
    drag: &mut Drag,
    position: Point,
    previous: Option<Point>,
    crop: &ImageCrop,
    scale: f32,
) {
    if drag.zoom != crop.zoom {
        *drag = Drag::start(previous.unwrap_or(position), crop, scale, drag.finger);
    }
}

#[derive(Debug, Default)]
struct ViewportState {
    drag: Option<Drag>,
    /// The pointer's last position, from `CursorMoved`, in window
    /// coordinates (see [`Drag`]).
    pointer: Option<Point>,
}

impl<Message> CropViewport<'_, Message> {
    fn image(&self, border_radius: f32) -> advanced_image::Image<Handle> {
        advanced_image::Image {
            handle: self.photo.clone(),
            filter_method: FilterMethod::Linear,
            rotation: Radians(0.0),
            border_radius: border_radius.into(),
            opacity: 1.0,
            snap: true,
        }
    }
}

impl<Message> Widget<Message, Theme, iced::Renderer> for CropViewport<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<ViewportState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(ViewportState::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.side), Length::Fixed(self.side))
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, self.side, self.side)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<ViewportState>();
        let bounds = layout.bounds();

        let scale = screen_scale(&self.crop, circle_bounds(bounds));

        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if cursor.is_over(bounds) {
                    if let Some(press) = state.pointer {
                        state.drag = Some(Drag::start(press, &self.crop, scale, None));
                    }
                    shell.capture_event();
                }
            }
            Event::Touch(touch::Event::FingerPressed { id, position }) => {
                if state.drag.is_none() && cursor.is_over(bounds) {
                    state.drag = Some(Drag::start(*position, &self.crop, scale, Some(*id)));
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                let previous = state.pointer.replace(*position);
                if let Some(drag) = state.drag.as_mut().filter(|drag| drag.finger.is_none()) {
                    drag_to(drag, *position, previous, &self.crop, scale);
                    shell.publish((self.on_event)(CropEvent::Center(drag.target(*position))));
                    shell.capture_event();
                }
            }
            Event::Touch(touch::Event::FingerMoved { id, position }) => {
                if let Some(drag) = state.drag.as_mut().filter(|drag| drag.finger == Some(*id)) {
                    drag_to(drag, *position, None, &self.crop, scale);
                    shell.publish((self.on_event)(CropEvent::Center(drag.target(*position))));
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if state.drag.take_if(|drag| drag.finger.is_none()).is_some() {
                    shell.capture_event();
                }
            }
            Event::Touch(
                touch::Event::FingerLifted { id, .. } | touch::Event::FingerLost { id, .. },
            ) => {
                if state
                    .drag
                    .take_if(|drag| drag.finger == Some(*id))
                    .is_some()
                {
                    shell.capture_event();
                }
            }
            // Not while dragging: the drag's anchor would go stale.
            Event::Mouse(mouse::Event::WheelScrolled { delta }) if state.drag.is_none() => {
                if let Some(position) = cursor.position_over(bounds) {
                    let notches = match delta {
                        mouse::ScrollDelta::Lines { y, .. } => *y,
                        mouse::ScrollDelta::Pixels { y, .. } => *y / PIXELS_PER_NOTCH,
                    };
                    if notches != 0.0 {
                        let circle = circle_bounds(bounds);
                        let anchor = (position - circle.center()) * (1.0 / circle.width);
                        shell.publish((self.on_event)(CropEvent::ZoomBy {
                            factor: WHEEL_ZOOM.powf(notches),
                            anchor,
                        }));
                        shell.capture_event();
                    }
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if tree.state.downcast_ref::<ViewportState>().drag.is_some() {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use advanced_image::Renderer as _;
        use renderer::Renderer as _;

        let bounds = layout.bounds();
        // A layer doesn't inherit its parent's clip: clip each to what's
        // visible, or a cropper half scrolled out of a scrollable would
        // paint over what's outside it.
        let Some(visible) = bounds.intersection(viewport) else {
            return;
        };
        let circle = circle_bounds(bounds);
        let photo = photo_bounds(&self.crop, circle);
        let rounded = |radius: f32| Border {
            radius: radius.into(),
            ..Border::default()
        };

        // One layer per step: inside a layer iced draws every quad before
        // every image, so the scrim and the outline each need their own to
        // land on top of the photo drawn before them.
        renderer.with_layer(visible, |renderer| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    border: rounded(self.radius),
                    ..renderer::Quad::default()
                },
                self.well,
            );
            renderer.draw_image(self.image(self.radius), photo, bounds);
        });
        renderer.with_layer(visible, |renderer| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    border: rounded(self.radius),
                    ..renderer::Quad::default()
                },
                self.scrim,
            );
        });
        renderer.with_layer(visible, |renderer| {
            renderer.draw_image(self.image(circle.width / 2.0), photo, circle);
        });
        renderer.with_layer(visible, |renderer| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: circle,
                    border: Border {
                        color: crate::tokens::image_cropper::OUTLINE,
                        width: OUTLINE_WIDTH,
                        radius: (circle.width / 2.0).into(),
                    },
                    ..renderer::Quad::default()
                },
                Color::TRANSPARENT,
            );
        });
    }
}

impl<'a, Message: 'a> From<CropViewport<'a, Message>> for Element<'a, Message> {
    fn from(viewport: CropViewport<'a, Message>) -> Self {
        Element::new(viewport)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn region(x: u32, y: u32, side: u32) -> Rectangle<u32> {
        Rectangle {
            x,
            y,
            width: side,
            height: side,
        }
    }

    #[test]
    fn a_new_crop_is_the_centered_short_side_square() {
        assert_eq!(ImageCrop::new(400, 300).region(), region(50, 0, 300));
        assert_eq!(ImageCrop::new(300, 400).region(), region(0, 50, 300));
        assert_eq!(ImageCrop::new(256, 256).region(), region(0, 0, 256));
    }

    #[test]
    fn zooming_shrinks_the_crop_around_its_center() {
        let mut crop = ImageCrop::new(400, 300);
        crop.update(CropEvent::Zoom(2.0));
        assert_eq!(crop.region(), region(125, 75, 150));
    }

    #[test]
    fn the_zoom_stays_between_one_and_the_photos_max() {
        let mut crop = ImageCrop::new(4000, 3000);
        assert_eq!(crop.max_zoom(), MAX_ZOOM);
        crop.update(CropEvent::Zoom(50.0));
        assert_eq!(crop.zoom(), MAX_ZOOM);
        crop.update(CropEvent::Zoom(0.1));
        assert_eq!(crop.zoom(), 1.0);
        crop.update(CropEvent::Zoom(f32::NAN));
        assert_eq!(crop.zoom(), 1.0);

        // A 128px short side stops at a 64px crop; a 64px one can't zoom.
        assert_eq!(ImageCrop::new(192, 128).max_zoom(), 2.0);
        assert_eq!(ImageCrop::new(64, 64).max_zoom(), 1.0);
    }

    #[test]
    fn the_crop_never_leaves_the_photo() {
        let mut crop = ImageCrop::new(400, 300);
        crop.update(CropEvent::Zoom(2.0));
        crop.update(CropEvent::Center(Point::new(-500.0, 9000.0)));
        assert_eq!(crop.region(), region(0, 150, 150));
        crop.update(CropEvent::Center(Point::new(f32::NAN, f32::INFINITY)));
        assert_eq!(crop.region(), region(125, 75, 150));
        // Zooming out from a corner pulls the crop back inside.
        crop.update(CropEvent::Center(Point::new(400.0, 300.0)));
        crop.update(CropEvent::Zoom(1.0));
        assert_eq!(crop.region(), region(100, 0, 300));
    }

    #[test]
    fn a_nudge_moves_the_photo_so_the_crop_goes_the_other_way() {
        let mut crop = ImageCrop::new(400, 300);
        crop.update(CropEvent::Zoom(2.0));
        // The crop is 150px: a 0.1 nudge right moves the photo 15px right,
        // so the crop's origin goes 15px left.
        crop.update(CropEvent::Nudge(Vector::new(0.1, 0.0)));
        assert_eq!(crop.region(), region(110, 75, 150));
    }

    #[test]
    fn zooming_at_an_anchor_keeps_that_point_of_the_photo_still() {
        let mut crop = ImageCrop::new(4000, 3000);
        crop.update(CropEvent::Zoom(2.0));
        let anchor = Vector::new(0.25, -0.25);
        let pinned_before = crop.center + anchor * crop.crop_side();
        crop.update(CropEvent::ZoomBy {
            factor: 1.5,
            anchor,
        });
        let pinned_after = crop.center + anchor * crop.crop_side();
        assert_eq!(crop.zoom(), 3.0);
        assert!((pinned_after.x - pinned_before.x).abs() < 1e-3);
        assert!((pinned_after.y - pinned_before.y).abs() < 1e-3);

        // A bad factor changes nothing.
        let before = crop;
        crop.update(CropEvent::ZoomBy {
            factor: 0.0,
            anchor,
        });
        assert_eq!(crop, before);
    }

    #[test]
    fn a_tiny_photo_crops_to_itself() {
        let crop = ImageCrop::new(0, 0);
        assert_eq!(crop.source_size(), Size::new(1, 1));
        assert_eq!(crop.region(), region(0, 0, 1));
    }

    #[test]
    fn keys_nudge_and_zoom() {
        let key = |named| Key::Named(named);
        assert_eq!(
            key_event(&key(key::Named::ArrowRight)),
            Some(CropEvent::Nudge(Vector::new(KEY_NUDGE, 0.0)))
        );
        assert_eq!(
            key_event(&key(key::Named::ArrowUp)),
            Some(CropEvent::Nudge(Vector::new(0.0, -KEY_NUDGE)))
        );
        assert_eq!(
            key_event(&Key::Character("+".into())),
            Some(CropEvent::ZoomBy {
                factor: KEY_ZOOM,
                anchor: Vector::ZERO
            })
        );
        assert_eq!(
            key_event(&Key::Character("-".into())),
            Some(CropEvent::ZoomBy {
                factor: 1.0 / KEY_ZOOM,
                anchor: Vector::ZERO
            })
        );
        assert_eq!(key_event(&key(key::Named::Enter)), None);
    }

    #[test]
    fn a_drag_follows_the_pointer_and_reanchors_after_a_zoom() {
        let mut crop = ImageCrop::new(4000, 3000);
        crop.update(CropEvent::Zoom(2.0));
        let mut drag = Drag::start(Point::new(100.0, 100.0), &crop, 0.5, None);
        // 10px right at half scale: the photo follows, the crop goes 20px left.
        assert_eq!(
            drag.target(Point::new(110.0, 100.0)),
            Point::new(1980.0, 1500.0)
        );

        // A key zoom mid-drag: the next move carries on from the pointer's
        // previous position at the new scale, no jump.
        crop.update(CropEvent::Center(Point::new(1980.0, 1500.0)));
        crop.update(CropEvent::Zoom(4.0));
        drag_to(
            &mut drag,
            Point::new(111.0, 100.0),
            Some(Point::new(110.0, 100.0)),
            &crop,
            1.0,
        );
        assert_eq!(drag.target(Point::new(110.0, 100.0)), crop.center);
        assert_eq!(
            drag.target(Point::new(111.0, 100.0)),
            Point::new(1979.0, 1500.0)
        );
    }

    #[test]
    fn the_photo_fills_the_circle_with_the_crop() {
        let crop = ImageCrop::new(400, 300);
        let circle = Rectangle::new(Point::new(10.0, 10.0), Size::new(150.0, 150.0));
        // Zoom 1: the 300px crop fills 150px, half scale, centered.
        assert_eq!(
            photo_bounds(&crop, circle),
            Rectangle::new(Point::new(-15.0, 10.0), Size::new(200.0, 150.0))
        );
    }
}
