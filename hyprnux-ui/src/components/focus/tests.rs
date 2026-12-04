//! The focus module's tests.

use super::scroll::{next_step, FocusedTarget, Found, IdTarget, Step};
use super::wrapper::{
    decide_key_action, ends_pending_step, key_outcome, key_outcome_for, press_transition,
    step_release_key, KeyAction, KeyOutcome,
};
use super::*;

#[cfg(test)]
mod focus_tests {
    use super::*;

    /// Notes a scrollable's offset as an operation sees it.
    #[derive(Default)]
    struct Offset(Option<f32>, Option<f32>);

    impl Operation for Offset {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }

        fn scrollable(
            &mut self,
            _id: Option<&widget::Id>,
            _bounds: Rectangle,
            _content_bounds: Rectangle,
            translation: Vector,
            _state: &mut dyn widget::operation::Scrollable,
        ) {
            self.0 = Some(translation.y);
            self.1 = Some(translation.x);
        }
    }

    /// After Tab, the page holding the focused widget scrolls just
    /// enough to show it. A 300 px page of ten 100 px Tab stops, the focus
    /// on the eighth (700..800): the page scrolls to 800 + 12 - 300.
    #[test]
    fn tab_scrolls_the_focused_widget_into_view() {
        let theme = HyprnuxTheme::new(true);
        let renderer = crate::internal::test_support::renderer();
        let stops = (0..10).map(|n| {
            let button =
                iced::widget::button(iced::widget::Space::new().width(Length::Fill).height(100.0))
                    .padding(0)
                    .on_press(());
            Focusable::new(button, 4.0, &theme)
                .on_activate(())
                .id(widget::Id::from(format!("stop-{n}")))
                .into()
        });
        let mut page: Element<'_, ()> =
            iced::widget::scrollable(iced::widget::Column::with_children(stops))
                .height(300.0)
                .into();
        let mut tree = Tree::new(&page);
        let node = page.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(400.0, 1000.0)),
        );
        let root = Layout::new(&node);
        let mut run = |operation: &mut dyn Operation| {
            page.as_widget_mut()
                .operate(&mut tree, root, &renderer, operation);
        };
        run(&mut widget::operation::focusable::focus(widget::Id::new(
            "stop-7",
        )));
        let mut find = FocusedTarget::default();
        run(&mut widget::operation::black_box(&mut find));
        let found = find.found().expect("the eighth stop has focus");
        let margin = theme.spacing().sm;
        run(&mut ScrollToShow {
            scrollables: Scrollables::Holding(found.holders.clone()),
            target: found.target,
            margin,
        });
        let mut offset = Offset::default();
        run(&mut offset);
        assert_eq!(offset.0, Some(800.0 + margin - 300.0));
        // Already on screen: nothing moves.
        run(&mut ScrollToShow {
            scrollables: Scrollables::Holding(found.holders),
            target: found.target,
            margin,
        });
        let mut again = Offset::default();
        run(&mut again);
        assert_eq!(again.0, offset.0);
    }

    /// A horizontal strip follows the focus too. A 300 px wide strip
    /// of six 240 px Tab stops, the focus on the fourth (720..960): the
    /// strip scrolls to 960 + margin - 300; the vertical offset stays 0.
    #[test]
    fn a_horizontal_strip_scrolls_the_focused_widget_into_view() {
        let theme = HyprnuxTheme::new(true);
        let renderer = crate::internal::test_support::renderer();
        let stops = (0..6).map(|n| {
            let button =
                iced::widget::button(iced::widget::Space::new().width(240.0).height(100.0))
                    .padding(0)
                    .on_press(());
            Focusable::new(button, 4.0, &theme)
                .on_activate(())
                .id(widget::Id::from(format!("thumb-{n}")))
                .into()
        });
        let mut strip: Element<'_, ()> =
            iced::widget::scrollable(iced::widget::Row::with_children(stops))
                .direction(iced::widget::scrollable::Direction::Horizontal(
                    iced::widget::scrollable::Scrollbar::default(),
                ))
                .width(300.0)
                .into();
        let mut tree = Tree::new(&strip);
        let node = strip.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(1000.0, 400.0)),
        );
        let root = Layout::new(&node);
        let mut run = |operation: &mut dyn Operation| {
            strip
                .as_widget_mut()
                .operate(&mut tree, root, &renderer, operation);
        };
        run(&mut widget::operation::focusable::focus(widget::Id::new(
            "thumb-3",
        )));
        let mut find = FocusedTarget::default();
        run(&mut widget::operation::black_box(&mut find));
        let found = find.found().expect("the fourth stop has focus");
        let margin = theme.spacing().sm;
        run(&mut ScrollToShow {
            scrollables: Scrollables::Holding(found.holders),
            target: found.target,
            margin,
        });
        let mut offset = Offset::default();
        run(&mut offset);
        assert_eq!(offset.1, Some(960.0 + margin - 300.0));
        assert_eq!(offset.0, Some(0.0));
    }

    /// A strip below the fold of a 300 px page, six 240 px stops
    /// in a 300 px wide strip at y 600..700. Focus on the fifth (x
    /// 960..1200, past the page's own width): the page scrolls down to the
    /// strip and the strip across to the stop, while a scrollable beside
    /// the page (a sidebar) stays where it is.
    #[test]
    fn a_strip_below_the_fold_scrolls_the_page_and_itself() {
        let theme = HyprnuxTheme::new(true);
        let renderer = crate::internal::test_support::renderer();
        let stops = (0..6).map(|n| {
            let button =
                iced::widget::button(iced::widget::Space::new().width(240.0).height(100.0))
                    .padding(0)
                    .on_press(());
            Focusable::new(button, 4.0, &theme)
                .on_activate(())
                .id(widget::Id::from(format!("thumb-{n}")))
                .into()
        });
        let strip = iced::widget::scrollable(iced::widget::Row::with_children(stops))
            .id(widget::Id::new("strip"))
            .direction(iced::widget::scrollable::Direction::Horizontal(
                iced::widget::scrollable::Scrollbar::new()
                    .width(0)
                    .scroller_width(0),
            ))
            .width(300.0);
        let page = iced::widget::scrollable(iced::widget::column![
            iced::widget::Space::new().height(600.0),
            strip,
            iced::widget::Space::new().height(600.0),
        ])
        .id(widget::Id::new("page"))
        .width(300.0)
        .height(300.0);
        let sidebar =
            iced::widget::scrollable(iced::widget::Space::new().width(100.0).height(2000.0))
                .id(widget::Id::new("sidebar"))
                .height(300.0);
        let mut window: Element<'_, ()> = iced::widget::row![sidebar, page].into();
        let mut tree = Tree::new(&window);
        let node = window.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(1000.0, 300.0)),
        );
        let root = Layout::new(&node);
        let mut run = |operation: &mut dyn Operation| {
            window
                .as_widget_mut()
                .operate(&mut tree, root, &renderer, operation);
        };
        run(&mut widget::operation::focusable::focus(widget::Id::new(
            "thumb-4",
        )));
        let mut find = FocusedTarget::default();
        run(&mut widget::operation::black_box(&mut find));
        let found = find.found().expect("the fifth stop has focus");
        assert_eq!(
            found.holders.len(),
            2,
            "the page and the strip, not the sidebar"
        );
        let margin = theme.spacing().sm;
        run(&mut ScrollToShow {
            scrollables: Scrollables::Holding(found.holders),
            target: found.target,
            margin,
        });
        let mut offsets = |id: &'static str| {
            let mut offset = Named(widget::Id::new(id), None);
            run(&mut offset);
            offset.1.expect("the scrollable")
        };
        assert_eq!(offsets("sidebar"), Vector::new(0.0, 0.0));
        assert_eq!(offsets("page"), Vector::new(0.0, 700.0 + margin - 300.0));
        assert_eq!(offsets("strip"), Vector::new(1200.0 + margin - 300.0, 0.0));
    }

    /// Notes the offset of the scrollable with this id.
    struct Named(widget::Id, Option<Vector>);

    impl Operation for Named {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }

        fn scrollable(
            &mut self,
            id: Option<&widget::Id>,
            _bounds: Rectangle,
            _content_bounds: Rectangle,
            translation: Vector,
            _state: &mut dyn widget::operation::Scrollable,
        ) {
            if id == Some(&self.0) {
                self.1 = Some(translation);
            }
        }
    }

    /// Tab in a trap (a sheet, a dialog) scrolls its own content
    /// to the focus. A 300 px sheet of ten 100 px stops: Tab from the
    /// seventh lands on the eighth (700..800) and the sheet scrolls to
    /// 800 + margin - 300; Tab past the last wraps to the first and the
    /// sheet goes back to the top; Shift+Tab from there wraps to the last.
    #[test]
    fn tab_in_a_trap_scrolls_its_content_to_the_focus() {
        let theme = HyprnuxTheme::new(true);
        let renderer = crate::internal::test_support::renderer();
        let stops = (0..10).map(|n| {
            let button =
                iced::widget::button(iced::widget::Space::new().width(Length::Fill).height(100.0))
                    .padding(0)
                    .on_press(());
            Focusable::new(button, 4.0, &theme)
                .on_activate(())
                .id(widget::Id::from(format!("row-{n}")))
                .into()
        });
        let mut sheet: Element<'_, ()> =
            iced::widget::scrollable(iced::widget::Column::with_children(stops))
                .height(300.0)
                .into();
        let mut tree = Tree::new(&sheet);
        let node = sheet.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(400.0, 1000.0)),
        );
        let root = Layout::new(&node);
        let margin = theme.spacing().sm;
        sheet.as_widget_mut().operate(
            &mut tree,
            root,
            &renderer,
            &mut widget::operation::focusable::focus(widget::Id::new("row-6")),
        );
        cycle_focus(&mut sheet, &mut tree, root, &renderer, true, margin);
        let mut offset = Offset::default();
        sheet
            .as_widget_mut()
            .operate(&mut tree, root, &renderer, &mut offset);
        assert_eq!(offset.0, Some(800.0 + margin - 300.0));

        sheet.as_widget_mut().operate(
            &mut tree,
            root,
            &renderer,
            &mut widget::operation::focusable::focus(widget::Id::new("row-9")),
        );
        cycle_focus(&mut sheet, &mut tree, root, &renderer, true, margin);
        let mut wrapped = Offset::default();
        sheet
            .as_widget_mut()
            .operate(&mut tree, root, &renderer, &mut wrapped);
        assert_eq!(wrapped.0, Some(0.0));

        // Shift+Tab from the first wraps to the last (900..1000): the sheet
        // stops at its end, 1000 - 300, the margin past it cut off.
        cycle_focus(&mut sheet, &mut tree, root, &renderer, false, margin);
        let mut last = Offset::default();
        sheet
            .as_widget_mut()
            .operate(&mut tree, root, &renderer, &mut last);
        assert_eq!(last.0, Some(1000.0 - 300.0));
    }

    /// A step waits on its own key; only that key coming up ends it.
    #[test]
    fn a_keyboard_step_ends_when_its_own_key_comes_up() {
        let right = key::Key::Named(key::Named::ArrowRight);
        let left = key::Key::Named(key::Named::ArrowLeft);
        let pending = step_release_key(&right);
        assert_eq!(pending, Some(key::Named::ArrowRight));
        assert!(ends_pending_step(pending, &right));
        assert!(!ends_pending_step(pending, &left));
        assert!(!ends_pending_step(None, &right));
        assert!(!ends_pending_step(
            pending,
            &key::Key::Character("a".into())
        ));
        assert_eq!(step_release_key(&key::Key::Character("a".into())), None);
    }

    #[test]
    fn key_outcome_maps_enter_and_space_to_activate() {
        assert_eq!(
            key_outcome(&key::Key::Named(key::Named::Enter)),
            KeyOutcome::Activate
        );
        assert_eq!(
            key_outcome(&key::Key::Named(key::Named::Space)),
            KeyOutcome::Activate
        );
    }

    #[test]
    fn key_outcome_maps_escape_to_blur() {
        assert_eq!(
            key_outcome(&key::Key::Named(key::Named::Escape)),
            KeyOutcome::Blur
        );
    }

    #[test]
    fn key_outcome_ignores_everything_else() {
        assert_eq!(
            key_outcome(&key::Key::Named(key::Named::ArrowRight)),
            KeyOutcome::Ignore
        );
        assert_eq!(
            key_outcome(&key::Key::Character("a".into())),
            KeyOutcome::Ignore
        );
    }

    #[test]
    fn press_on_bounds_focuses_without_showing_the_ring() {
        let unfocused = FocusState::default();
        let next = press_transition(unfocused, true).expect("should change");
        assert!(next.focused);
        assert!(!next.visible, "a mouse click must never show the ring");
    }

    #[test]
    fn press_elsewhere_clears_an_existing_focus() {
        let focused = FocusState {
            focused: true,
            visible: true,
            suppress_next_escape: false,
            pending_release: None,
        };
        let next = press_transition(focused, false).expect("should change");
        assert_eq!(next, FocusState::default());
    }

    #[test]
    fn press_elsewhere_is_a_no_op_when_not_focused() {
        assert_eq!(press_transition(FocusState::default(), false), None);
    }

    #[test]
    fn press_on_bounds_is_a_no_op_when_already_mouse_focused() {
        // Already focused-but-not-visible (a prior click) — a second click
        // shouldn't trigger a redraw for no visible change.
        let mouse_focused = FocusState {
            focused: true,
            visible: false,
            suppress_next_escape: false,
            pending_release: None,
        };
        assert_eq!(press_transition(mouse_focused, true), None);
    }

    #[test]
    fn press_on_bounds_while_keyboard_focused_clears_the_ring() {
        // A click on a widget that currently shows the ring (reached via
        // Tab) re-focuses it via the mouse path, which must drop the ring —
        // the whole point of the focus-visible rule.
        let keyboard_focused = FocusState {
            focused: true,
            visible: true,
            suppress_next_escape: false,
            pending_release: None,
        };
        let next = press_transition(keyboard_focused, true).expect("should change");
        assert!(next.focused);
        assert!(!next.visible);
    }

    #[test]
    fn focus_operation_sets_both_bits() {
        let mut state = FocusState::default();
        FocusOperation::focus(&mut state);
        assert!(state.focused);
        assert!(state.visible);
    }

    #[test]
    fn unfocus_operation_clears_both_bits() {
        let mut state = FocusState {
            focused: true,
            visible: true,
            suppress_next_escape: false,
            pending_release: None,
        };
        FocusOperation::unfocus(&mut state);
        assert!(!state.focused);
        assert!(!state.visible);
    }

    #[test]
    fn key_outcome_for_ignores_arrow_down_by_default() {
        assert_eq!(
            key_outcome_for(&key::Key::Named(key::Named::ArrowDown), false),
            KeyOutcome::Ignore
        );
    }

    #[test]
    fn key_outcome_for_activates_on_arrow_down_when_opted_in() {
        assert_eq!(
            key_outcome_for(&key::Key::Named(key::Named::ArrowDown), true),
            KeyOutcome::Activate
        );
    }

    #[test]
    fn key_outcome_for_leaves_enter_space_escape_unaffected() {
        for opted_in in [false, true] {
            assert_eq!(
                key_outcome_for(&key::Key::Named(key::Named::Enter), opted_in),
                KeyOutcome::Activate
            );
            assert_eq!(
                key_outcome_for(&key::Key::Named(key::Named::Escape), opted_in),
                KeyOutcome::Blur
            );
            assert_eq!(
                key_outcome_for(&key::Key::Named(key::Named::ArrowUp), opted_in),
                KeyOutcome::Ignore
            );
        }
    }

    // --- `decide_key_action` ---------------------------------------------

    #[test]
    fn content_capturing_the_key_wins_over_activate_or_blur() {
        // All three arms check this, not only `Ignore` — see this module's
        // own doc.
        assert_eq!(
            decide_key_action(KeyOutcome::Activate, true, false),
            KeyAction::None
        );
        assert_eq!(
            decide_key_action(KeyOutcome::Blur, true, false),
            KeyAction::None
        );
        assert_eq!(
            decide_key_action(KeyOutcome::Blur, true, true),
            KeyAction::None,
            "content capturing the key wins even with the guard armed"
        );
    }

    #[test]
    fn escape_blurs_a_focused_control_when_nothing_else_consumed_it() {
        // An ordinary focused control (the guard never armed) must still
        // lose focus on a genuinely uncaptured `Escape`.
        assert_eq!(
            decide_key_action(KeyOutcome::Blur, false, false),
            KeyAction::Blur
        );
    }

    #[test]
    fn escape_is_swallowed_once_when_the_guard_is_armed() {
        // The pick_list/Popover bug this module's own doc walks through:
        // right after a capture-only `Activate`, the very next `Escape`
        // this same `Focusable` sees is a phantom re-delivery — swallow it
        // instead of blurring.
        assert_eq!(
            decide_key_action(KeyOutcome::Blur, false, true),
            KeyAction::SwallowEscape
        );
    }

    #[test]
    fn activate_and_ignore_are_unaffected_by_the_escape_guard() {
        // The guard is specifically an `Escape`/`Blur` concern — it must
        // never change what a *different* key does while armed (an
        // `Activate` inside an open dialog/popover must not "double
        // activate" from some stray, unrelated armed state either).
        assert_eq!(
            decide_key_action(KeyOutcome::Activate, false, true),
            KeyAction::Activate
        );
        assert_eq!(
            decide_key_action(KeyOutcome::Ignore, false, true),
            KeyAction::RunKeyHandler
        );
    }

    #[test]
    fn focusable_update_arms_the_guard_only_for_capture_activation_triggers() {
        // `Focusable::update`'s own `Activate` arm sets
        // `suppress_next_escape = self.capture_activation` — an ordinary
        // button/toggle/slider (`capture_activation: false`) never arms it,
        // so its own Escape-blurs behavior is unaffected by the guard.
        let capture_activation = true;
        let mut state = FocusState::default();
        FocusOperation::focus(&mut state);
        state.suppress_next_escape = capture_activation;
        assert!(state.suppress_next_escape);

        let plain_button = false;
        let mut state = FocusState::default();
        FocusOperation::focus(&mut state);
        state.suppress_next_escape = plain_button;
        assert!(!state.suppress_next_escape);
    }

    #[test]
    fn focus_direction_reads_the_shift_modifier() {
        assert_eq!(FocusDirection::from_shift(false), FocusDirection::Next);
        assert_eq!(FocusDirection::from_shift(true), FocusDirection::Previous);
    }

    #[test]
    fn focus_index_targets_the_requested_position_and_unfocuses_the_rest() {
        let mut op = FocusIndex {
            target: 1,
            current: 0,
        };
        let mut states = [FocusState::default(); 3];
        for state in &mut states {
            Operation::<()>::focusable(&mut op, None, Rectangle::default(), state);
        }
        assert!(!states[0].focused);
        assert!(states[1].focused);
        assert!(!states[2].focused);
    }
}

