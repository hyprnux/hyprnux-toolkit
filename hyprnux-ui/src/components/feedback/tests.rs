//! The feedback module's tests.

use super::alert::alert_frame_style;
use super::*;

#[cfg(test)]
mod modal_focus_tests {
    use super::*;
    use crate::components::focus::Focusable;
    use crate::internal::test_support::renderer;
    use iced::advanced::layout::{self, Layout};
    use iced::advanced::widget::operation::{self, Outcome};
    use iced::advanced::widget::{Operation, Tree};
    use iced::Size;

    fn stop(name: &'static str, theme: &HyprnuxTheme) -> Element<'static, ()> {
        let button = iced::widget::button(Space::new().width(80.0).height(30.0))
            .padding(0)
            .on_press(());
        Focusable::new(button, 4.0, theme)
            .on_activate(())
            .id(iced::widget::Id::new(name))
            .into()
    }

    /// `base` under a dialog with two Tab stops, laid out.
    fn modal(
        base: Element<'static, ()>,
        theme: &HyprnuxTheme,
    ) -> (Element<'static, ()>, Tree, layout::Node) {
        modal_with(base, ModalOptions::default(), theme)
    }

    /// [`modal`] with its veil drawn as `options` says.
    fn modal_with(
        base: Element<'static, ()>,
        options: ModalOptions,
        theme: &HyprnuxTheme,
    ) -> (Element<'static, ()>, Tree, layout::Node) {
        let dialog = iced::widget::row![stop("dialog-0", theme), stop("dialog-1", theme)];
        let mut element = modal_overlay_maybe_with(base, Some(dialog.into()), None, options, theme);
        let mut tree = Tree::new(&element);
        let node = element.as_widget_mut().layout(
            &mut tree,
            &renderer(),
            &layout::Limits::new(Size::ZERO, Size::new(800.0, 600.0)),
        );
        (element, tree, node)
    }

    fn page(theme: &HyprnuxTheme) -> Element<'static, ()> {
        iced::widget::column![stop("page-0", theme), stop("page-1", theme)].into()
    }

