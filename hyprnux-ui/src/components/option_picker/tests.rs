use super::list::{draw_rows, DrawRow};
use super::model::{append_status_rows, fold_str, matches_query, row_refs, step_highlight, RowRef};
use super::*;
use crate::icons::IconName;

// The right-edge text fade unit tests (`overflow_fade`, `fade_width_for`)
// live with the rest of the fade machinery in `crate::internal::text_fade`.

fn groups() -> Vec<OptionGroup<&'static str>> {
    vec![
        OptionGroup::new(
            "Suggestions",
            vec![
                OptionRow::new("dm-sans", "DM Sans"),
                OptionRow::new("noto-sans", "Noto Sans"),
            ],
        ),
        OptionGroup::new(
            "Toutes les polices",
            vec![
                OptionRow::new("adwaita-sans", "Adwaita Sans"),
                OptionRow::new("dejavu-sans", "DejaVu Sans"),
                OptionRow::new("elephant", "Éléphant"),
            ],
        )
        .collapsible("Toutes les polices (3)"),
    ]
}

fn config<'a>(groups: &'a [OptionGroup<&'static str>]) -> OptionPickerConfig<'a, &'static str> {
    OptionPickerConfig::new(
        groups,
        None,
        "Choisir…",
        "Rechercher",
        "Aucun résultat",
        "test-picker",
    )
}

/// The open picker's search field carries [`search_id`], so
/// [`focus_search`] reaches it.
#[test]
fn the_search_field_carries_the_id_focus_search_targets() {
    let theme = HyprnuxTheme::new(true);
    let groups = groups();
    let state = OptionPickerState {
        open: true,
        ..OptionPickerState::default()
    };
    let picker: Element<'_, OptionPickerEvent> =
        option_picker(&state, config(&groups), |event| event, &theme);
    let mut ui = iced_test::simulator(picker);
    assert!(ui.find(search_id("test-picker")).is_ok());
}

// -- fold/matching --

#[test]
fn fold_str_lowercases_and_strips_accents() {
    assert_eq!(fold_str("Éléphant"), "elephant");
    assert_eq!(fold_str("DM Sans"), "dm sans");
}

#[test]
fn fold_str_does_not_expand_the_oe_ligature() {
    // Matching "œ" by typing "oe" is not required.
    assert_ne!(fold_str("œuf"), "oeuf");
}

#[test]
fn matches_query_is_case_and_accent_insensitive() {
    assert!(matches_query("Éléphant", None, &fold_str("elephant")));
    assert!(matches_query("Éléphant", None, &fold_str("ÉLÉ")));
    assert!(!matches_query("Éléphant", None, &fold_str("zzz")));
}

#[test]
fn matches_query_also_checks_secondary_text() {
    assert!(matches_query(
        "Foo",
        Some("Bar Foundry"),
        &fold_str("foundry")
    ));
}

// -- row_refs / expansion --

#[test]
fn collapsed_group_shows_one_placeholder_row_until_expanded() {
    let groups = groups();
    let state = OptionPickerState::default();
    let rows = row_refs(&groups, &state, false);
    assert_eq!(
        rows,
        vec![
            RowRef::GroupHeader(0),
            RowRef::Option(0, 0),
            RowRef::Option(0, 1),
            RowRef::CollapsedGroup(1),
        ]
    );
}

#[test]
fn expanding_a_group_shows_its_header_and_all_its_options() {
    let groups = groups();
    let mut state = OptionPickerState::default();
    state.expanded.insert(1);
    let rows = row_refs(&groups, &state, false);
    assert_eq!(
        rows,
        vec![
            RowRef::GroupHeader(0),
            RowRef::Option(0, 0),
            RowRef::Option(0, 1),
            // Group 1 is collapsible (`.collapsible(...)` in `groups()`)
            // — its expanded header is `CollapsibleGroupHeader`, not
            // the plain, non-clickable `GroupHeader` group 0 gets.
            RowRef::CollapsibleGroupHeader(1),
            RowRef::Option(1, 0),
            RowRef::Option(1, 1),
            RowRef::Option(1, 2),
        ]
    );
}

