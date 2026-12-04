//! `tooltip()` — a hover hint styled as a `Thick`-tier raised surface.
//! `Thick` is always near-opaque-grade (see `theme::SurfaceLevel`'s doc), so
//! a tooltip floating over any other glass surface never stacks
//! translucency on translucency. [`tooltip_rich`] is the same card with a
//! title and a quieter second line (a rail entry's full name and who
//! publishes it).

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Shell};
use iced::widget::{column, container};
use iced::{Element, Event, Length, Point, Rectangle, Size, Theme, Vector};

use crate::primitives::text::{caption, caption_secondary};
use crate::theme::{Elevation, HyprnuxTheme, SurfaceLevel};

/// The padding round a tooltip's text (px).
const TIP_PADDING: f32 = 6.0;

/// The surface level every tooltip card draws at.
const TIP_SURFACE: SurfaceLevel = SurfaceLevel::Thick;

/// A tooltip with a title and an optional second line in the secondary
/// ink, for [`tooltip_rich`] and
/// [`NavRailOptions::tooltip`](crate::components::NavRailOptions).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RichTooltip {
    /// The first line: what the entry is, in full.
    pub title: String,
    /// A quieter second line (who publishes it, its state).
    pub detail: Option<String>,
}

impl RichTooltip {
    /// A tooltip of `title` alone.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            detail: None,
        }
    }

    /// The same tooltip with `detail` as its second line.
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// The tooltip's lines as one string, `, `-separated: what a screen
    /// reader would say for the entry.
    pub fn spoken(&self) -> String {
        match &self.detail {
            Some(detail) => format!("{}, {detail}", self.title),
            None => self.title.clone(),
        }
    }
}

/// Re-export of iced's own tooltip placement enum — no reason to wrap it in
/// a crate-local type.
pub use iced::widget::tooltip::Position as TooltipPosition;

/// Wraps `content` so hovering it shows `tip` in a small raised caption
/// card. Built on iced's native `tooltip` widget (hover delay/timing,
/// viewport snapping and show/hide all come from there) — this only
/// supplies the Hyprnux-styled card: `Thick`-tier fill/border via
/// `theme.surface_style` (which already resolves glass vs. opaque per
/// `MaterialMode` — see `HyprnuxTheme::resolve_tier_alpha`), an
/// `Elevation::Raised` shadow, a compact `radii().small` corner (not
/// `Thick`'s own tier `large` radius — same reasoning as
/// `primitives::text_backplate`), `primitives::caption` text and 6px
/// padding.
///
/// `tip` takes `impl Into<String>` (rather than a borrowed `&'a str`) so a
/// caller can build the label at render time — e.g. a translated string, or
/// one that names a control's *current* state (`password_field`'s eye
/// toggle) — without fighting the borrow checker over its lifetime; a
/// `&str` literal still works at every existing call site via `Into<String>`
/// (same reasoning as `primitives::button_with_icon`'s `label`).
pub fn tooltip<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    tip: impl Into<String>,
    position: TooltipPosition,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let tip = tip.into();
    iced::widget::tooltip(content, tip_card(caption(&tip, theme), theme), position)
        .gap(theme.spacing().xxs)
        .into()
}

/// [`tooltip`] with `tip`'s title over its detail line, the detail in the
/// secondary ink. Same card, padding and placement.
pub fn tooltip_rich<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    tip: &RichTooltip,
    position: TooltipPosition,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    iced::widget::tooltip(content, rich_card(tip, theme), position)
        .gap(theme.spacing().xxs)
        .into()
}

/// [`tooltip_rich`] drawn open to the right of `content`, centred on it, as
/// if the pointer rested there: a capture's forced hover. Takes no events.
pub(crate) fn tooltip_rich_open<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    tip: &RichTooltip,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    Element::new(OpenTip {
        content: content.into(),
        tip: rich_card(tip, theme),
        gap: theme.spacing().xxs,
    })
}

/// The rich tooltip's card: the title in `caption`, the detail under it in
/// `caption_secondary`.
fn rich_card<'a, Message: 'a>(tip: &RichTooltip, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let mut lines = column![caption(&tip.title, theme)].spacing(theme.spacing().xxs);
    if let Some(detail) = &tip.detail {
        lines = lines.push(caption_secondary(detail, theme));
    }
    tip_card(lines, theme).into()
}

