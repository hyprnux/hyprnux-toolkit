//! A drag driven through iced's own `UserInterface`, frame after frame, the
//! way an app runs it: each batch of events, then the app's update with the
//! messages it published, then a new view and a redraw.

use iced::advanced::clipboard;
use iced::keyboard::{self, key};
use iced::widget::{column, scrollable, Space};
use iced::{mouse, Element, Event, Length, Point, Size};
use iced_test::runtime::user_interface::{Cache, UserInterface};

use super::*;

const WINDOW: Size = Size::new(400.0, 600.0);
/// Each test row's own content height.
const CONTENT: f32 = 40.0;
/// Where a press lands on a row's grip.
const GRIP_X: f32 = 10.0;
/// Where a press lands on a row's background.
const BACKGROUND_X: f32 = 300.0;

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Start(usize),
    Move(Point),
    Over(usize),
    Drop(usize, usize),
    Cancel,
    Press(usize),
    Scrolled,
}

/// What an app keeps: its items and the drag, handled the way the
/// documented contract asks.
struct App {
    items: Vec<char>,
    drag: DragState,
    /// The list inside a scrollable this tall, instead of on the page.
    viewport: Option<f32>,
    log: Vec<Msg>,
}

impl App {
    fn apply(&mut self, msg: Msg) {
        match &msg {
            Msg::Start(i) => {
                self.drag = DragState {
                    dragging: Some(*i),
                    over: None,
                    cursor_y: 0.0,
                }
            }
            Msg::Move(p) => self.drag.cursor_y = p.y,
            Msg::Over(i) => self.drag.over = Some(*i),
            Msg::Drop(from, to) => {
                self.drag = DragState::default();
                let (from, to) = (*from, *to);
                if from < self.items.len() && to < self.items.len() && from != to {
                    let item = self.items.remove(from);
                    self.items.insert(to, item);
                }
            }
            Msg::Cancel => self.drag = DragState::default(),
            Msg::Press(_) | Msg::Scrolled => {}
        }
        self.log.push(msg);
    }

    fn view(&self) -> Element<'static, Msg> {
        let theme = HyprnuxTheme::new(true);
        let row =
            || -> Element<'static, Msg> { Space::new().width(Length::Fill).height(CONTENT).into() };
        let items = self.items.iter().map(|_| row()).collect();
        let floating = self.items.iter().map(|_| row()).collect();
        let list = reorderable_list_with(
            items,
            floating,
            &self.drag,
            Msg::Start,
            Msg::Move,
            Msg::Over,
            Msg::Drop,
            Msg::Cancel,
            ReorderOptions {
                on_item_press: Some(Box::new(Msg::Press)),
                ..ReorderOptions::default()
            },
            &theme,
        );
        match self.viewport {
            Some(height) => column![
                scrollable(list).on_scroll(|_| Msg::Scrolled).height(height),
                Space::new().height(Length::Fill)
            ]
            .into(),
            None => column![list, Space::new().height(Length::Fill)].into(),
        }
    }
}

struct Harness {
    app: App,
    renderer: iced::Renderer,
    cache: Option<Cache>,
    pointer: Point,
}

impl Harness {
    fn new(count: usize) -> Self {
        Self {
            app: App {
                items: ('A'..).take(count).collect(),
                drag: DragState::default(),
                viewport: None,
                log: Vec::new(),
            },
            renderer: crate::internal::test_support::renderer(),
            cache: None,
            pointer: Point::ORIGIN,
        }
    }

    /// One frame: `events` through the view, then the app's update; then
    /// redraws until the view settles, as a running app would.
    fn send(&mut self, events: &[Event]) {
        self.frame(events);
        for _ in 0..4 {
            let redraw = Event::Window(iced::window::Event::RedrawRequested(
                std::time::Instant::now(),
            ));
            if self.frame(&[redraw]) == 0 {
                break;
            }
        }
    }