#[test]
fn a_non_empty_search_force_expands_every_collapsed_group() {
    let groups = groups();
    let state = OptionPickerState {
        search: "dejavu".to_string(),
        ..Default::default()
    };
    let rows = row_refs(&groups, &state, false);
    // The first group has no match at all, so it drops out entirely;
    // the second (collapsed) group is force-expanded and filtered.
    assert_eq!(
        rows,
        vec![RowRef::CollapsibleGroupHeader(1), RowRef::Option(1, 1)]
    );
}

#[test]
fn search_matches_accented_option_labels() {
    let groups = groups();
    let mut state = OptionPickerState::default();
    state.expanded.insert(1);
    state.search = "elephant".to_string(); // no accent typed
    let rows = row_refs(&groups, &state, false);
    assert_eq!(
        rows,
        vec![RowRef::CollapsibleGroupHeader(1), RowRef::Option(1, 2)]
    );
}

#[test]
fn no_matches_at_all_yields_a_no_match_row() {
    let groups = groups();
    let state = OptionPickerState {
        search: "zzz-nothing-matches".to_string(),
        ..Default::default()
    };
    let mut rows = row_refs(&groups, &state, false);
    append_status_rows(&mut rows, true, false);
    assert_eq!(rows, vec![RowRef::NoMatch]);
}

/// An untitled group's matches have no header row, and still
/// count as matches.
#[test]
fn matches_in_an_untitled_group_show_no_no_match_row() {
    let groups = vec![OptionGroup::new(
        "",
        vec![
            OptionRow::new("dm-sans", "DM Sans"),
            OptionRow::new("noto-sans", "Noto Sans"),
        ],
    )];
    let state = OptionPickerState {
        search: "noto".to_string(),
        ..Default::default()
    };
    let mut rows = row_refs(&groups, &state, false);
    append_status_rows(&mut rows, true, false);
    assert_eq!(rows, vec![RowRef::Option(0, 1)]);
}

// -- highlight movement --

#[test]
fn highlight_next_skips_headers_and_collapsed_placeholder() {
    let rows = vec![
        RowRef::GroupHeader(0),
        RowRef::Option(0, 0),
        RowRef::Option(0, 1),
        RowRef::CollapsedGroup(1),
    ];
    assert_eq!(step_highlight(&rows, None, 1), Some(1));
    assert_eq!(step_highlight(&rows, Some(1), 1), Some(2));
    assert_eq!(step_highlight(&rows, Some(2), 1), Some(3)); // lands on the collapsed row
}

#[test]
fn highlight_prev_wraps_around_skipping_headers() {
    let rows = vec![
        RowRef::GroupHeader(0),
        RowRef::Option(0, 0),
        RowRef::Option(0, 1),
    ];
    let back = rows.len() - 1; // the "-1 mod len" step `HighlightPrev` uses.
                               // Only two activatable rows (1, 2); moving "prev" from 1 wraps to 2 —
                               // there's nothing activatable before it other than wrapping around,
                               // the same convention `menu_button::MenuList::next_selectable` uses.
    assert_eq!(step_highlight(&rows, Some(1), back), Some(2));
}

#[test]
fn highlight_movement_is_none_when_nothing_is_activatable() {
    let rows = vec![RowRef::GroupHeader(0), RowRef::NoMatch];
    assert_eq!(step_highlight(&rows, None, 1), None);
}

// -- update() / Pick --

#[test]
fn picking_an_option_closes_the_picker_and_returns_its_value() {
    let groups = groups();
    let config = config(&groups);
    let mut state = OptionPickerState {
        open: true,
        ..Default::default()
    };
    let outcome = update(&mut state, &config, OptionPickerEvent::Pick(1));
    assert_eq!(outcome, OptionPickerOutcome::Picked("dm-sans"));
    assert_eq!(state.highlighted, Some(1));
    assert!(!state.open, "picking a real option must close the picker");
}

#[test]
fn picking_a_collapsed_group_row_expands_it_instead_of_returning_a_value() {
    let groups = groups();
    let config = config(&groups);
    let mut state = OptionPickerState::default();
    // Row 3 is the collapsed placeholder (see `collapsed_group_shows_one_placeholder_row_until_expanded`).
    let outcome = update(&mut state, &config, OptionPickerEvent::Pick(3));
    assert_eq!(outcome, OptionPickerOutcome::None);
    assert!(state.expanded.contains(&1));
}