/// Every tooltip's card round `content`: the [`TIP_SURFACE`] tier's raised
/// surface with the small corner and [`TIP_PADDING`].
fn tip_card<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> iced::widget::Container<'a, Message> {
    let surface_style = theme.surface_style(TIP_SURFACE, Elevation::Raised);
    let radius = theme.radii().small;
    container(content)
        .padding(TIP_PADDING)
        .style(move |t: &Theme| {
            let mut style = surface_style(t);
            style.border.radius = radius.into();
            style
        })
}

/// [`tooltip_rich_open`]'s widget: `content` as it is, `tip` in an overlay
/// right of it while `content` shows in the viewport (none once it has
/// scrolled out).
struct OpenTip<'a, Message> {
    content: Element<'a, Message>,
    tip: Element<'a, Message>,
    gap: f32,
}

impl<Message> Widget<Message, Theme, iced::Renderer> for OpenTip<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content), Tree::new(&self.tip)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.content, &self.tip]);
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
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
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
        _renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        let anchor = layout.bounds() + translation;
        if !anchor.intersects(viewport) {
            return None;
        }
        Some(overlay::Element::new(Box::new(OpenTipOverlay {
            anchor,
            tip: &mut self.tip,
            tree: &mut tree.children[1],
            gap: self.gap,
        })))
    }
}

/// The open tip, right of `anchor` and centred on it, kept on screen.
struct OpenTipOverlay<'a, 'b, Message> {
    anchor: Rectangle,
    tip: &'b mut Element<'a, Message>,
    tree: &'b mut Tree,
    gap: f32,
}

impl<Message> overlay::Overlay<Message, Theme, iced::Renderer> for OpenTipOverlay<'_, '_, Message> {
    fn layout(&mut self, renderer: &iced::Renderer, bounds: Size) -> layout::Node {
        let node = self.tip.as_widget_mut().layout(
            self.tree,
            renderer,
            &layout::Limits::new(Size::ZERO, bounds),
        );
        let size = node.size();
        let origin = open_tip_origin(self.anchor, size, self.gap, bounds);
        layout::Node::with_children(size, vec![node]).move_to(origin)
    }

    fn draw(
        &self,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        let Some(tip) = layout.children().next() else {
            return;
        };
        self.tip.as_widget().draw(
            self.tree,
            renderer,
            theme,
            style,
            tip,
            cursor,
            &layout.bounds(),
        );
    }
}

