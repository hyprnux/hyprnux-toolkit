use std::time::{Duration, Instant};

use super::layout::{panel_rect, sheet_width};
use super::motion::{
    ease_in_cubic, ease_out_cubic, ease_out_quint, progress_after, timing, State, CLOSE_DURATION,
    OPEN_DURATION,
};
use super::panel::{flush_corners, left_radius};
use super::*;
use crate::components::layout::{card_radius, ShellComposition};
use crate::theme::SurfaceLevel;
use iced::Size;

const F: SheetStyle = SheetStyle::Flush;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

/// The opaque Flush panel is square on the right in a Flush
/// composition, where it meets the window's edge; in a Card or Panels
/// composition its right corners take the card's radius. The
/// left corners are the Thick radius in all three.
#[test]
fn flush_corners_follow_the_card_outside_a_flush_composition() {
    for composition in [
        ShellComposition::Flush,
        ShellComposition::Card,
        ShellComposition::Panels,
    ] {
        let mut theme = HyprnuxTheme::new(true);
        theme.set_shell_composition(composition);
        let corners = flush_corners(&theme);
        let left = left_radius(theme.radii_for(SurfaceLevel::Thick));
        let right = if composition == ShellComposition::Flush {
            0.0
        } else {
            card_radius(&theme)
        };
        assert_eq!(corners.top_right, right, "{composition:?}");
        assert_eq!(corners.bottom_right, right, "{composition:?}");
        assert_eq!(corners.top_left, left.top_left);
        assert_eq!(corners.bottom_left, left.bottom_left);
    }
}

#[test]
fn easing_endpoints_and_monotonic() {
    for f in [ease_out_cubic, ease_in_cubic] {
        assert!(close(f(0.0), 0.0));
        assert!(close(f(1.0), 1.0));
        let mut prev = 0.0;
        for i in 1..=100 {
            let v = f(i as f32 / 100.0);
            assert!(v >= prev);
            prev = v;
        }
    }
    // Out starts fast, in starts slow.
    assert!(ease_out_cubic(0.5) > 0.5);
    assert!(ease_in_cubic(0.5) < 0.5);
}

#[test]
fn progress_endpoints_and_reduce_motion() {
    assert!(close(
        progress_after(0.0, true, Duration::ZERO, false, F),
        0.0
    ));
    assert!(close(
        progress_after(0.0, true, OPEN_DURATION, false, F),
        1.0
    ));
    assert!(close(
        progress_after(1.0, false, CLOSE_DURATION, false, F),
        0.0
    ));
    assert!(close(
        progress_after(0.0, true, Duration::ZERO, true, F),
        1.0
    ));
    assert!(close(
        progress_after(1.0, false, Duration::ZERO, true, F),
        0.0
    ));
}

#[test]
fn reopen_while_closing_continues_from_current_progress() {
    let t0 = Instant::now();
    let mut s = State::new(true, t0);
    s.set_open(false, t0, false);
    s.advance(t0 + Duration::from_millis(90), false, F);
    let mid = s.progress;
    assert!(mid > 0.0 && mid < 1.0);
    let t1 = t0 + Duration::from_millis(90);
    s.set_open(true, t1, false);
    assert!(close(s.from, mid));
    s.advance(t1, false, F);
    assert!(close(s.progress, mid));
    s.advance(t1 + OPEN_DURATION, false, F);
    assert!(close(s.progress, 1.0));
    assert!(!s.animating);
}

#[test]
fn first_frame_open_starts_open_and_same_open_never_restarts() {
    let t0 = Instant::now();
    let mut s = State::new(true, t0);
    assert!(close(s.progress, 1.0));
    s.set_open(true, t0 + Duration::from_secs(1), false);
    assert!(!s.animating);
    assert!(close(s.progress, 1.0));
}

#[test]
fn closing_reports_closed_once() {
    let t0 = Instant::now();
    let mut s = State::new(true, t0);
    s.set_open(false, t0, false);
    assert!(!s.closed_pending);
    s.advance(t0 + CLOSE_DURATION, false, F);
    assert!(s.closed_pending);
    assert!(!s.active());

    let mut r = State::new(true, t0);
    r.set_open(false, t0, true);
    assert!(r.closed_pending && close(r.progress, 0.0));
}

#[test]
fn timing_per_style() {
    let ms = |style, open| timing(style, open).0.as_millis();
    assert_eq!((ms(F, true), ms(F, false)), (220, 180));
    for style in [SheetStyle::Inspector, SheetStyle::Drawer] {
        assert_eq!((ms(style, true), ms(style, false)), (280, 200));
        // Ease-out quint opens faster than cubic at the start.
        assert!(progress_after(0.0, true, Duration::from_millis(28), false, style) > 0.4);
        assert!(close(
            progress_after(0.0, true, Duration::from_millis(280), false, style),
            1.0
        ));
        assert!(close(
            progress_after(1.0, false, Duration::from_millis(200), false, style),
            0.0
        ));
    }
    assert!(ease_out_quint(0.1) > ease_out_cubic(0.1));
}

