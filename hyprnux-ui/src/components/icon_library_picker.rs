//! A picker over the whole icon library: a search field above a grid of
//! every Phosphor icon, the one the app has picked drawn in the accent.
//!
//! The caller owns an [`IconLibraryPickerState`] (the query, the icons it
//! matches, the grid's scroll) and runs [`update`] on every
//! [`IconLibraryPickerEvent`]. What an app stores is the picked icon's
//! kebab-case name, [`IconName::name`] (`"house"`, the name the shell and
//! settings manifests use), read back with [`IconName::from_name`]: a name
//! a later icon set no longer knows reads as no icon.
//!
//! ```ignore
//! // view()
//! components::icon_library_picker(&self.picker, config, Message::Icon, &theme)
//! // update()
//! Message::Icon(event) => {
//!     let (outcome, task) = icon_library_picker_update(&mut self.picker, event);
//!     match outcome {
//!         IconLibraryPickerOutcome::Picked(icon) => self.icon = Some(icon),
//!         IconLibraryPickerOutcome::Cleared => self.icon = None,
//!         IconLibraryPickerOutcome::None => {}
//!     }
//!     task
//! }
//! ```
//!
//! - The search is live: each keystroke narrows the grid ([`search`]) and
//!   brings it back to the top. Picking is a click, Enter or Space on a
//!   tile.
//! - The grid builds only the rows in view (1512 icons): see
//!   [`virtual_grid`](fn@super::virtual_grid). Each tile names its icon in a tooltip.
//! - With [`IconLibraryPickerConfig::none_label`], a "none" tile comes
//!   first: it is how an optional icon is taken away
//!   ([`IconLibraryPickerOutcome::Cleared`]), and it is the selected one
//!   while `selected` is `None`.
//! - Keyboard: the search field, then each built tile is a Tab stop; the
//!   focus scrolls the grid. Disabled, nothing is a Tab stop and nothing
//!   can be picked.

use iced::widget::scrollable::Viewport;
use iced::widget::{button, column, container, text};
use iced::{Background, Border, Element, Length, Task};

use super::focus::focusable;
use super::tooltip::{tooltip, TooltipPosition};
use super::virtual_grid::{virtual_grid, VirtualGridOptions, VirtualScroll};
use crate::icons::{icon_text, IconName};
use crate::primitives::{search_field, text_field_disabled};
use crate::theme::HyprnuxTheme;

/// A tile's side.
const TILE: f32 = 44.0;
/// The glyph's size inside a tile.
const GLYPH: f32 = 22.0;
/// The grid's height when the caller gives none: five to six rows.
const DEFAULT_HEIGHT: f32 = 300.0;
/// The most columns: about 3000 px of tiles. The grid counts down from it
/// to the columns that fit, so it must stay a real number, never
/// `usize::MAX`.
const MAX_COLUMNS: usize = 64;

/// The query, the icons it matches and the grid's scroll, owned by the
/// caller and changed only by [`update`].
#[derive(Debug, Clone)]
pub struct IconLibraryPickerState {
    query: String,
    results: Vec<IconName>,
    scroll: VirtualScroll,
}

impl Default for IconLibraryPickerState {
    fn default() -> Self {
        Self {
            query: String::new(),
            results: IconName::ALL.to_vec(),
            scroll: VirtualScroll::new(),
        }
    }
}

impl IconLibraryPickerState {
    /// What is typed in the search field.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// The icons the query matches, best first: every icon while it is
    /// empty.
    pub fn results(&self) -> &[IconName] {
        &self.results
    }
}

/// What one [`icon_library_picker`] shows.
#[derive(Debug, Clone, Copy)]
pub struct IconLibraryPickerConfig<'a> {
    /// The icon drawn as picked.
    pub selected: Option<IconName>,
    /// The search field's placeholder, translated by the caller.
    pub search_placeholder: &'a str,
    /// What the grid says when nothing matches, translated by the caller.
    pub empty_label: &'a str,
    /// `Some(label)`: a "none" tile first in the grid, for an optional icon.
    pub none_label: Option<&'a str>,
    /// The grid's height; `None` gives about five rows.
    pub height: Option<f32>,
    pub disabled: bool,
}

