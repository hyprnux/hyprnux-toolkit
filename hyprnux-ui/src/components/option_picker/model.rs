//! The picker's model, testable without a screen: which rows show for a
//! search and the expanded groups, and what each event does to the state.

use super::{OptionGroup, OptionPickerConfig, OptionPickerEvent, OptionPickerState};

/// One row of the *current* visible list — pure, `T`-free positions into
/// `groups` (`group_index`, `option_index`), recomputed fresh from
/// `(groups, state)` by [`row_refs`] wherever it's needed (the view, and
/// [`update`]'s own `HighlightNext`/`HighlightPrev`/`Pick` handling) rather
/// than cached anywhere — the same "cheap enough to just rebuild" choice
/// `menu_button`'s per-`view()` `Vec<MenuItem<Message>>` already makes,
/// scaled to the picker's extra search/expansion logic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RowRef {
    Unavailable,
    Loading,
    NoMatch,
    /// A plain, non-clickable section title — a group with no
    /// `collapsed_label` at all, nothing to collapse it back to.
    GroupHeader(usize),
    /// An *expanded* collapsible group's own header — clicking it
    /// re-collapses the group, the header-click half of the bidirectional
    /// toggle [`CollapsedGroup`](Self::CollapsedGroup) starts (`option_picker` module doc:
    /// "clickable to re-collapse"). Only ever pushed by [`row_refs`] for a
    /// group whose `collapsed_label` is `Some(_)`.
    CollapsibleGroupHeader(usize),
    /// A clickable "show all (N)" placeholder — `usize` is the group index
    /// [`OptionPickerEvent::ToggleGroup`]/[`OptionPickerEvent::Pick`]
    /// expand.
    CollapsedGroup(usize),
    /// `(group_index, option_index)`.
    Option(usize, usize),
}

impl RowRef {
    /// Whether keyboard/mouse navigation can land the highlight here at
    /// all — mirrors `menu_button::MenuList::next_selectable`'s
    /// `on_select.is_some()` check, generalized to "a header/status row
    /// does nothing, everything else does".
    fn is_activatable(self) -> bool {
        matches!(
            self,
            RowRef::Option(..) | RowRef::CollapsedGroup(_) | RowRef::CollapsibleGroupHeader(_)
        )
    }
}

/// Folds one already-lowercased character to its unaccented Latin base — a
/// small, explicit table (no new dependency), covering the diacritics that
/// show up in font-family names and ordinary caller text (Latin-1
/// Supplement plus the handful of Latin Extended-A letters French/other
/// European names use). Deliberately narrow: a ligature such as `œ`/`æ` is
/// left as-is rather than expanded to two letters — the rule is "'e'
/// matches 'é'", explicitly *not* "'oe' matches 'œ'".
fn fold_char(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ę' | 'ě' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ĭ' | 'į' => 'i',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ō' | 'ŏ' | 'ø' => 'o',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ŭ' | 'ů' => 'u',
        'ý' | 'ÿ' => 'y',
        'ß' => 's',
        other => other,
    }
}

/// Case-folds then [`fold_char`]-folds every character of `s` — the form
/// both a search query and a label/secondary string are put into before
/// comparing (see [`matches_query`]).
pub(super) fn fold_str(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(fold_char)
        .collect()
}

/// Whether `label`/`secondary` match an already-`fold_str`-folded,
/// trimmed `query` — an empty `query` always matches (the "no search yet"
/// case is handled by the caller never calling this at all, but staying
/// total here costs nothing and avoids a footgun).
pub(super) fn matches_query(label: &str, secondary: Option<&str>, folded_query: &str) -> bool {
    if folded_query.is_empty() {
        return true;
    }
    fold_str(label).contains(folded_query)
        || secondary.is_some_and(|s| fold_str(s).contains(folded_query))
}