#[test]
fn picking_an_expanded_collapsible_groups_header_collapses_it_and_keeps_the_picker_open() {
    let groups = groups();
    let config = config(&groups);
    let mut state = OptionPickerState {
        open: true,
        ..Default::default()
    };
    state.expanded.insert(1);
    // Rows (group 1 expanded): [GroupHeader(0), Option(0,0), Option(0,1),
    // CollapsibleGroupHeader(1), Option(1,0), Option(1,1), Option(1,2)] —
    // row 3 is the collapsible group's own header.
    let outcome = update(&mut state, &config, OptionPickerEvent::Pick(3));
    assert_eq!(outcome, OptionPickerOutcome::None);
    assert!(
        !state.expanded.contains(&1),
        "clicking an expanded group's header must re-collapse it"
    );
    assert!(
        state.open,
        "clicking a collapsible group header must not close the picker"
    );
}

#[test]
fn picking_a_header_row_does_nothing() {
    let groups = groups();
    let config = config(&groups);
    let mut state = OptionPickerState::default();
    let outcome = update(&mut state, &config, OptionPickerEvent::Pick(0));
    assert_eq!(outcome, OptionPickerOutcome::None);
    assert!(state.highlighted.is_none());
}

#[test]
fn search_changed_resets_the_highlight() {
    let groups = groups();
    let config = config(&groups);
    let mut state = OptionPickerState {
        highlighted: Some(2),
        ..Default::default()
    };
    update(
        &mut state,
        &config,
        OptionPickerEvent::SearchChanged("dm".to_string()),
    );
    assert_eq!(state.search, "dm");
    assert_eq!(state.highlighted, None);
}

#[test]
fn highlight_next_event_moves_across_the_current_visible_rows() {
    let groups = groups();
    let config = config(&groups);
    let mut state = OptionPickerState::default();
    update(&mut state, &config, OptionPickerEvent::HighlightNext);
    assert_eq!(state.highlighted, Some(1)); // skips the group header at 0
    update(&mut state, &config, OptionPickerEvent::HighlightNext);
    assert_eq!(state.highlighted, Some(2));
}

#[test]
fn toggle_group_event_flips_expansion() {
    let groups = groups();
    let config = config(&groups);
    let mut state = OptionPickerState::default();
    update(&mut state, &config, OptionPickerEvent::ToggleGroup(1));
    assert!(state.expanded.contains(&1));
    update(&mut state, &config, OptionPickerEvent::ToggleGroup(1));
    assert!(!state.expanded.contains(&1));
}

// -- OpenChanged --

#[test]
fn opening_resets_search_and_highlights_the_current_selection() {
    let groups = groups();
    // "dejavu-sans" lives in the collapsible group (index 1, option 1)
    // — opening must expand that group so the row is actually visible,
    // then highlight it.
    let current = "dejavu-sans";
    let config = OptionPickerConfig::new(
        &groups,
        Some(&current),
        "Choisir…",
        "Rechercher",
        "Aucun résultat",
        "test-picker",
    );
    let mut state = OptionPickerState {
        search: "leftover".to_string(),
        ..Default::default()
    };
    let outcome = update(&mut state, &config, OptionPickerEvent::OpenChanged(true));
    assert_eq!(outcome, OptionPickerOutcome::Opened);
    assert!(state.open);
    assert_eq!(state.search, "");
    assert!(
        state.expanded.contains(&1),
        "the group holding the current value must auto-expand so it's visible"
    );
    // Rows once expanded: [GroupHeader(0), Option(0,0), Option(0,1),
    // CollapsibleGroupHeader(1), Option(1,0)=adwaita, Option(1,1)=dejavu, Option(1,2)=elephant]
    assert_eq!(state.highlighted, Some(5));
}

#[test]
fn opening_with_no_current_value_highlights_nothing() {
    let groups = groups();
    let config = config(&groups); // current: None
    let mut state = OptionPickerState::default();
    let outcome = update(&mut state, &config, OptionPickerEvent::OpenChanged(true));
    assert_eq!(outcome, OptionPickerOutcome::Opened);
    assert_eq!(state.highlighted, None);
}

