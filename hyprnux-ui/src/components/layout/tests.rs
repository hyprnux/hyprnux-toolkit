//! The layout module's tests.

use super::app_shell::stack_overlay;
use super::sidebars::{brand_below_band, brand_row_height, rail_hairline_top};
use super::*;

#[cfg(test)]
mod layout_tests {
    use super::*;
    use iced::advanced::widget::Tree;

    /// A tinted tile's icon reads on it (3:1, an icon's floor) for vivid,
    /// pale, dark and grey tints, in both modes.
    #[test]
    fn a_tinted_tile_icon_reads_on_its_tile() {
        use crate::contrast::contrast_ratio;
        let tints = [
            Color::from_rgb8(0x2F, 0x80, 0xED),
            Color::from_rgb8(0xF2, 0xC9, 0x4C),
            Color::from_rgb8(0xF5, 0xF5, 0xF5),
            Color::from_rgb8(0x10, 0x10, 0x12),
            Color::from_rgb8(0x82, 0x82, 0x82),
            Color::from_rgba8(0xEB, 0x57, 0x57, 0.4),
        ];
        for dark in [true, false] {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            for tint in tints {
                let (fill, ink) = crate::tint::tile_colors(tint, &theme);
                assert_eq!(fill.a, 1.0, "opaque");
                let ratio = contrast_ratio(ink, fill);
                assert!(ratio >= 3.0, "{ratio} for {tint:?} (dark {dark})");
            }
        }
    }

    /// The top row keeps only what sits in it. Hidden title: the
    /// controls' band for dots or the menu in the left corner, else a thin
    /// band, also when `Auto` hides the controls of a tiled window.
    #[test]
    fn the_sidebar_top_row_keeps_only_what_sits_in_it() {
        use crate::components::window_chrome::{
            window_controls_leading_width, ChromeState, ChromeStyle, ChromeVisibility,
        };
        let height = |theme: &HyprnuxTheme| {
            let leading = window_controls_leading_width(theme);
            brand_row_height(theme, theme.chrome_config().show_title, leading)
        };
        let mut theme = HyprnuxTheme::new(true);
        let (title_row, band, thin) = (
            theme.sizing().title_bar_height,
            theme.sizing().chrome_band,
            theme.spacing().sm,
        );
        theme.set_window_controls(ChromeVisibility::Always);
        theme.set_chrome_style(ChromeStyle::Dots);
        theme.set_chrome_side(WindowControlsSide::Left);
        theme.set_show_window_title(true);
        assert_eq!(height(&theme), title_row, "the title keeps its row");
        theme.set_show_window_title(false);
        assert_eq!(height(&theme), band, "the dots keep their band");
        theme.set_chrome_style(ChromeStyle::Menu);
        assert_eq!(height(&theme), band, "so does the menu");
        theme.set_chrome_side(WindowControlsSide::Right);
        assert_eq!(height(&theme), thin, "nothing on the left");
        theme.set_chrome_style(ChromeStyle::Handle);
        theme.set_chrome_side(WindowControlsSide::Left);
        assert_eq!(height(&theme), thin, "the handle floats over the nav");
        theme.set_chrome_style(ChromeStyle::Dots);
        theme.set_window_controls(ChromeVisibility::Auto);
        assert_eq!(height(&theme), band, "unknown state: the floating room");
        theme.set_window_state(ChromeState::default());
        assert_eq!(height(&theme), thin, "Auto hides them on a tiled window");
        theme.set_window_state(ChromeState {
            floating: true,
            ..ChromeState::default()
        });
        assert_eq!(height(&theme), band, "and shows them floating");
    }