    fn frame(&mut self, events: &[Event]) -> usize {
        let mut ui = UserInterface::build(
            self.app.view(),
            WINDOW,
            self.cache.take().unwrap_or_default(),
            &mut self.renderer,
        );
        let mut messages = Vec::new();
        let _ = ui.update(
            events,
            mouse::Cursor::Available(self.pointer),
            &mut self.renderer,
            &mut clipboard::Null,
            &mut messages,
        );
        // Drawn too, floating copy included, as each frame is.
        ui.draw(
            &mut self.renderer,
            &iced::Theme::Dark,
            &iced::advanced::renderer::Style::default(),
            mouse::Cursor::Available(self.pointer),
        );
        self.cache = Some(ui.into_cache());
        let published = messages.len();
        for msg in messages {
            self.app.apply(msg);
        }
        published
    }

    fn move_to(&mut self, point: Point) {
        self.pointer = point;
        self.send(&[Event::Mouse(mouse::Event::CursorMoved { position: point })]);
    }

    /// Moves in steps of at most 2 px, as a real pointer reports.
    fn glide_to(&mut self, target: Point) {
        let start = self.pointer;
        let steps = (start.distance(target) / 2.0).ceil().max(1.0) as usize;
        for step in 1..=steps {
            let t = step as f32 / steps as f32;
            self.move_to(Point::new(
                start.x + (target.x - start.x) * t,
                start.y + (target.y - start.y) * t,
            ));
        }
    }

    fn press(&mut self) {
        self.send(&[Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Left,
        ))]);
    }

    fn release(&mut self) {
        self.send(&[Event::Mouse(mouse::Event::ButtonReleased(
            mouse::Button::Left,
        ))]);
    }

    fn escape(&mut self) {
        let key = keyboard::Key::Named(key::Named::Escape);
        self.send(&[Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::empty(),
            text: None,
            repeat: false,
        })]);
    }

    fn items(&self) -> String {
        self.app.items.iter().collect()
    }
}

/// A row's height on the idle list: its content inside the row's padding.
fn row_height() -> f32 {
    CONTENT + 2.0 * HyprnuxTheme::new(true).spacing().xxs
}

/// The idle list's row `i`, `dy` px below its middle.
fn on_row(i: usize, x: f32, dy: f32) -> Point {
    let gap = HyprnuxTheme::new(true).spacing().xxs;
    let top = i as f32 * (row_height() + gap);
    Point::new(x, top + row_height() / 2.0 + dy)
}

fn grab(h: &mut Harness, i: usize) {
    h.move_to(on_row(i, GRIP_X, 0.0));
    h.press();
}

#[test]
fn a_row_dragged_down_lands_where_it_is_dropped() {
    let mut h = Harness::new(5);
    grab(&mut h, 0);
    // Past the middle of C: A goes after it.
    h.glide_to(on_row(2, GRIP_X, 6.0));
    h.release();
    assert_eq!(h.items(), "BCADE");
    assert_eq!(h.app.drag.dragging, None);
}

#[test]
fn a_row_dragged_up_lands_where_it_is_dropped() {
    let mut h = Harness::new(5);
    grab(&mut h, 4);
    // Above the middle of B: E goes before it.
    h.glide_to(on_row(1, GRIP_X, -6.0));
    h.release();
    assert_eq!(h.items(), "AEBCD");
    assert_eq!(h.app.drag.dragging, None);
}

#[test]
fn a_click_on_the_grip_moves_nothing() {
    let mut h = Harness::new(4);
    grab(&mut h, 0);
    h.release();
    assert_eq!(h.items(), "ABCD");
    assert_eq!(h.app.drag.dragging, None);
    assert!(!h
        .app
        .log
        .iter()
        .any(|m| matches!(m, Msg::Start(_) | Msg::Press(_))));
}

#[test]
fn a_flick_within_one_frame_still_drops() {
    let mut h = Harness::new(4);
    grab(&mut h, 0);
    let to = on_row(2, GRIP_X, 6.0);
    h.pointer = to;
    h.send(&[
        Event::Mouse(mouse::Event::CursorMoved { position: to }),
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
    ]);
    assert_eq!(h.items(), "BCAD");
    assert_eq!(h.app.drag.dragging, None);
}

#[test]
fn losing_the_window_focus_cancels_a_drag() {
    let mut h = Harness::new(4);
    grab(&mut h, 0);
    h.glide_to(on_row(2, GRIP_X, 6.0));
    h.send(&[Event::Window(iced::window::Event::Unfocused)]);
    assert_eq!(h.app.drag.dragging, None);
    assert_eq!(h.items(), "ABCD");
}