/// What the picker reports; hand each one to [`update`].
#[derive(Debug, Clone)]
pub enum IconLibraryPickerEvent {
    /// The search field's text changed.
    QueryChanged(String),
    /// A tile was picked.
    Picked(IconName),
    /// The "none" tile was picked.
    Cleared,
    /// The grid scrolled.
    Scrolled(Viewport),
}

/// What [`update`] decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconLibraryPickerOutcome {
    None,
    /// The icon to store.
    Picked(IconName),
    /// No icon any more.
    Cleared,
}

/// The pure reducer. A new query narrows the results and scrolls the grid
/// back to the top (the returned task).
pub fn update<Message: Send + 'static>(
    state: &mut IconLibraryPickerState,
    event: IconLibraryPickerEvent,
) -> (IconLibraryPickerOutcome, Task<Message>) {
    match event {
        IconLibraryPickerEvent::QueryChanged(query) => {
            state.results = search(&query);
            state.query = query;
            (IconLibraryPickerOutcome::None, state.scroll.reset())
        }
        IconLibraryPickerEvent::Picked(icon) => {
            (IconLibraryPickerOutcome::Picked(icon), Task::none())
        }
        IconLibraryPickerEvent::Cleared => (IconLibraryPickerOutcome::Cleared, Task::none()),
        IconLibraryPickerEvent::Scrolled(viewport) => {
            state.scroll.on_scroll(viewport);
            (IconLibraryPickerOutcome::None, Task::none())
        }
    }
}

/// The icons matching `query`, best first: the exact name, then names
/// starting with it, then names with a word starting with it, then names
/// containing it, then icons with a keyword ([`IconName::keywords`])
/// starting with it, then containing it. Case and spaces against dashes do
/// not matter; an empty query gives every icon. Within a rank, the
/// catalog's order.
pub fn search(query: &str) -> Vec<IconName> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return IconName::ALL.to_vec();
    }
    let as_name = words.join("-");
    let as_words = words.join(" ");
    let mut ranked: Vec<(u8, usize, IconName)> = IconName::ALL
        .iter()
        .enumerate()
        .filter_map(|(order, &icon)| {
            rank(icon, &as_name, &as_words).map(|rank| (rank, order, icon))
        })
        .collect();
    ranked.sort_unstable_by_key(|&(rank, order, _)| (rank, order));
    ranked.into_iter().map(|(_, _, icon)| icon).collect()
}

/// How well `icon` matches a query spelled as a name (`as_name`, dashes)
/// and as words (`as_words`, spaces); `None` for no match.
fn rank(icon: IconName, as_name: &str, as_words: &str) -> Option<u8> {
    let name = icon.name();
    if name == as_name {
        return Some(0);
    }
    if name.starts_with(as_name) {
        return Some(1);
    }
    if name.contains(&format!("-{as_name}")) {
        return Some(2);
    }
    if name.contains(as_name) {
        return Some(3);
    }
    let keywords = || icon.keywords().iter().map(|word| word.to_lowercase());
    if keywords().any(|word| word.starts_with(as_words) || word.contains(&format!(" {as_words}"))) {
        return Some(4);
    }
    keywords().any(|word| word.contains(as_words)).then_some(5)
}