    /// A rail's hairline beside a sidebar starts under the top row while
    /// the controls sit in the left corner, so it never runs behind them,
    /// and at the top otherwise.
    #[test]
    fn a_rail_hairline_starts_under_the_left_controls() {
        use crate::components::window_chrome::{ChromeStyle, ChromeVisibility};
        let mut theme = HyprnuxTheme::new(true);
        let (title_row, band) = (theme.sizing().title_bar_height, theme.sizing().chrome_band);
        theme.set_window_controls(ChromeVisibility::Always);
        theme.set_chrome_style(ChromeStyle::Dots);
        theme.set_chrome_side(WindowControlsSide::Left);
        theme.set_show_window_title(false);
        assert_eq!(rail_hairline_top(&theme), band, "under the dots' band");
        theme.set_show_window_title(true);
        assert_eq!(rail_hairline_top(&theme), title_row, "under the title row");
        theme.set_chrome_side(WindowControlsSide::Right);
        assert_eq!(rail_hairline_top(&theme), 0.0, "nothing on the left");
        theme.set_chrome_side(WindowControlsSide::Left);
        theme.set_window_controls(ChromeVisibility::Hidden);
        assert_eq!(rail_hairline_top(&theme), 0.0, "no controls");
    }

    /// Beside the dots in the left corner, the title is centered on
    /// the dots' own center line, at every text size.
    #[test]
    fn the_brand_title_shares_the_left_controls_center_line() {
        let mut theme = HyprnuxTheme::new(true);
        theme.set_chrome_style(crate::components::window_chrome::ChromeStyle::Dots);
        theme.set_chrome_side(WindowControlsSide::Left);
        for scale in [1.0, 1.5, 2.0] {
            let prefs = crate::appearance::FontPrefs {
                scale,
                ..Default::default()
            };
            theme.set_fonts(&prefs);
            let leading = crate::components::window_chrome::window_controls_leading_width(&theme);
            assert!(leading > 0.0);
            let sizing = theme.sizing();
            let title_center = (sizing.title_bar_height - brand_below_band(&theme, leading)) / 2.0;
            assert_eq!(title_center, sizing.chrome_band / 2.0, "text scale {scale}");
        }
        assert_eq!(brand_below_band(&theme, 0.0), 0.0);
    }

    /// Showing or hiding the controls keeps `base` at the same tree
    /// position, so a style or side switch keeps `base`'s widget state.
    #[test]
    fn stack_overlay_keeps_base_at_the_same_tree_position() {
        let tree_for = |shown: bool| {
            let base: Element<'_, ()> = iced::widget::scrollable(iced::widget::Space::new()).into();
            let overlay = shown.then(|| Element::from(iced::widget::Space::new()));
            Tree::new(stack_overlay(base, overlay).as_widget())
        };
        let without = tree_for(false);
        let with = tree_for(true);

        assert_eq!(without.tag, with.tag);
        assert_eq!(without.children[0].tag, with.children[0].tag);
        assert_eq!(without.children.len(), 1);
        assert_eq!(with.children.len(), 2);
    }

    /// Pressing a `page_with` page's title sends `on_drag` when it is set,
    /// whatever the other options, and nothing otherwise.
    #[test]
    fn a_page_title_drags_the_window_only_with_on_drag() {
        #[derive(Debug, Clone, PartialEq)]
        struct Drag;
        let theme = HyprnuxTheme::new(false);
        let press_title = |options: PageOptions<'_, Drag>| {
            let page = page_with("Title", iced::widget::Space::new(), options, &theme);
            let mut ui = iced_test::Simulator::with_size(
                iced::Settings::default(),
                iced::Size::new(1100.0, 700.0),
                page,
            );
            let _ = ui.click("Title");
            ui.into_messages().any(|message| message == Drag)
        };