#[test]
fn closing_clears_search_and_highlight_but_keeps_expansion() {
    let groups = groups();
    let config = config(&groups);
    let mut state = OptionPickerState {
        open: true,
        search: "dm".to_string(),
        highlighted: Some(2),
        ..Default::default()
    };
    state.expanded.insert(1);
    let outcome = update(&mut state, &config, OptionPickerEvent::OpenChanged(false));
    assert_eq!(outcome, OptionPickerOutcome::None);
    assert!(!state.open);
    assert_eq!(state.search, "");
    assert_eq!(state.highlighted, None);
    assert!(state.expanded.contains(&1));
}

// -- disabled --

#[test]
fn disabled_defaults_to_false_and_the_builder_flips_it() {
    let groups = groups();
    assert!(!config(&groups).disabled);
    assert!(config(&groups).disabled(true).disabled);
}

/// The disabled short-circuit in [`option_picker`] must show the exact
/// same label/font/placeholder-ness the live control would — it reuses
/// [`resolve_trigger`] unchanged rather than a second, disabled-only
/// resolution path that could drift from it.
#[test]
fn disabled_does_not_change_what_the_trigger_resolves_to() {
    let groups = groups();
    let theme = HyprnuxTheme::new(true);

    let live = resolve_trigger(&config(&groups), &theme);
    let disabled = resolve_trigger(&config(&groups).disabled(true), &theme);
    assert_eq!(live, disabled);

    let current = "dm-sans";
    let live_with_value = resolve_trigger(
        &OptionPickerConfig::new(
            &groups,
            Some(&current),
            "Choisir…",
            "Rechercher",
            "Aucun résultat",
            "test-picker",
        ),
        &theme,
    );
    let disabled_with_value = resolve_trigger(
        &OptionPickerConfig::new(
            &groups,
            Some(&current),
            "Choisir…",
            "Rechercher",
            "Aucun résultat",
            "test-picker",
        )
        .disabled(true),
        &theme,
    );
    assert_eq!(live_with_value, disabled_with_value);
}

/// The closed trigger shows the chosen option's icon, and the
/// row list keeps an icon column once any row has one.
#[test]
fn the_chosen_options_icon_reaches_the_trigger_and_the_rows() {
    let icon = OptionIcon::Glyph(IconName::Globe);
    let groups = vec![OptionGroup::new(
        "",
        vec![
            OptionRow::new("web", "Web").leading(icon.clone()),
            OptionRow::new("other", "Other"),
        ],
    )];
    let theme = HyprnuxTheme::new(true);
    let chosen = |value: &'static &'static str| {
        resolve_trigger(
            &OptionPickerConfig::new(&groups, Some(value), "Choisir…", "Rechercher", "Aucun", "t"),
            &theme,
        )
    };
    assert_eq!(chosen(&"web").leading, Some(icon.clone()));
    assert_eq!(chosen(&"other").leading, None);

    let config = OptionPickerConfig::new(&groups, None, "Choisir…", "Rechercher", "Aucun", "t");
    let state = OptionPickerState::default();
    let rows = draw_rows(&config, &all_rows(&config, &state));
    let icons: Vec<bool> = rows
        .iter()
        .filter_map(|row| match row {
            DrawRow::Option { leading, .. } => Some(leading.is_some()),
            _ => None,
        })
        .collect();
    assert_eq!(icons, [true, false]);
}

/// The bottom of the lowest node under `layout` (itself left out) shorter
/// than `room`: a node as tall as the window (the overlay's catch-all
/// layer) is not the panel.
fn lowest_bottom(layout: iced::advanced::Layout<'_>, room: f32) -> f32 {
    layout
        .children()
        .map(|child| {
            let bounds = child.bounds();
            let own = if bounds.height < room {
                bounds.y + bounds.height
            } else {
                0.0
            };
            own.max(lowest_bottom(child, room))
        })
        .fold(0.0, f32::max)
}