/// Builds the current flattened, filtered, expansion-aware row list — the
/// one place both the view and [`update`] derive "what row is at index
/// N" from, so they can never disagree. See the `option_picker` module doc's search/
/// collapse rules.
pub(super) fn row_refs<T>(
    groups: &[OptionGroup<T>],
    state: &OptionPickerState,
    has_unavailable: bool,
) -> Vec<RowRef> {
    let mut rows = Vec::new();
    if has_unavailable {
        rows.push(RowRef::Unavailable);
    }

    let query = state.search.trim();
    let searching = !query.is_empty();
    let folded_query = fold_str(query);

    for (gi, group) in groups.iter().enumerate() {
        let collapsed =
            group.collapsed_label.is_some() && !state.expanded.contains(&gi) && !searching;
        if collapsed {
            rows.push(RowRef::CollapsedGroup(gi));
            continue;
        }

        let option_rows: Vec<RowRef> = group
            .options
            .iter()
            .enumerate()
            .filter(|(_, option)| {
                !searching
                    || matches_query(&option.label, option.secondary.as_deref(), &folded_query)
            })
            .map(|(oi, _)| RowRef::Option(gi, oi))
            .collect();

        if option_rows.is_empty() {
            continue;
        }
        if !group.title.is_empty() {
            // A collapsible-and-expanded group's header is itself
            // activatable (click to re-collapse) — a plain group's isn't
            // (nothing to collapse it back to) — see `RowRef`'s own doc.
            if group.collapsed_label.is_some() {
                rows.push(RowRef::CollapsibleGroupHeader(gi));
            } else {
                rows.push(RowRef::GroupHeader(gi));
            }
        }
        rows.extend(option_rows);
    }

    rows
}

/// Appends the loading/no-match status rows — kept separate from
/// [`row_refs`] itself so that function stays `T`-free-callable with just
/// `has_unavailable`, while these two extra rows depend on whether any
/// group actually matched (computed inside `row_refs`, re-derived here
/// cheaply by checking whether it returned any option or group row). An
/// option row counts on its own: an untitled group's matches come with no
/// header.
pub(super) fn append_status_rows(rows: &mut Vec<RowRef>, searching: bool, loading: bool) {
    let any_match = rows.iter().any(|r| {
        matches!(
            r,
            RowRef::Option(..)
                | RowRef::GroupHeader(_)
                | RowRef::CollapsibleGroupHeader(_)
                | RowRef::CollapsedGroup(_)
        )
    });
    if loading {
        rows.push(RowRef::Loading);
    }
    if searching && !any_match {
        rows.push(RowRef::NoMatch);
    }
}

pub(super) fn all_rows<T>(
    config: &OptionPickerConfig<'_, T>,
    state: &OptionPickerState,
) -> Vec<RowRef> {
    let mut rows = row_refs(config.groups, state, config.unavailable_label.is_some());
    let searching = !state.search.trim().is_empty();
    append_status_rows(&mut rows, searching, config.loading_label.is_some());
    rows
}

/// Advances from `current` by `step` positions (mod `len`), skipping
/// non-[`RowRef::is_activatable`] rows — the exact generalization of
/// `menu_button::MenuList::next_selectable` to this component's row kinds.
pub(super) fn step_highlight(
    rows: &[RowRef],
    current: Option<usize>,
    step: usize,
) -> Option<usize> {
    let len = rows.len();
    if len == 0 {
        return None;
    }
    let start = current.unwrap_or(if step == 1 { len - 1 } else { 0 });
    let mut i = start;
    for _ in 0..len {
        i = (i + step) % len;
        if rows[i].is_activatable() {
            return Some(i);
        }
    }
    None
}

/// What `event` just did, for a caller that wants to react beyond simply
/// keeping the `state` [`update`] already mutated in place for the next
/// `view()` — see the `option_picker` module doc's wiring example.
#[derive(Debug, Clone, PartialEq)]
pub enum OptionPickerOutcome<T> {
    /// Nothing a caller needs to react to beyond the state mutation
    /// `update` already applied (search text changed, a row was
    /// highlighted, a group was expanded/collapsed, the panel closed with
    /// nothing picked).
    None,
    /// The panel just opened (`OptionPickerEvent::OpenChanged(true)`) —
    /// the moment a caller wanting the search field focused (the module
    /// doc's former "known gap") should issue [`focus_search`](super::focus_search)'s `Task`.
    Opened,
    /// A real option row was just picked; `update` already closed the
    /// panel (`state.open = false`).
    Picked(T),
}