/// A search field over a grid of the icon library — see the module doc.
pub fn icon_library_picker<'a, Message: Clone + 'a>(
    state: &'a IconLibraryPickerState,
    config: IconLibraryPickerConfig<'_>,
    on_event: impl Fn(IconLibraryPickerEvent) -> Message + Clone + 'a,
    theme: &'a HyprnuxTheme,
) -> Element<'a, Message> {
    let height = config.height.unwrap_or(DEFAULT_HEIGHT);
    let search_row: Element<'a, Message> = if config.disabled {
        text_field_disabled(config.search_placeholder, &state.query, theme)
    } else {
        let changed = on_event.clone();
        search_field(
            config.search_placeholder,
            &state.query,
            move |query| changed(IconLibraryPickerEvent::QueryChanged(query)),
            on_event(IconLibraryPickerEvent::QueryChanged(String::new())),
            theme,
        )
    };

    let (selected, disabled) = (config.selected, config.disabled);
    let none_label = config.none_label.map(str::to_string);
    let grid: Element<'a, Message> = if state.results.is_empty() && none_label.is_none() {
        container(empty_text(config.empty_label.to_string(), theme))
            .center(Length::Fill)
            .height(Length::Fixed(height))
            .into()
    } else {
        let pick = on_event.clone();
        let tile_view = move |icon: &'a IconName, _: usize| -> Element<'a, Message> {
            let glyph = icon_text(*icon, GLYPH);
            let picked = pick(IconLibraryPickerEvent::Picked(*icon));
            tile(
                glyph,
                icon.name(),
                Some(*icon) == selected,
                picked,
                disabled,
                theme,
            )
        };
        let scrolled = on_event.clone();
        let mut grid = virtual_grid(
            &state.results,
            &state.scroll,
            VirtualGridOptions {
                min_item_width: TILE,
                max_columns: MAX_COLUMNS,
                spacing: theme.spacing().xs,
                row_height: TILE,
                overscan_rows: 2,
            },
            tile_view,
            move |viewport| scrolled(IconLibraryPickerEvent::Scrolled(viewport)),
            theme,
        );
        if let Some(label) = none_label {
            let cleared = on_event(IconLibraryPickerEvent::Cleared);
            let empty_label = state
                .results
                .is_empty()
                .then(|| config.empty_label.to_string());
            grid = grid.header(move || {
                let none = tile(
                    icon_text(IconName::Prohibit, GLYPH),
                    &label,
                    selected.is_none(),
                    cleared.clone(),
                    disabled,
                    theme,
                );
                match &empty_label {
                    Some(empty) => column![none, empty_text(empty.clone(), theme),]
                        .spacing(theme.spacing().sm)
                        .into(),
                    None => none,
                }
            });
        }
        container(grid)
            .width(Length::Fill)
            .height(Length::Fixed(height))
            .into()
    };

    column![search_row, grid]
        .spacing(theme.spacing().sm)
        .width(Length::Fill)
        .into()
}

/// What the grid says when nothing matches.
fn empty_text<'a>(label: String, theme: &HyprnuxTheme) -> iced::widget::Text<'a> {
    text(label)
        .font(theme.fonts().text)
        .size(theme.typography().body)
        .style(theme.text_style(theme.colors().text_secondary))
}