#[test]
fn a_new_drag_works_after_a_drop() {
    let mut h = Harness::new(4);
    grab(&mut h, 0);
    h.glide_to(on_row(1, GRIP_X, 6.0));
    h.release();
    assert_eq!(h.items(), "BACD");
    grab(&mut h, 3);
    h.glide_to(on_row(0, GRIP_X, -6.0));
    h.release();
    assert_eq!(h.items(), "DBAC");
}

#[test]
fn a_small_drag_dropped_in_place_moves_nothing() {
    let mut h = Harness::new(4);
    grab(&mut h, 0);
    h.glide_to(on_row(0, GRIP_X, 10.0));
    h.release();
    assert_eq!(h.items(), "ABCD");
    assert_eq!(h.app.drag.dragging, None);
}

#[test]
fn the_drop_target_never_snaps_back_while_moving_down() {
    let mut h = Harness::new(5);
    grab(&mut h, 0);
    h.glide_to(on_row(4, GRIP_X, 6.0));
    let targets: Vec<usize> = h
        .app
        .log
        .iter()
        .filter_map(|m| match m {
            Msg::Over(i) => Some(*i),
            _ => None,
        })
        .collect();
    assert!(
        targets.windows(2).all(|w| w[0] <= w[1]),
        "targets went back: {targets:?}"
    );
    assert_eq!(targets.last(), Some(&4));
}

#[test]
fn a_release_below_the_list_ends_the_drag_at_the_end() {
    let mut h = Harness::new(4);
    grab(&mut h, 1);
    h.glide_to(Point::new(GRIP_X, 500.0));
    h.release();
    assert_eq!(h.app.drag.dragging, None, "the drag is stuck");
    assert_eq!(h.items(), "ACDB");
}

#[test]
fn a_release_beside_the_rows_still_drops() {
    let mut h = Harness::new(4);
    grab(&mut h, 0);
    // Right on the gap between C and D.
    let gap = HyprnuxTheme::new(true).spacing().xxs;
    h.glide_to(on_row(2, GRIP_X, row_height() / 2.0 + gap / 2.0));
    h.release();
    assert_eq!(h.app.drag.dragging, None, "the drag is stuck");
    assert_eq!(h.items(), "BCAD");
}

#[test]
fn escape_cancels_a_drag() {
    let mut h = Harness::new(4);
    grab(&mut h, 0);
    h.glide_to(on_row(2, GRIP_X, 6.0));
    h.escape();
    assert_eq!(h.app.drag.dragging, None);
    // The release that follows changes nothing either.
    h.release();
    assert_eq!(h.items(), "ABCD");
}

#[test]
fn the_floating_copy_keeps_the_grab_point() {
    let mut h = Harness::new(4);
    // Grabbed 5 px below the middle of A: the copy's top stays 100 px
    // above where the pointer goes, minus that grab point.
    h.move_to(on_row(0, GRIP_X, 5.0));
    h.press();
    h.glide_to(on_row(0, GRIP_X, 105.0));
    assert_eq!(h.app.drag.dragging, Some(0));
    assert_eq!(h.app.drag.cursor_y, 100.0);
}

#[test]
fn a_scrolled_list_drops_where_released() {
    let mut h = Harness::new(8);
    h.app.viewport = Some(3.0 * row_height());
    h.move_to(Point::new(BACKGROUND_X, 20.0));
    let scroll = row_height() + HyprnuxTheme::new(true).spacing().xxs;
    h.send(&[Event::Mouse(mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Pixels { x: 0.0, y: -scroll },
    })]);
    // B is now the top visible row; D goes above C.
    let at = |i: usize, dy: f32| {
        let p = on_row(i, GRIP_X, dy);
        Point::new(p.x, p.y - scroll)
    };
    h.move_to(at(3, 0.0));
    h.press();
    h.glide_to(at(2, -6.0));
    h.release();
    assert_eq!(h.items(), "ABDCEFGH");
}

#[test]
fn a_press_on_a_row_background_still_reports_it() {
    let mut h = Harness::new(3);
    h.move_to(on_row(1, BACKGROUND_X, 0.0));
    h.press();
    h.release();
    assert!(h.app.log.contains(&Msg::Press(1)));
    assert_eq!(h.app.drag.dragging, None);
    assert_eq!(h.items(), "ABC");
}