/// Finds which visible row (if any) currently shows `config.current`'s own
/// option — used by `OpenChanged(true)` to reveal and highlight the
/// current selection the instant the panel opens. Force-expands the group
/// holding it first (a caller opening the panel needs the selection
/// actually *visible*, not just present-but-collapsed — see the module
/// doc), then re-derives the row index against that now-expanded state.
fn reveal_and_locate_current<T: PartialEq>(
    state: &mut OptionPickerState,
    config: &OptionPickerConfig<'_, T>,
) -> Option<usize> {
    let current = config.current?;
    let group_index = config
        .groups
        .iter()
        .position(|group| group.options.iter().any(|option| option.value == *current))?;
    state.expanded.insert(group_index);

    let rows = all_rows(config, state);
    rows.iter().position(|row_ref| {
        matches!(row_ref, RowRef::Option(gi, oi)
            if config.groups[*gi].options[*oi].value == *current)
    })
}

/// The pure Elm-style reducer — see the `option_picker` module doc's wiring example.
pub fn update<T: PartialEq + Clone>(
    state: &mut OptionPickerState,
    config: &OptionPickerConfig<'_, T>,
    event: OptionPickerEvent,
) -> OptionPickerOutcome<T> {
    match event {
        OptionPickerEvent::OpenChanged(true) => {
            state.open = true;
            state.search.clear();
            state.highlighted = reveal_and_locate_current(state, config);
            OptionPickerOutcome::Opened
        }
        OptionPickerEvent::OpenChanged(false) => {
            // Clears transient state (search, highlight) — see the module
            // doc. `expanded` is left alone: a group the user (or
            // `OpenChanged(true)` above) deliberately opened up staying
            // open next time is a reasonable default, not something this
            // close needs to undo.
            state.open = false;
            state.search.clear();
            state.highlighted = None;
            OptionPickerOutcome::None
        }
        OptionPickerEvent::SearchChanged(text) => {
            state.search = text;
            state.highlighted = None;
            OptionPickerOutcome::None
        }
        OptionPickerEvent::ToggleGroup(group_index) => {
            if !state.expanded.remove(&group_index) {
                state.expanded.insert(group_index);
            }
            OptionPickerOutcome::None
        }
        OptionPickerEvent::Highlight(index) => {
            let rows = all_rows(config, state);
            state.highlighted = index.filter(|&i| i < rows.len());
            OptionPickerOutcome::None
        }
        OptionPickerEvent::HighlightNext => {
            let rows = all_rows(config, state);
            state.highlighted = step_highlight(&rows, state.highlighted, 1);
            OptionPickerOutcome::None
        }
        OptionPickerEvent::HighlightPrev => {
            let rows = all_rows(config, state);
            let back = rows.len().saturating_sub(1);
            state.highlighted = step_highlight(&rows, state.highlighted, back);
            OptionPickerOutcome::None
        }
        OptionPickerEvent::Pick(index) => {
            let rows = all_rows(config, state);
            match rows.get(index).copied() {
                Some(RowRef::CollapsedGroup(group_index)) => {
                    state.expanded.insert(group_index);
                    state.highlighted = Some(index);
                    OptionPickerOutcome::None
                }
                // The re-collapse half of the header's bidirectional
                // toggle — see `RowRef::CollapsibleGroupHeader`'s doc.
                // Never closes the panel: `Popover`'s controlled mode
                // (`option_picker` module doc) only ever closes through `OpenChanged`.
                Some(RowRef::CollapsibleGroupHeader(group_index)) => {
                    state.expanded.remove(&group_index);
                    state.highlighted = Some(index);
                    OptionPickerOutcome::None
                }
                Some(RowRef::Option(group_index, option_index)) => {
                    state.highlighted = Some(index);
                    state.open = false;
                    match config
                        .groups
                        .get(group_index)
                        .and_then(|group| group.options.get(option_index))
                    {
                        Some(option) => OptionPickerOutcome::Picked(option.value.clone()),
                        None => OptionPickerOutcome::None,
                    }
                }
                _ => OptionPickerOutcome::None,
            }
        }
    }
}