#[test]
fn panel_geometry_per_style() {
    let w = SheetWidth::default();
    let area = Size::new(1200.0, 800.0);
    let (x, y, pw, ph) = panel_rect(area, w, Some(800.0), SheetStyle::Flush, 0.0);
    assert!(close(x + pw, 1200.0) && close(y, 0.0) && close(pw, 504.0) && close(ph, 800.0));
    let (x, y, pw, ph) = panel_rect(area, w, Some(800.0), SheetStyle::Inspector, 16.0);
    assert!(close(pw, 488.0) && close(ph, 768.0) && close(y, 16.0));
    assert!(close(x + pw, 1184.0));
    // Phone-like: the area minus the margin on both sides.
    let (x, _, pw, _) = panel_rect(
        Size::new(700.0, 500.0),
        w,
        Some(800.0),
        SheetStyle::Inspector,
        16.0,
    );
    assert!(close(x, 16.0) && close(pw, 668.0));
}

#[test]
fn width_rule() {
    let w = SheetWidth::default();
    assert!(close(sheet_width(1200.0, w, Some(800.0)), 504.0));
    assert!(close(sheet_width(1000.0, w, Some(800.0)), 440.0));
    assert!(close(sheet_width(3000.0, w, Some(800.0)), 720.0));
    assert!(close(sheet_width(700.0, w, Some(800.0)), 700.0));
    assert!(close(sheet_width(300.0, w, None), 300.0));
}

/// A side sheet over a page, each with one info tip, in an 800 x 600
/// window, driven event by event.
mod hover {
    use std::time::{Duration, Instant};

    use iced::advanced::layout::{self, Layout};
    use iced::advanced::widget::{Operation, Tree};
    use iced::advanced::{mouse, Shell};
    use iced::{window, Element, Event, Point, Rectangle, Size, Vector};

    use super::super::{side_sheet, SideSheetOptions};
    use crate::components::info_tooltip::{info_tooltip, HOVER_DELAY};
    use crate::theme::HyprnuxTheme;

    const WINDOW: Size = Size::new(800.0, 600.0);