        assert!(press_title(PageOptions {
            on_drag: Some(Drag),
            ..PageOptions::default()
        }));
        assert!(press_title(PageOptions {
            wide: true,
            actions: Some(iced::widget::Space::new().into()),
            on_drag: Some(Drag),
            id: Some(iced::widget::Id::new("page")),
        }));
        assert!(!press_title(PageOptions::default()));
        assert!(!press_title(PageOptions {
            wide: true,
            actions: Some(iced::widget::Space::new().into()),
            ..PageOptions::default()
        }));
    }

    /// What a rail entry's operations see: its texts, and whether a line
    /// inside was cut.
    #[derive(Default)]
    struct Seen {
        texts: Vec<String>,
        cut: bool,
    }

    impl iced::advanced::widget::Operation for Seen {
        fn traverse(
            &mut self,
            operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation),
        ) {
            operate(self);
        }

        // font-scan-allow: `Operation::text`, the text handed to operations, not a text widget.
        fn text(&mut self, _id: Option<&iced::widget::Id>, _bounds: iced::Rectangle, text: &str) {
            self.texts.push(text.to_string());
        }

        fn custom(
            &mut self,
            _id: Option<&iced::widget::Id>,
            _bounds: iced::Rectangle,
            state: &mut dyn std::any::Any,
        ) {
            if let Some(crate::internal::one_line::WasCut(cut)) = state.downcast_ref() {
                self.cut |= cut;
            }
        }
    }

    /// `entry` in a rail's column, `width` px wide: its size, and what its
    /// operations see.
    fn rail_entry(mut entry: Element<'static, ()>, width: f32) -> (iced::Size, Seen) {
        use iced::advanced::layout::{Layout, Limits};
        crate::fonts::load_vendored_for_tests();
        let renderer = crate::internal::test_support::renderer();
        let mut tree = Tree::new(&entry);
        let node = entry.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &Limits::new(iced::Size::ZERO, iced::Size::new(width, 400.0)),
        );
        let mut seen = Seen::default();
        entry
            .as_widget_mut()
            .operate(&mut tree, Layout::new(&node), &renderer, &mut seen);
        (node.size(), seen)
    }

    /// A plain rail entry is `nav_rail_item_width` wide whatever its room,
    /// and its label wraps: a name too long for one line is never cut and
    /// makes the entry taller.
    #[test]
    fn a_plain_rail_label_wraps_in_its_fixed_width() {
        let theme = HyprnuxTheme::new(true);
        let width = theme.sizing().sidebar_rail_width_wide;
        let (short, seen) = rail_entry(
            nav_item_rail(IconName::Palette, "Perso", true, (), &theme),
            width,
        );
        assert_eq!(short.width, theme.sizing().nav_rail_item_width);
        assert!(seen.texts.iter().any(|text| text == "Perso"));
        let long = "Synchronisation Nébuleuse";
        let (wrapped, seen) = rail_entry(
            nav_item_rail(IconName::Palette, long, false, (), &theme),
            width,
        );
        assert!(!seen.cut, "a plain label is never cut");
        assert!(seen.texts.iter().any(|text| text == long));
        assert!(wrapped.height > short.height, "the long name wraps");
    }

    /// With `cut_label`, a rail label is one line: a name too long for the
    /// entry is cut with "…" (its whole text still what operations see), a
    /// short one is not, and both entries are one height, open or not, with
    /// a rich tooltip or a dot or without. With `fill`, the entry takes its
    /// room.
    #[test]
    fn a_cut_rail_label_is_one_line_and_every_entry_is_one_height() {
        let theme = HyprnuxTheme::new(true);
        let width = theme.sizing().sidebar_rail_width_wide - 2.0 * theme.spacing().xs;
        let long = "Synchronisation Nébuleuse";
        let opted = NavRailOptions {
            cut_label: true,
            accent_active: true,
            fill: true,
            ..NavRailOptions::default()
        };
        let (short_size, short) = rail_entry(
            nav_item_rail_with(IconName::Palette, "Perso", true, opted.clone(), (), &theme),
            width,
        );
        assert!(!short.cut, "a short name fits");
        assert!(short.texts.iter().any(|text| text == "Perso"));
        assert_eq!(short_size.width, width, "a filling entry takes its room");

        let tile = crate::components::ItemIcon::Initial(long.into());
        let options = NavRailOptions {
            badge: Some(NavBadge::Dot(crate::tokens::colors::SemanticColor::Warning)),
            tooltip: Some(
                crate::components::RichTooltip::new(long).detail("Publisher: com.nebuleuse"),
            ),
            ..opted
        };
        let (long_size, cut) = rail_entry(
            nav_item_rail_with(tile, long, false, options, (), &theme),
            width,
        );
        assert!(cut.cut, "a long name is cut");
        assert!(cut.texts.iter().any(|text| text == long), "{:?}", cut.texts);
        assert_eq!(
            long_size.height, short_size.height,
            "one height for every entry"
        );
    }

    /// A highlighted entry draws its rich tooltip open, without a pointer;
    /// a plain one opens none.
    #[test]
    fn a_highlighted_rail_entry_opens_its_tooltip() {
        use iced::advanced::layout::{Layout, Limits};
        crate::fonts::load_vendored_for_tests();
        let theme = HyprnuxTheme::new(true);
        let renderer = crate::internal::test_support::renderer();
        let open = |highlighted: bool| {
            let options = NavRailOptions {
                tooltip: Some(crate::components::RichTooltip::new("Personnalisation")),
                highlighted,
                ..NavRailOptions::default()
            };
            let mut entry: Element<'static, ()> =
                nav_item_rail_with(IconName::Palette, "Perso", false, options, (), &theme);
            let mut tree = Tree::new(&entry);
            let node = entry.as_widget_mut().layout(
                &mut tree,
                &renderer,
                &Limits::new(iced::Size::ZERO, iced::Size::new(64.0, 400.0)),
            );
            let shown = entry
                .as_widget_mut()
                .overlay(
                    &mut tree,
                    Layout::new(&node),
                    &renderer,
                    &iced::Rectangle::with_size(iced::Size::new(1100.0, 750.0)),
                    iced::Vector::ZERO,
                )
                .is_some();
            shown
        };
        assert!(open(true));
        assert!(!open(false));
    }

    /// In a `sidebar_rail_with` with `keys`, Down and Up walk the entries,
    /// Home and End go to their ends, never into the bottom items; arrows on
    /// a bottom item are not the rail's. A plain `sidebar_rail` takes no key.
    #[test]
    fn the_rail_arrows_walk_its_entries_only_when_asked() {
        use crate::components::focus::{focusable, FindFocusSlot, FocusIndex};
        use crate::internal::test_support::{key, Harness};
        use iced::keyboard::key::Named;
        let theme = HyprnuxTheme::new(true);
        let rail = |keys: bool| {
            let entries = (0..3)
                .map(|i| nav_item_rail(IconName::Gear, "Page", i == 0, i, &theme))
                .collect();
            let bottom = vec![focusable(
                iced::widget::Space::new().width(32.0).height(32.0),
                Some(9usize),
                4.0,
                &theme,
            )];
            let options = SidebarRailOptions {
                keys,
                ..SidebarRailOptions::default()
            };
            let rail = if keys {
                sidebar_rail_with(
                    Some(IconName::Gear),
                    entries,
                    bottom,
                    None,
                    99,
                    options,
                    &theme,
                )
            } else {
                sidebar_rail(IconName::Gear, entries, bottom, None, 99usize, &theme)
            };
            Harness::new(rail)
        };
        let focused = |rail: &mut Harness<usize>| {
            let mut slot = FindFocusSlot::default();
            rail.operate(&mut slot);
            slot.found.map(|found| found.index)
        };

        let mut plain = rail(false);
        plain.operate(&mut FocusIndex::new(0));
        plain.press(key(Named::ArrowDown));
        assert_eq!(focused(&mut plain), Some(0), "a plain rail takes no key");

        let mut rail = rail(true);
        rail.operate(&mut FocusIndex::new(0));
        rail.press(key(Named::ArrowDown));
        assert_eq!(focused(&mut rail), Some(1));
        rail.press(key(Named::End));
        assert_eq!(focused(&mut rail), Some(2));
        rail.press(key(Named::ArrowDown));
        assert_eq!(focused(&mut rail), Some(2), "never into the bottom items");
        rail.press(key(Named::Home));
        assert_eq!(focused(&mut rail), Some(0));
        rail.operate(&mut FocusIndex::new(3));
        rail.press(key(Named::ArrowUp));
        assert_eq!(
            focused(&mut rail),
            Some(3),
            "a bottom item is not the rail's"
        );
    }

    /// The width option sets the rail's width; without it, the token's.
    #[test]
    fn the_rail_takes_its_width_from_the_option_or_the_token() {
        use iced::advanced::layout::Limits;
        let theme = HyprnuxTheme::new(true);
        let renderer = crate::internal::test_support::renderer();
        let width = |options: SidebarRailOptions| {
            let mut rail: Element<'static, ()> =
                sidebar_rail_with(None, Vec::new(), Vec::new(), None, (), options, &theme);
            let mut tree = Tree::new(&rail);
            rail.as_widget_mut()
                .layout(
                    &mut tree,
                    &renderer,
                    &Limits::new(iced::Size::ZERO, iced::Size::new(600.0, 400.0)),
                )
                .size()
                .width
        };
        assert_eq!(
            width(SidebarRailOptions::default()),
            theme.sizing().sidebar_rail_width
        );
        assert_eq!(
            width(SidebarRailOptions {
                wide: true,
                ..SidebarRailOptions::default()
            }),
            theme.sizing().sidebar_rail_width_wide
        );
        assert_eq!(
            width(SidebarRailOptions {
                fill: true,
                keys: true,
                ..SidebarRailOptions::default()
            }),
            theme.sizing().sidebar_rail_width,
            "filling the rail keeps its width"
        );
    }

    /// A rail and a sidebar in one slab keep their own widths, with the
    /// slab or without.
    #[test]
    fn a_rail_beside_a_sidebar_keeps_both_widths() {
        use iced::advanced::layout::Limits;
        let theme = HyprnuxTheme::new(true);
        let renderer = crate::internal::test_support::renderer();
        let rail_width = theme.sizing().sidebar_rail_width_wide;
        for background in [Some(RecessStyle::Tint), None] {
            let rail = sidebar_rail_with(
                None,
                Vec::new(),
                Vec::new(),
                None,
                (),
                SidebarRailOptions {
                    wide: true,
                    fill: true,
                    keys: true,
                },
                &theme,
            );
            let side =
                sidebar_draggable("Settings", None, Vec::new(), Vec::new(), None, (), &theme);
            let mut slab: Element<'static, ()> = sidebar_with_rail(rail, side, background, &theme);
            let mut tree = Tree::new(&slab);
            let node = slab.as_widget_mut().layout(
                &mut tree,
                &renderer,
                &Limits::new(iced::Size::ZERO, iced::Size::new(1100.0, 750.0)),
            );
            assert_eq!(
                node.size().width,
                rail_width + theme.sizing().sidebar_width,
                "{background:?}"
            );
        }
    }

    /// The bounds of the containers an operation meets, by id.
    #[derive(Default)]
    struct Containers(Vec<(iced::widget::Id, iced::Rectangle)>);

    impl iced::advanced::widget::Operation for Containers {
        fn traverse(
            &mut self,
            operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation),
        ) {
            operate(self);
        }

        fn container(&mut self, id: Option<&iced::widget::Id>, bounds: iced::Rectangle) {
            if let Some(id) = id {
                self.0.push((id.clone(), bounds));
            }
        }
    }

    /// With no sidebar, the content is the whole window: flush with every
    /// edge in `Flush`, inset by the gutter on every side in `Card` and
    /// `Panels`; the controls' layer takes no room from it.
    #[test]
    fn the_shell_without_sidebar_gives_its_content_the_whole_window() {
        use iced::advanced::layout::{Layout, Limits};
        let theme = HyprnuxTheme::new(true);
        let renderer = crate::internal::test_support::renderer();
        let room = iced::Size::new(1100.0, 750.0);
        let content_id = iced::widget::Id::new("content");
        let gutter = theme.spacing().xs;
        for composition in [
            ShellComposition::Flush,
            ShellComposition::Card,
            ShellComposition::Panels,
        ] {
            for controls in [false, true] {
                let content = container(Space::new())
                    .id(content_id.clone())
                    .width(Length::Fill)
                    .height(Length::Fill);
                let overlay = controls.then(|| {
                    Element::from(
                        Space::new()
                            .width(Length::Fill)
                            .height(theme.sizing().title_bar_height),
                    )
                });
                let mut shell: Element<'static, ()> =
                    app_shell_without_sidebar(composition, content, overlay, &theme);
                let mut tree = Tree::new(&shell);
                let node = shell.as_widget_mut().layout(
                    &mut tree,
                    &renderer,
                    &Limits::new(iced::Size::ZERO, room),
                );
                assert_eq!(node.size(), room, "{composition:?}");
                let mut seen = Containers::default();
                shell
                    .as_widget_mut()
                    .operate(&mut tree, Layout::new(&node), &renderer, &mut seen);
                let bounds = seen
                    .0
                    .iter()
                    .find(|(id, _)| *id == content_id)
                    .map(|(_, bounds)| *bounds)
                    .expect("the content is laid out");
                let inset = match composition {
                    ShellComposition::Flush => 0.0,
                    ShellComposition::Card | ShellComposition::Panels => gutter,
                };
                let expected = iced::Rectangle::new(
                    iced::Point::new(inset, inset),
                    iced::Size::new(room.width - 2.0 * inset, room.height - 2.0 * inset),
                );
                assert_eq!(bounds, expected, "{composition:?}, controls {controls}");
            }
        }
    }

    /// A search result shows its title, its path and its badge, is one Tab
    /// stop that Enter presses, keeps one height whatever its options, and
    /// cuts a title too long for its row (the whole text still what
    /// operations see).
    #[test]
    fn a_search_result_row_shows_its_title_path_and_badge() {
        use crate::components::focus::FocusIndex;
        use crate::internal::test_support::{key, Harness};
        use iced::keyboard::key::Named;
        crate::fonts::load_vendored_for_tests();
        let theme = HyprnuxTheme::new(true);
        let path = "System › Network › Wi-Fi";
        let row = |title: &str, options: SearchResultOptions| {
            search_result_row(IconName::WifiHigh, title, path, options, (), &theme)
        };

        let mut stop = Harness::new(row("Wi-Fi", SearchResultOptions::default()));
        assert_eq!(stop.stops(), 1);
        stop.operate(&mut FocusIndex::new(0));
        assert_eq!(stop.press(key(Named::Enter)).len(), 1);

        let badged = SearchResultOptions {
            badge: Some(NavBadge::Count(3)),
            ..SearchResultOptions::default()
        };
        let (plain_size, plain) = rail_entry(row("Wi-Fi", SearchResultOptions::default()), 320.0);
        assert!(!plain.cut, "a short title fits");
        assert!(plain.texts.iter().any(|text| text == "Wi-Fi"));
        assert!(plain.texts.iter().any(|text| text == path));
        assert!(!plain.texts.iter().any(|text| text == "3"));
        let (_, with_badge) = rail_entry(row("Wi-Fi", badged.clone()), 320.0);
        assert!(
            with_badge.texts.iter().any(|text| text == "3"),
            "{:?}",
            with_badge.texts
        );

        for options in [
            badged,
            SearchResultOptions {
                active: true,
                ..SearchResultOptions::default()
            },
            SearchResultOptions {
                highlighted: true,
                ..SearchResultOptions::default()
            },
        ] {
            let (size, _) = rail_entry(row("Wi-Fi", options.clone()), 320.0);
            assert_eq!(size, plain_size, "{options:?}");
        }

        let long = "Synchronisation Nébuleuse des réseaux sans fil";
        let (long_size, cut) = rail_entry(row(long, SearchResultOptions::default()), 160.0);
        assert!(cut.cut, "a long title is cut");
        assert!(cut.texts.iter().any(|text| text == long), "{:?}", cut.texts);
        assert_eq!(long_size.height, plain_size.height, "one line");
    }

    /// The scrollable's offset, view and content, and the focused stop's
    /// bounds, as an operation sees them.
    #[derive(Default)]
    struct Scrolled {
        offset: Option<f32>,
        view: Option<iced::Rectangle>,
        content: Option<iced::Rectangle>,
        focus: Option<iced::Rectangle>,
    }

    impl iced::advanced::widget::Operation for Scrolled {
        fn traverse(
            &mut self,
            operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation),
        ) {
            operate(self);
        }

        fn scrollable(
            &mut self,
            _id: Option<&iced::widget::Id>,
            bounds: iced::Rectangle,
            content_bounds: iced::Rectangle,
            translation: iced::Vector,
            _state: &mut dyn iced::advanced::widget::operation::Scrollable,
        ) {
            self.offset = Some(translation.y);
            self.view = Some(bounds);
            self.content = Some(content_bounds);
        }

        fn focusable(
            &mut self,
            _id: Option<&iced::widget::Id>,
            bounds: iced::Rectangle,
            state: &mut dyn iced::advanced::widget::operation::Focusable,
        ) {
            if state.is_focused() {
                self.focus = Some(bounds);
            }
        }
    }

    /// A rail with its keys on, longer than its window, scrolls to show
    /// the entry the keyboard steps onto, `spacing.sm` clear of its view's edge, to its
    /// last entry on End and back to its top on Home.
    #[test]
    fn the_rail_scrolls_to_the_focused_entry() {
        use crate::components::focus::FocusIndex;
        use crate::internal::test_support::{key, Harness};
        use iced::keyboard::key::Named;
        crate::fonts::load_vendored_for_tests();
        let theme = HyprnuxTheme::new(true);
        let entries = (0..12)
            .map(|i| nav_item_rail(IconName::Gear, "Page", i == 0, i, &theme))
            .collect();
        let rail = sidebar_rail_with(
            Some(IconName::Gear),
            entries,
            Vec::new(),
            None,
            99usize,
            SidebarRailOptions {
                keys: true,
                ..SidebarRailOptions::default()
            },
            &theme,
        );
        let mut rail = Harness::new(rail);
        let scrolled = |rail: &mut Harness<usize>| {
            let mut seen = Scrolled::default();
            rail.operate(&mut seen);
            let offset = seen.offset.expect("a scrollable");
            let view = seen.view.expect("a scrollable");
            let content = seen.content.expect("a scrollable");
            let focus = seen.focus.expect("a focused entry");
            (offset, view, content, focus)
        };
        rail.operate(&mut FocusIndex::new(0));
        assert_eq!(scrolled(&mut rail).0, 0.0);

        let (offset, view, focus) = (1..12)
            .find_map(|_| {
                rail.press(key(Named::ArrowDown));
                let (offset, view, _, focus) = scrolled(&mut rail);
                if offset == 0.0 {
                    assert!(
                        focus.y + focus.height <= view.y + view.height,
                        "an entry shows before the rail scrolls"
                    );
                }
                (offset > 0.0).then_some((offset, view, focus))
            })
            .expect("the rail scrolls before its last entry");
        assert_eq!(
            focus.y + focus.height - offset + theme.spacing().sm,
            view.y + view.height,
            "the entry stepped onto shows, just clear of the bottom"
        );

        rail.press(key(Named::End));
        let (offset, view, content, focus) = scrolled(&mut rail);
        assert_eq!(offset, content.height - view.height, "scrolled to the end");
        assert_eq!(
            focus.y + focus.height - offset,
            view.y + view.height,
            "the last entry shows at the bottom"
        );

        rail.press(key(Named::Home));
        assert_eq!(scrolled(&mut rail).0, 0.0, "back to the top");
    }
}