    fn tab(shift: bool) -> iced::Event {
        let key = iced::keyboard::Key::Named(iced::keyboard::key::Named::Tab);
        iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: iced::keyboard::key::Physical::Unidentified(
                iced::keyboard::key::NativeCode::Unidentified,
            ),
            location: iced::keyboard::Location::Standard,
            modifiers: if shift {
                iced::keyboard::Modifiers::SHIFT
            } else {
                iced::keyboard::Modifiers::empty()
            },
            text: None,
            repeat: false,
        })
    }

    /// Sends `event`; whether something captured it.
    fn send(
        element: &mut Element<'_, ()>,
        tree: &mut Tree,
        node: &layout::Node,
        event: &iced::Event,
    ) -> bool {
        let mut messages = Vec::new();
        let mut shell = iced::advanced::Shell::new(&mut messages);
        element.as_widget_mut().update(
            tree,
            event,
            Layout::new(node),
            iced::mouse::Cursor::Unavailable,
            &renderer(),
            &mut iced::advanced::clipboard::Null,
            &mut shell,
            &iced::Rectangle::with_size(Size::new(800.0, 600.0)),
        );
        shell.is_event_captured()
    }

    fn run(
        element: &mut Element<'_, ()>,
        tree: &mut Tree,
        node: &layout::Node,
        op: Box<dyn Operation>,
    ) {
        let mut op = op;
        loop {
            element
                .as_widget_mut()
                .operate(tree, Layout::new(node), &renderer(), op.as_mut());
            match op.finish() {
                Outcome::Chain(next) => op = next,
                _ => break,
            }
        }
    }

    /// The id of the focused widget, as the whole tree reports it.
    fn focused(
        element: &mut Element<'_, ()>,
        tree: &mut Tree,
        node: &layout::Node,
    ) -> Option<String> {
        let mut find = operation::focusable::find_focused();
        element.as_widget_mut().operate(
            tree,
            Layout::new(node),
            &renderer(),
            &mut operation::black_box(&mut find),
        );
        match find.finish() {
            Outcome::Some(id) => Some(format!("{id:?}")),
            _ => None,
        }
    }

    /// Tab and Shift+Tab loop inside the dialog, each press
    /// captured (the app's own Tab never runs), never on the page below.
    #[test]
    fn tab_loops_inside_the_dialog() {
        let theme = HyprnuxTheme::new(true);
        let (mut element, mut tree, node) = modal(page(&theme), &theme);
        let mut seen = Vec::new();
        for shift in [false, false, false, true] {
            assert!(
                send(&mut element, &mut tree, &node, &tab(shift)),
                "Tab captured"
            );
            seen.push(focused(&mut element, &mut tree, &node).expect("a stop has focus"));
        }
        assert!(seen.iter().all(|id| id.contains("dialog")), "{seen:?}");
        assert_ne!(seen[0], seen[1]);
        assert_eq!(seen[0], seen[2], "wraps forward");
        assert_eq!(seen[3], seen[1], "wraps back");
    }

    /// The app-level Tab (`focus_next`) does not see the page
    /// either: its widgets are hidden from operations under the dialog.
    #[test]
    fn the_page_offers_no_tab_stop_under_the_dialog() {
        let theme = HyprnuxTheme::new(true);
        let (mut element, mut tree, node) = modal(page(&theme), &theme);
        for _ in 0..5 {
            run(
                &mut element,
                &mut tree,
                &node,
                Box::new(operation::focusable::focus_next::<()>()),
            );
            if let Some(id) = focused(&mut element, &mut tree, &node) {
                assert!(id.contains("dialog"), "{id}");
            }
        }
    }

    /// With no veil, Tab still loops inside the dialog and the page still offers no Tab stop.
    #[test]
    fn no_veil_keeps_tab_in_the_dialog() {
        let theme = HyprnuxTheme::new(true);
        let options = ModalOptions::with_veil(Veil::None);
        let (mut element, mut tree, node) = modal_with(page(&theme), options, &theme);
        let mut seen = Vec::new();
        for shift in [false, false, false, true] {
            assert!(send(&mut element, &mut tree, &node, &tab(shift)));
            seen.push(focused(&mut element, &mut tree, &node).expect("a stop has focus"));
        }
        assert!(seen.iter().all(|id| id.contains("dialog")), "{seen:?}");
        assert_eq!(seen[0], seen[2], "wraps forward");
        assert_eq!(seen[3], seen[1], "wraps back");

        let (mut element, mut tree, node) = modal_with(page(&theme), options, &theme);
        for _ in 0..5 {
            run(
                &mut element,
                &mut tree,
                &node,
                Box::new(operation::focusable::focus_next::<()>()),
            );
            if let Some(id) = focused(&mut element, &mut tree, &node) {
                assert!(id.contains("dialog"), "{id}");
            }
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    enum Press {
        Dismiss,
        Page,
    }

    /// With no veil, a press outside the dialog dismisses (as over the glass veil) and never
    /// reaches the page; a press on the dialog does not dismiss.
    #[test]
    fn no_veil_dismisses_on_an_outside_press_and_blocks_the_page() {
        let theme = HyprnuxTheme::new(true);
        let page: Element<'static, Press> =
            iced::widget::button(Space::new().width(Length::Fill).height(Length::Fill))
                .on_press(Press::Page)
                .width(Length::Fill)
                .height(Length::Fill)
                .into();
        let dialog: Element<'static, Press> =
            iced::widget::container(Space::new().width(200.0).height(100.0)).into();
        let mut element = modal_overlay_maybe_with(
            page,
            Some(dialog),
            Some(Press::Dismiss),
            ModalOptions::with_veil(Veil::None),
            &theme,
        );
        let mut tree = Tree::new(&element);
        let viewport = iced::Rectangle::with_size(Size::new(800.0, 600.0));
        let node = element.as_widget_mut().layout(
            &mut tree,
            &renderer(),
            &layout::Limits::new(Size::ZERO, viewport.size()),
        );
        let press =
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left));
        let mut press_at = |x: f32, y: f32| {
            let mut messages = Vec::new();
            element.as_widget_mut().update(
                &mut tree,
                &press,
                Layout::new(&node),
                iced::mouse::Cursor::Available(iced::Point::new(x, y)),
                &renderer(),
                &mut iced::advanced::clipboard::Null,
                &mut iced::advanced::Shell::new(&mut messages),
                &viewport,
            );
            messages
        };
        assert_eq!(press_at(20.0, 20.0), [Press::Dismiss], "outside the dialog");
        assert_eq!(press_at(400.0, 300.0), [], "on the dialog");
    }

    /// Records the keyboard events that reach it.
    struct KeyLog {
        seen: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl iced::advanced::Widget<(), iced::Theme, iced::Renderer> for KeyLog {
        fn size(&self) -> Size<Length> {
            Size::new(Length::Fill, Length::Fill)
        }

        fn layout(
            &mut self,
            _tree: &mut Tree,
            _renderer: &iced::Renderer,
            limits: &layout::Limits,
        ) -> layout::Node {
            layout::Node::new(limits.max())
        }

        fn draw(
            &self,
            _tree: &Tree,
            _renderer: &mut iced::Renderer,
            _theme: &iced::Theme,
            _style: &iced::advanced::renderer::Style,
            _layout: Layout<'_>,
            _cursor: iced::mouse::Cursor,
            _viewport: &iced::Rectangle,
        ) {
        }

        fn update(
            &mut self,
            _tree: &mut Tree,
            event: &iced::Event,
            _layout: Layout<'_>,
            _cursor: iced::mouse::Cursor,
            _renderer: &iced::Renderer,
            _clipboard: &mut dyn iced::advanced::Clipboard,
            _shell: &mut iced::advanced::Shell<'_, ()>,
            _viewport: &iced::Rectangle,
        ) {
            if let iced::Event::Keyboard(key) = event {
                let name = match key {
                    iced::keyboard::Event::KeyPressed { .. } => "pressed",
                    iced::keyboard::Event::KeyReleased { .. } => "released",
                    iced::keyboard::Event::ModifiersChanged(_) => "modifiers",
                };
                self.seen.lock().unwrap().push(name.to_string());
            }
        }
    }

    /// Under a dialog the page gets no key press, but still every
    /// release and modifier change, so no key state goes stale.
    #[test]
    fn releases_and_modifiers_still_reach_the_page() {
        let theme = HyprnuxTheme::new(true);
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let page: Element<'static, ()> = Element::new(KeyLog { seen: seen.clone() });
        let (mut element, mut tree, node) = modal(page, &theme);
        let key = iced::keyboard::Key::Named(iced::keyboard::key::Named::Shift);
        send(&mut element, &mut tree, &node, &tab(false));
        send(
            &mut element,
            &mut tree,
            &node,
            &iced::Event::Keyboard(iced::keyboard::Event::KeyReleased {
                key: key.clone(),
                modified_key: key,
                physical_key: iced::keyboard::key::Physical::Unidentified(
                    iced::keyboard::key::NativeCode::Unidentified,
                ),
                location: iced::keyboard::Location::Left,
                modifiers: iced::keyboard::Modifiers::empty(),
            }),
        );
        send(
            &mut element,
            &mut tree,
            &node,
            &iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(
                iced::keyboard::Modifiers::empty(),
            )),
        );
        assert_eq!(*seen.lock().unwrap(), ["released", "modifiers"]);
    }

    /// A side sheet under a dialog doesn't take Tab behind the
    /// scrim: the key never reaches the page, the dialog keeps it.
    #[test]
    fn a_side_sheet_under_a_dialog_gets_no_key() {
        let theme = HyprnuxTheme::new(true);
        let sheet = crate::components::side_sheet::side_sheet(
            Space::new().width(Length::Fill).height(Length::Fill),
            true,
            stop("sheet-0", &theme),
            (),
            Default::default(),
            &theme,
        );
        let (mut element, mut tree, node) = modal(sheet, &theme);
        send(&mut element, &mut tree, &node, &tab(false));
        let focus = focused(&mut element, &mut tree, &node).expect("a stop has focus");
        assert!(
            focus.contains("dialog"),
            "the sheet took Tab behind the scrim: {focus}"
        );
    }

    /// A menu the page opened just before a dialog appears. iced
    /// gives an overlay every event before the widgets and draws it over
    /// the whole window, where a click on it picked an option behind the
    /// scrim. The page hands it out no more while the dialog is open, and
    /// again once it closes.
    #[test]
    fn a_page_menu_open_when_the_dialog_appears_hides_under_it() {
        let theme = HyprnuxTheme::new(true);
        let view = |open: bool| -> Element<'static, ()> {
            let menu: Element<'static, ()> =
                iced::widget::pick_list(["One", "Two"], None::<&str>, |_| ())
                    .width(200.0)
                    .into();
            let dialog = open.then(|| stop("dialog-0", &theme));
            modal_overlay_maybe(menu, dialog, None, &theme)
        };
        let viewport = iced::Rectangle::with_size(Size::new(800.0, 600.0));
        let limits = layout::Limits::new(Size::ZERO, viewport.size());
        let over = iced::mouse::Cursor::Available(iced::Point::new(20.0, 10.0));
        let press =
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left));

        // The page alone: a click opens the menu.
        let mut closed = view(false);
        let mut tree = Tree::new(&closed);
        let node = closed
            .as_widget_mut()
            .layout(&mut tree, &renderer(), &limits);
        let mut messages = Vec::new();
        closed.as_widget_mut().update(
            &mut tree,
            &press,
            Layout::new(&node),
            over,
            &renderer(),
            &mut iced::advanced::clipboard::Null,
            &mut iced::advanced::Shell::new(&mut messages),
            &viewport,
        );
        assert!(
            closed
                .as_widget_mut()
                .overlay(
                    &mut tree,
                    Layout::new(&node),
                    &renderer(),
                    &viewport,
                    iced::Vector::ZERO
                )
                .is_some(),
            "the click opened the menu"
        );

        // The dialog appears over it.
        let mut open = view(true);
        open.as_widget().diff(&mut tree);
        let node = open.as_widget_mut().layout(&mut tree, &renderer(), &limits);
        assert!(
            open.as_widget_mut()
                .overlay(
                    &mut tree,
                    Layout::new(&node),
                    &renderer(),
                    &viewport,
                    iced::Vector::ZERO
                )
                .is_none(),
            "the page's menu still shows over the dialog"
        );

        // Closed again: the menu, still open, is back.
        let mut closed = view(false);
        closed.as_widget().diff(&mut tree);
        let node = closed
            .as_widget_mut()
            .layout(&mut tree, &renderer(), &limits);
        assert!(closed
            .as_widget_mut()
            .overlay(
                &mut tree,
                Layout::new(&node),
                &renderer(),
                &viewport,
                iced::Vector::ZERO
            )
            .is_some());
    }
}