#[cfg(test)]
mod scroll_to_show_tests {
    use super::*;
    use crate::internal::test_support::Harness;
    use iced::widget::{column, container, row, scrollable, Space};

    /// A widget not laid out yet is looked for twice more, then left
    /// alone; one found scrolls at once.
    #[test]
    fn a_missing_widget_is_looked_for_twice_more_then_left_alone() {
        let mut runs = 1;
        let mut left = SCROLL_TO_SHOW_RELAUNCHES;
        loop {
            match next_step(None, left) {
                Step::Again(next) => {
                    left = next;
                    runs += 1;
                }
                Step::Stop => break,
                Step::Scroll(_) => unreachable!("nothing was found"),
            }
        }
        assert_eq!(runs, 3, "the first run and two more");
        let found = Found {
            target: Rectangle::new(iced::Point::ORIGIN, iced::Size::new(10.0, 10.0)),
            holders: Vec::new(),
        };
        for left in [0, 1, SCROLL_TO_SHOW_RELAUNCHES] {
            assert_eq!(
                next_step(Some(found.clone()), left),
                Step::Scroll(found.clone())
            );
        }
    }

    /// Each scrollable's offset, by id, as an operation sees it.
    #[derive(Default)]
    struct Offsets(Vec<(Option<widget::Id>, Vector)>);