/// In the software renderer (tiny_skia, every offscreen shot) the list's
/// canvas text is cut at the panel: an open list whose last row is only
/// half shown (one-line rows: 288 px of list, 11.5 rows) draws no text
/// below the panel.
#[test]
fn the_list_text_never_spills_below_the_panel_in_the_software_renderer() {
    use iced::advanced::graphics::Viewport;
    use iced::advanced::layout::{Layout, Limits};
    use iced::advanced::overlay::{self, Overlay as _};
    use iced::advanced::renderer::{Renderer as _, Style};
    use iced::advanced::widget::Tree;
    use iced::{mouse, Rectangle, Size, Vector};

    crate::render_golden::load_fonts();
    let (width, height) = (480.0_f32, 560.0_f32);
    let backdrop = Color::from_rgb8(0x1d, 0x1e, 0x24);
    let mut theme = HyprnuxTheme::new(false);
    theme.set_dark(true);
    let rows: Vec<OptionRow<u32>> = (0..30)
        .map(|n| OptionRow::new(n, format!("Collection {n:02}")))
        .collect();
    let groups = vec![OptionGroup::new("Mes collections", rows)];
    let state = OptionPickerState {
        open: true,
        ..OptionPickerState::default()
    };
    let config = OptionPickerConfig::new(&groups, Some(&0), "Choisir", "Rechercher", "Aucun", "t")
        .row_style(OptionRowStyle::Name);
    let mut element: Element<'_, ()> =
        iced::widget::container(option_picker(&state, config, |_| (), &theme))
            .padding(24)
            .width(Length::Fixed(width))
            .height(Length::Fixed(height))
            .into();

    let mut renderer = crate::render_golden::renderer();
    let mut tree = Tree::new(&element);
    let node = element.as_widget_mut().layout(
        &mut tree,
        &renderer,
        &Limits::new(Size::ZERO, Size::new(width, height)),
    );
    let bounds = Rectangle::with_size(Size::new(width, height));
    let iced_theme = theme.iced_theme();
    let style = Style {
        text_color: theme.colors().text_primary,
    };
    let opened = element
        .as_widget_mut()
        .overlay(
            &mut tree,
            Layout::new(&node),
            &renderer,
            &bounds,
            Vector::ZERO,
        )
        .expect("the open picker's panel");
    let mut group = overlay::Group::with_children(vec![opened]);
    let panel = group.layout(&renderer, bounds.size());
    let panel_bottom = lowest_bottom(Layout::new(&panel), height * 0.9);
    assert!(
        panel_bottom > 100.0 && panel_bottom + 40.0 < height,
        "panel bottom {panel_bottom}"
    );
    renderer.with_layer(bounds, |renderer| {
        group.draw(
            renderer,
            &iced_theme,
            &style,
            Layout::new(&panel),
            mouse::Cursor::Unavailable,
        );
    });
    let iced::Renderer::Secondary(software) = &mut renderer else {
        unreachable!("software renderer");
    };
    let rgba = iced_tiny_skia::window::compositor::screenshot(
        software,
        &Viewport::with_physical_size(Size::new(width as u32, height as u32), 1.0),
        backdrop,
    );
    // Light ink (the dark theme's text) in the band under the panel; its
    // shadow is darker than the backdrop, so only spilled text is light.
    let light = |x: u32, y: u32| {
        let at = ((y * width as u32 + x) * 4) as usize;
        let [r, g, b] = [rgba[at], rgba[at + 1], rgba[at + 2]].map(f32::from);
        0.2126 * r + 0.7152 * g + 0.0722 * b > 90.0
    };
    let light_in = |top: u32, rows: u32| {
        (top..top + rows)
            .flat_map(|y| (0..width as u32).map(move |x| (x, y)))
            .filter(|&(x, y)| light(x, y))
            .count()
    };
    let spilled = light_in(panel_bottom.ceil() as u32 + 2, 30);
    assert_eq!(
        spilled, 0,
        "light pixels under the panel (bottom {panel_bottom})"
    );
    // The witness: the last visible row's text, in the 40 px band just
    // above the bottom, is drawn; with no text at all the check above
    // would pass without checking anything.
    let inside = light_in(panel_bottom.floor() as u32 - 40, 40);
    assert!(
        inside > 0,
        "no text drawn inside the panel: the test would pass vacuously \
         (bottom {panel_bottom})"
    );
}