/// Where an open tip of `size` goes: `gap` right of `anchor`, centred on
/// it, moved back inside `bounds` where it would leave them.
fn open_tip_origin(anchor: Rectangle, size: Size, gap: f32, bounds: Size) -> Point {
    let x = (anchor.x + anchor.width + gap).min((bounds.width - size.width).max(0.0));
    let y =
        (anchor.center_y() - size.height / 2.0).clamp(0.0, (bounds.height - size.height).max(0.0));
    Point::new(x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An open tip sits right of its anchor, centred on it, and stays on
    /// screen near an edge.
    #[test]
    fn an_open_tip_sits_right_of_its_anchor_and_on_screen() {
        let anchor = Rectangle::new(Point::new(4.0, 100.0), Size::new(72.0, 56.0));
        let tip = Size::new(180.0, 40.0);
        let screen = Size::new(1100.0, 750.0);
        assert_eq!(
            open_tip_origin(anchor, tip, 4.0, screen),
            Point::new(80.0, 108.0)
        );
        let top = Rectangle::new(Point::new(4.0, 0.0), Size::new(72.0, 20.0));
        assert_eq!(open_tip_origin(top, tip, 4.0, screen).y, 0.0);
        let narrow = Size::new(200.0, 750.0);
        assert_eq!(open_tip_origin(anchor, tip, 4.0, narrow).x, 20.0);
    }

    /// A forced tip shows while its anchor is in the viewport, and not
    /// once the anchor has scrolled out of it.
    #[test]
    fn an_open_tip_shows_only_while_its_anchor_is_in_view() {
        let theme = HyprnuxTheme::new(true);
        let renderer = crate::internal::test_support::renderer();
        let anchor = iced::widget::Space::new().width(72.0).height(56.0);
        let mut open: Element<'static, ()> =
            tooltip_rich_open(anchor, &RichTooltip::new("Nimbus Sync"), &theme);
        let mut tree = Tree::new(&open);
        let node = open.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(400.0, 400.0)),
        );
        let mut shown = |viewport: Rectangle, scrolled: f32| {
            open.as_widget_mut()
                .overlay(
                    &mut tree,
                    Layout::new(&node),
                    &renderer,
                    &viewport,
                    Vector::new(0.0, -scrolled),
                )
                .is_some()
        };
        let window = Rectangle::with_size(Size::new(400.0, 400.0));
        assert!(shown(window, 0.0), "in view");
        assert!(shown(window, 40.0), "partly scrolled out");
        assert!(!shown(window, 120.0), "scrolled out above");
        let below = Rectangle::new(Point::new(0.0, 100.0), Size::new(400.0, 300.0));
        assert!(!shown(below, 0.0), "outside the viewport");
    }

    /// Scrolls every scrollable it meets to its `.0` px down.
    struct ScrollTo(f32);

    impl Operation for ScrollTo {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }

        fn scrollable(
            &mut self,
            _id: Option<&iced::widget::Id>,
            _bounds: Rectangle,
            _content_bounds: Rectangle,
            _translation: Vector,
            state: &mut dyn iced::advanced::widget::operation::Scrollable,
        ) {
            state.scroll_to(
                iced::advanced::widget::operation::scrollable::AbsoluteOffset {
                    x: None,
                    y: Some(self.0),
                },
            );
        }
    }

    /// A forced tip inside a real scrollable, 300 px down its content in a
    /// 200 px view: hidden until the scroll brings its anchor in, then
    /// centred on the anchor where the scroll put it, and gone again once
    /// the anchor has scrolled out above.
    #[test]
    fn a_forced_tip_follows_its_scrolled_anchor() {
        crate::fonts::load_vendored_for_tests();
        let theme = HyprnuxTheme::new(true);
        let renderer = crate::internal::test_support::renderer();
        let room = Size::new(400.0, 200.0);
        let anchor = iced::widget::Space::new().width(72.0).height(56.0);
        let open = tooltip_rich_open(anchor, &RichTooltip::new("Nimbus Sync"), &theme);
        let mut view: Element<'static, ()> = iced::widget::scrollable(iced::widget::column![
            iced::widget::Space::new().height(300.0),
            open,
            iced::widget::Space::new().height(300.0),
        ])
        .into();
        let mut tree = Tree::new(&view);
        let node = view.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, room),
        );
        // Where the tip's card sits once scrolled `offset` px down, if shown.
        let mut tip_at = |offset: f32| {
            view.as_widget_mut().operate(
                &mut tree,
                Layout::new(&node),
                &renderer,
                &mut ScrollTo(offset),
            );
            view.as_widget_mut()
                .overlay(
                    &mut tree,
                    Layout::new(&node),
                    &renderer,
                    &Rectangle::with_size(room),
                    Vector::ZERO,
                )
                .map(|mut tip| {
                    // The column and the scrollable group their children's
                    // overlays in a node as big as the room; the tip is inside.
                    let mut node = tip.as_overlay_mut().layout(&renderer, room);
                    while node.size() == room {
                        node = node.children().first().expect("the tip").clone();
                    }
                    node.bounds()
                })
        };
        assert_eq!(tip_at(0.0), None, "below the view");
        let tip = tip_at(250.0).expect("scrolled into view");
        assert_eq!(
            tip.center_y(),
            300.0 - 250.0 + 28.0,
            "centred on the anchor"
        );
        assert_eq!(tip.x, 72.0 + theme.spacing().xxs, "right of the anchor");
        assert!(tip_at(330.0).is_some(), "partly scrolled out");
        assert_eq!(tip_at(400.0), None, "scrolled out above");
    }

    #[test]
    fn a_rich_tooltip_is_spoken_line_by_line() {
        let tip = RichTooltip::new("Nimbus Sync").detail("Publisher: com.nimbus");
        assert_eq!(tip.spoken(), "Nimbus Sync, Publisher: com.nimbus");
        assert_eq!(RichTooltip::new("Personal").spoken(), "Personal");
    }
}