/// One square tile: `glyph` centred, `tip` in a tooltip, the accent fill
/// while `selected`. Disabled, it is dimmed, not a Tab stop, and picks
/// nothing.
fn tile<'a, Message: Clone + 'a>(
    glyph: iced::widget::Text<'a>,
    tip: &str,
    selected: bool,
    on_pick: Message,
    disabled: bool,
    theme: &'a HyprnuxTheme,
) -> Element<'a, Message> {
    let colors = *theme.colors();
    let ink = match (disabled, selected) {
        (true, _) => colors.text_disabled,
        (false, true) => colors.text_on_accent,
        (false, false) => colors.text_primary,
    };
    let radius = theme.radii().small;
    let face = container(glyph.color(ink)).center(Length::Fill);
    let style = move |_: &iced::Theme, status: button::Status| {
        let fill = match (selected, status) {
            (true, _) => Some(colors.accent),
            (false, button::Status::Hovered) => Some(colors.hover_overlay),
            (false, button::Status::Pressed) => Some(colors.pressed_overlay),
            (false, _) => None,
        };
        button::Style {
            background: fill.map(Background::Color),
            border: Border {
                radius: radius.into(),
                ..Border::default()
            },
            ..button::Style::default()
        }
    };
    let pick = (!disabled).then_some(on_pick);
    let face = button(face)
        .width(Length::Fixed(TILE))
        .height(Length::Fixed(TILE))
        .padding(0)
        .style(style)
        .on_press_maybe(pick.clone());
    let face: Element<'a, Message> = if disabled {
        face.into()
    } else {
        focusable(face, pick, radius, theme)
    };
    tooltip(face, tip, TooltipPosition::Bottom, theme)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_query_gives_every_icon() {
        assert_eq!(search("").len(), IconName::ALL.len());
        assert_eq!(search("   ").len(), IconName::ALL.len());
    }

    #[test]
    fn the_exact_name_comes_first() {
        assert_eq!(search("house").first(), Some(&IconName::House));
        assert_eq!(search("House").first(), Some(&IconName::House));
    }

    #[test]
    fn spaces_read_as_dashes() {
        assert_eq!(search("address book").first(), Some(&IconName::AddressBook));
    }

    #[test]
    fn a_name_match_outranks_a_keyword_match() {
        let results = search("home");
        let by_keyword = results.iter().position(|&icon| icon == IconName::House);
        assert!(by_keyword.is_some(), "house is tagged home");
        assert!(results
            .iter()
            .take(by_keyword.unwrap())
            .all(|icon| icon.name().contains("home")));
    }

    #[test]
    fn nothing_matches_nonsense() {
        assert!(search("zzqqxx").is_empty());
    }

    #[test]
    fn a_query_narrows_the_results_and_a_pick_reports_the_icon() {
        let mut state = IconLibraryPickerState::default();
        let (outcome, _) = update::<()>(
            &mut state,
            IconLibraryPickerEvent::QueryChanged("house".into()),
        );
        assert_eq!(outcome, IconLibraryPickerOutcome::None);
        assert_eq!(state.query(), "house");
        assert_eq!(state.results().first(), Some(&IconName::House));
        assert!(state.results().len() < IconName::ALL.len());

        let (outcome, _) =
            update::<()>(&mut state, IconLibraryPickerEvent::Picked(IconName::House));
        assert_eq!(outcome, IconLibraryPickerOutcome::Picked(IconName::House));
        let (outcome, _) = update::<()>(&mut state, IconLibraryPickerEvent::Cleared);
        assert_eq!(outcome, IconLibraryPickerOutcome::Cleared);
    }

    #[test]
    fn clearing_the_query_shows_every_icon_again() {
        let mut state = IconLibraryPickerState::default();
        let _ = update::<()>(
            &mut state,
            IconLibraryPickerEvent::QueryChanged("house".into()),
        );
        let _ = update::<()>(
            &mut state,
            IconLibraryPickerEvent::QueryChanged(String::new()),
        );
        assert_eq!(state.results().len(), IconName::ALL.len());
    }

    /// A picker in a 600×400 window, with or without the "none" tile.
    fn rendered<'a>(
        state: &'a IconLibraryPickerState,
        none_label: Option<&str>,
        theme: &'a HyprnuxTheme,
    ) -> iced_test::Simulator<'a, IconLibraryPickerEvent> {
        let config = IconLibraryPickerConfig {
            selected: None,
            search_placeholder: "Search",
            empty_label: "No icon matches",
            none_label,
            height: Some(300.0),
            disabled: false,
        };
        let picker = icon_library_picker(state, config, |event| event, theme);
        iced_test::Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(600.0, 400.0),
            picker,
        )
    }

    /// The first grid row sits right under the search field (its height
    /// and the spacing below it); a click in its first tile picks.
    fn first_row_y(theme: &HyprnuxTheme) -> f32 {
        theme.sizing().input_height + theme.spacing().sm + TILE / 2.0
    }

    #[test]
    fn the_first_tile_picks_its_icon() {
        crate::fonts::load_vendored_for_tests();
        let theme = HyprnuxTheme::new(false);
        let state = IconLibraryPickerState::default();
        let mut ui = rendered(&state, None, &theme);
        ui.point_at(iced::Point::new(TILE / 2.0, first_row_y(&theme)));
        let _ = ui.simulate(iced_test::simulator::click());
        let events: Vec<_> = ui.into_messages().collect();
        assert!(
            events.iter().any(|event| matches!(
                event,
                IconLibraryPickerEvent::Picked(icon) if *icon == IconName::ALL[0]
            )),
            "{events:?}"
        );
    }

    #[test]
    fn the_none_tile_clears() {
        crate::fonts::load_vendored_for_tests();
        let theme = HyprnuxTheme::new(false);
        let state = IconLibraryPickerState::default();
        let mut ui = rendered(&state, Some("No icon"), &theme);
        ui.point_at(iced::Point::new(TILE / 2.0, first_row_y(&theme)));
        let _ = ui.simulate(iced_test::simulator::click());
        let events: Vec<_> = ui.into_messages().collect();
        assert!(
            events
                .iter()
                .any(|event| matches!(event, IconLibraryPickerEvent::Cleared)),
            "{events:?}"
        );
    }
}