#[cfg(test)]
mod alert_and_overlay_tests {
    use super::*;

    /// Every alert sits on a banner of its variant's colour, at
    /// the token's alpha for the mode, with the medium radius.
    #[test]
    fn an_alert_sits_on_a_banner_of_its_colour() {
        for (dark, alpha) in [
            (true, ALERT_FILL_ALPHA_DARK),
            (false, ALERT_FILL_ALPHA_LIGHT),
        ] {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            let color = theme.colors().warning;
            let style = alert_frame_style(color, &theme);
            assert_eq!(
                style.background,
                Some(Color { a: alpha, ..color }.into()),
                "dark {dark}"
            );
            assert_eq!(style.border.radius, theme.radii().medium.into());
        }
    }
    use iced::advanced::widget::Tree;

    /// A base with state of its own, so its tree node has a real tag.
    fn base<'a>() -> Element<'a, ()> {
        iced::widget::scrollable(Space::new()).into()
    }

    /// The full-window `dialog` wrapper draws nothing behind its panel: no quad covers the
    /// window, so the page under it is never greyed or darkened.
    #[test]
    fn the_dialog_wrapper_draws_no_scrim() {
        for dark in [true, false] {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            let wrapper: Element<'static, ()> = dialog(
                Space::new()
                    .width(Length::Fixed(10.0))
                    .height(Length::Fixed(10.0)),
                300.0,
                &theme,
            );
            let drawn =
                crate::render_golden::record(wrapper, iced::Size::new(800.0, 600.0), &theme);
            assert!(!drawn.contains("quad 0,0 800x600"), "{drawn}");
        }
    }

    /// By default a modal draws no veil: the page behind a dialog is never blurred, greyed or
    /// darkened. The default panel is the small look's glass, the backdrop's alpha not kept.
    #[test]
    fn by_default_a_modal_draws_no_veil() {
        assert_eq!(ModalOptions::default().veil, Veil::None);
        assert!(!ModalOptions::default().keep_backdrop_alpha);
        for dark in [true, false] {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            assert_eq!(
                super::modal::veil_preset(ModalOptions::default(), &theme),
                None
            );
            assert_eq!(
                super::dialog::panel_preset(DialogOptions::default(), &theme),
                theme
                    .glass(Role::Dialog)
                    .with_corner_radius(theme.radii_for(SurfaceLevel::Thick))
            );
            assert!(!theme.glass(Role::Scrim).keep_backdrop_alpha);
            assert!(!theme.glass(Role::Dialog).keep_backdrop_alpha);
        }
    }

    /// The opt-in options: the blurring veil and the named panel keep the backdrop's alpha
    /// whatever their flag says, the flag forces it on the glass veil, and no veil draws
    /// nothing.
    #[test]
    fn opt_in_options_keep_the_backdrop_alpha() {
        let theme = HyprnuxTheme::new(true);
        let veil = |veil, keep_backdrop_alpha| {
            super::modal::veil_preset(
                ModalOptions {
                    veil,
                    keep_backdrop_alpha,
                },
                &theme,
            )
        };
        let blur = theme.dialog_veil_glass().with_keep_backdrop_alpha(true);
        assert_eq!(veil(Veil::Blur, false), Some(blur));
        assert_eq!(veil(Veil::Blur, true), Some(blur));
        assert_eq!(veil(Veil::None, true), None);
        assert_eq!(
            veil(Veil::Glass, true),
            Some(theme.glass(Role::Scrim).with_keep_backdrop_alpha(true))
        );
        assert_eq!(ModalOptions::with_veil(Veil::Blur).veil, Veil::Blur);
        assert!(!ModalOptions::with_veil(Veil::None).keep_backdrop_alpha);

        let radius = theme.radii_for(SurfaceLevel::Thick);
        let panel = |material, keep_backdrop_alpha| {
            super::dialog::panel_preset(
                DialogOptions {
                    material,
                    keep_backdrop_alpha,
                },
                &theme,
            )
        };
        let named = theme
            .dialog_glass()
            .with_corner_radius(radius)
            .with_keep_backdrop_alpha(true);
        assert_eq!(panel(DialogMaterial::Named, false), named);
        assert_eq!(panel(DialogMaterial::Named, true), named);
        assert_eq!(
            super::dialog::panel_preset(DialogOptions::named(), &theme),
            named
        );
        assert_eq!(
            panel(DialogMaterial::Small, true),
            theme
                .glass(Role::Dialog)
                .with_corner_radius(radius)
                .with_keep_backdrop_alpha(true)
        );
    }

    #[test]
    fn modal_overlay_maybe_keeps_the_base_in_the_same_tree_open_or_closed() {
        let theme = HyprnuxTheme::new(true);
        let closed = modal_overlay_maybe(base(), None, None, &theme);
        let open = modal_overlay_maybe(base(), Some(Space::new().into()), Some(()), &theme);
        let (closed, open) = (Tree::new(&closed), Tree::new(&open));

        // Same root (the focus watch) around the same stack, same
        // layer count, and the base at layer 0 with the same tag: iced's
        // diff keeps its state (scroll, focus).
        assert_eq!(closed.tag, open.tag);
        let (closed, open) = (&closed.children[0], &open.children[0]);
        assert_eq!(closed.tag, open.tag);
        assert_eq!(closed.children.len(), open.children.len());
        assert_eq!(closed.children[0].tag, open.children[0].tag);
        assert_eq!(closed.children[0].tag, Tree::new(base()).tag);
    }
}