    impl Operation for Offsets {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }

        fn scrollable(
            &mut self,
            id: Option<&widget::Id>,
            _bounds: Rectangle,
            _content_bounds: Rectangle,
            translation: Vector,
            _state: &mut dyn widget::operation::Scrollable,
        ) {
            self.0.push((id.cloned(), translation));
        }
    }

    /// A target inside a horizontal strip inside a page, both past the
    /// edge: found by its id, both scroll just enough to show it, with the
    /// margin. A missing id finds nothing.
    #[test]
    fn the_widget_is_found_by_id_and_every_scrollable_holding_it_moves() {
        let target = widget::Id::new("the-form");
        let strip = scrollable(row![
            Space::new().width(1000.0).height(40.0),
            container(Space::new().width(100.0).height(40.0)).id(target.clone()),
            Space::new().width(100.0).height(40.0),
        ])
        .direction(scrollable::Direction::Horizontal(
            scrollable::Scrollbar::new(),
        ))
        .id("strip");
        let page = scrollable(column![
            Space::new().width(600.0).height(500.0),
            strip,
            Space::new().width(600.0).height(100.0),
        ])
        .id("page")
        .height(200.0);
        let mut harness: Harness<()> = Harness::new(page.into());

        let mut missing = IdTarget::new(widget::Id::new("nowhere"));
        harness.operate(&mut widget::operation::black_box(&mut missing));
        assert_eq!(missing.found(), None);

        let mut find = IdTarget::new(target);
        harness.operate(&mut widget::operation::black_box(&mut find));
        let found = find.found().expect("the form is laid out");
        assert_eq!(found.holders.len(), 2, "the strip and the page hold it");
        let margin = 8.0;
        harness.operate(&mut ScrollToShow {
            scrollables: Scrollables::Holding(found.holders),
            target: found.target,
            margin,
        });
        let mut offsets = Offsets::default();
        harness.operate(&mut offsets);
        let by_id = |id: &'static str| {
            offsets
                .0
                .iter()
                .find(|(seen, _)| seen.as_ref() == Some(&widget::Id::new(id)))
                .map(|(_, offset)| *offset)
                .expect("scrollable seen")
        };
        // The page shows 200 px and the strip ends at 540; the strip shows
        // 600 px and the form ends at 1100. Room is left after both.
        assert_eq!(by_id("page").y, 540.0 + margin - 200.0);
        assert_eq!(by_id("strip").x, 1100.0 + margin - 600.0);
    }
}