    fn view(open: bool, theme: &HyprnuxTheme) -> Element<'static, ()> {
        side_sheet(
            info_tooltip::<()>("On the page", theme),
            open,
            info_tooltip::<()>("In the sheet", theme),
            (),
            SideSheetOptions::default(),
            theme,
        )
    }

    /// A sheet asking for two names over a page with its own field.
    fn naming(open: bool, focus_first_field: bool, theme: &HyprnuxTheme) -> Element<'static, ()> {
        let field = |name: &str| crate::primitives::text_field(name, "", |_| (), theme);
        side_sheet(
            field("On the page"),
            open,
            iced::widget::column![field("First"), field("Second")],
            (),
            SideSheetOptions {
                focus_first_field,
                ..Default::default()
            },
            theme,
        )
    }

    /// Whether each Tab stop an operation reaches has the focus, in order.
    #[derive(Default)]
    struct Focused(Vec<bool>);

    impl Operation for Focused {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }

        fn focusable(
            &mut self,
            _id: Option<&iced::widget::Id>,
            _bounds: Rectangle,
            state: &mut dyn iced::advanced::widget::operation::Focusable,
        ) {
            self.0.push(state.is_focused());
        }
    }

    /// The bounds of every Tab stop an operation reaches, in order.
    #[derive(Default)]
    struct Stops(Vec<Rectangle>);

    impl Operation for Stops {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }

        fn focusable(
            &mut self,
            _id: Option<&iced::widget::Id>,
            bounds: Rectangle,
            _state: &mut dyn iced::advanced::widget::operation::Focusable,
        ) {
            self.0.push(bounds);
        }
    }

    struct Window {
        element: Element<'static, ()>,
        tree: Tree,
        node: layout::Node,
        renderer: iced::Renderer,
    }

    impl Window {
        fn new(element: Element<'static, ()>) -> Self {
            let tree = Tree::new(&element);
            Self::rebuilt(element, tree)
        }

        fn rebuilt(mut element: Element<'static, ()>, mut tree: Tree) -> Self {
            let renderer = crate::internal::test_support::renderer();
            tree.diff(&element);
            let node = element.as_widget_mut().layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, WINDOW),
            );
            Self {
                element,
                tree,
                node,
                renderer,
            }
        }

        fn send(&mut self, event: Event, cursor: mouse::Cursor) {
            let mut messages = Vec::new();
            let mut shell = Shell::new(&mut messages);
            self.element.as_widget_mut().update(
                &mut self.tree,
                &event,
                Layout::new(&self.node),
                cursor,
                &self.renderer,
                &mut iced::advanced::clipboard::Null,
                &mut shell,
                &Rectangle::with_size(WINDOW),
            );
        }

        fn redraw(&mut self, at: Instant, cursor: mouse::Cursor) {
            self.send(Event::Window(window::Event::RedrawRequested(at)), cursor);
        }

        fn stops(&mut self) -> Vec<Rectangle> {
            let mut stops = Stops::default();
            self.element.as_widget_mut().operate(
                &mut self.tree,
                Layout::new(&self.node),
                &self.renderer,
                &mut stops,
            );
            stops.0
        }

        fn focused(&mut self) -> Vec<bool> {
            let mut focused = Focused::default();
            self.element.as_widget_mut().operate(
                &mut self.tree,
                Layout::new(&self.node),
                &self.renderer,
                &mut focused,
            );
            focused.0
        }

        /// Whether a tip is showing: the sheet's overlay.
        fn tip_shown(&mut self) -> bool {
            self.element
                .as_widget_mut()
                .overlay(
                    &mut self.tree,
                    Layout::new(&self.node),
                    &self.renderer,
                    &Rectangle::with_size(WINDOW),
                    Vector::ZERO,
                )
                .is_some()
        }
    }

    /// The pointer rests on `at`: it moves there, a frame sees it, the
    /// tip's delay passes, and the frame the tip asked for sees it again.
    fn rest_on(window: &mut Window, at: Point) {
        let cursor = mouse::Cursor::Available(at);
        window.send(
            Event::Mouse(mouse::Event::CursorMoved { position: at }),
            cursor,
        );
        window.redraw(Instant::now(), cursor);
        std::thread::sleep(HOVER_DELAY + Duration::from_millis(20));
        window.redraw(Instant::now(), cursor);
    }

    /// The info tip in a sheet open from its first frame opens on hover,
    /// as it does on a page.
    #[test]
    fn an_info_tip_in_an_open_sheet_opens_on_hover() {
        let theme = HyprnuxTheme::new(true);
        let mut window = Window::new(view(true, &theme));
        window.redraw(Instant::now(), mouse::Cursor::Unavailable);
        let tip = *window.stops().last().expect("the sheet's tip");
        assert!(!window.tip_shown());
        rest_on(&mut window, tip.center());
        assert!(window.tip_shown(), "the sheet's tip opens on hover");
    }

    /// The page's info tip, covered by the open sheet, gets no pointer:
    /// once the sheet has closed, the first frame shows no tip.
    #[test]
    fn a_covered_page_tip_stays_closed() {
        let theme = HyprnuxTheme::new(true);
        let mut closed = Window::new(view(false, &theme));
        let page_tip = *closed.stops().first().expect("the page's tip");

        let mut window = Window::rebuilt(view(true, &theme), Tree::new(view(true, &theme)));
        window.redraw(Instant::now(), mouse::Cursor::Unavailable);
        rest_on(&mut window, page_tip.center());

        let tree = window.tree;
        let mut window = Window::rebuilt(view(false, &theme), tree);
        let cursor = mouse::Cursor::Available(page_tip.center());
        // A frame long after the close started: the sheet is gone.
        window.redraw(Instant::now() + Duration::from_secs(2), cursor);
        window.redraw(Instant::now() + Duration::from_secs(2), cursor);
        assert!(!window.tip_shown(), "no tip timed under the sheet");
    }

    /// With `focus_first_field`, each opening puts the focus in the sheet's
    /// first field, open from the first frame or opened later, and again
    /// after a close; without it, nothing in the sheet takes the focus.
    #[test]
    fn focus_first_field_focuses_the_first_field_at_each_opening() {
        let theme = HyprnuxTheme::new(true);
        let first_frame_open = |focus: bool| {
            let mut window = Window::new(naming(true, focus, &theme));
            window.redraw(Instant::now(), mouse::Cursor::Unavailable);
            window.focused()
        };
        assert_eq!(first_frame_open(true), [true, false], "first field");
        assert_eq!(first_frame_open(false), [false, false], "no option");

        let mut window = Window::new(naming(false, true, &theme));
        window.redraw(Instant::now(), mouse::Cursor::Unavailable);
        for round in 0..2 {
            let tree = window.tree;
            window = Window::rebuilt(naming(true, true, &theme), tree);
            window.redraw(Instant::now(), mouse::Cursor::Unavailable);
            assert_eq!(window.focused(), [true, false], "opening {round}");
            // The person moves to the second field: no event steals it back.
            window.element.as_widget_mut().operate(
                &mut window.tree,
                Layout::new(&window.node),
                &window.renderer,
                &mut crate::components::focus::FocusIndex::new(1),
            );
            window.redraw(Instant::now(), mouse::Cursor::Unavailable);
            assert_eq!(window.focused(), [false, true], "kept {round}");
            let tree = window.tree;
            window = Window::rebuilt(naming(false, true, &theme), tree);
            window.redraw(
                Instant::now() + Duration::from_secs(2),
                mouse::Cursor::Unavailable,
            );
        }
    }
}
