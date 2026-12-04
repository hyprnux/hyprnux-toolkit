//! `components::option_picker` — a searchable dropdown for long option
//! lists where **each row can render in its own [`Font`]** (a per-family
//! font preview, a per-locale script, …). It serves the Settings Fonts
//! page's "Police du texte"/"Police à largeur fixe" rows; time zone,
//! keyboard layout, locale, cursor- and icon-theme pickers are the same
//! shape and reuse the same machinery.
//!
//! **Why not `iced::widget::pick_list`/`combo_box`:** both draw every row
//! in one font (the widget has a single `text_size` and no per-item style
//! hook; `primitives::pick_list` is a custom build for a similar reason).
//! This component is instead built on the same two pieces `primitives::
//! pick_list` already uses: [`super::popover::Popover`], in
//! [`super::popover::PopoverTrigger::Click`] mode and its **controlled**
//! open/close mode (`Popover::open` — `match_anchor_width`/
//! `flip_when_no_room`, exactly like `pick_list`), and
//! [`super::menu_button::menu_panel_surface`] for the frosted panel look
//! (`MenuMaterial`) — plus `primitives::search_field` for the search box.
//! The trigger reuses `primitives::form_controls`' `themed_trigger`
//! (factored out of `pick_list_impl` for this), so both controls render
//! the exact same single-frame field.
//!
//! **Why `Popover`'s controlled mode specifically:** `Popover`'s own
//! uncontrolled `Click` mode auto-closes as soon as `content` captures an
//! event, and this picker's search field/row list capture presses, typed
//! keys and wheel scrolls constantly. So this picker's own
//! [`OptionPickerState::open`] is the caller's single source of truth, and
//! `Popover::open(state.open, ...)` below is the only thing that ever tells
//! `Popover` to close — content capturing an event here never does.
//!
//! **State lives in the caller, not this widget** — iced 0.14 has no
//! `Component`, so [`OptionPickerState`] is a small, plain, `Clone`+
//! `Default` struct (whether the panel is open, search text, which
//! collapsible groups are expanded, the keyboard-highlighted row) a
//! caller holds in its own model — one per control, exactly the shape a
//! declarative renderer (`hyprnux-settings`) needs to store per manifest
//! control. [`OptionPickerEvent`] is this widget's Elm "Msg", and
//! [`update`] is a pure, synchronous reducer over `(state, config, event)
//! -> `[`OptionPickerOutcome<T>`] — [`OptionPickerOutcome::Picked`] exactly
//! when a row was just picked, [`OptionPickerOutcome::Opened`] exactly
//! when the panel just opened (the moment a caller should issue
//! [`focus_search`]'s `Task`). A minimal wiring:
//!
//! ```ignore
//! // Caller's model:
//! struct Model { font_picker: option_picker::OptionPickerState, font: String }
//!
//! // Caller's Message:
//! enum Message { FontPicker(option_picker::OptionPickerEvent) }
//!
//! // Caller's update:
//! fn update(model: &mut Model, message: Message) -> Task<Message> {
//!     match message {
//!         Message::FontPicker(event) => {
//!             let config = build_config(&model.font); // OptionPickerConfig, built fresh
//!             match option_picker::update(&mut model.font_picker, &config, event) {
//!                 option_picker::OptionPickerOutcome::Picked(picked) => {
//!                     model.font = picked;
//!                     Task::none()
//!                 }
//!                 option_picker::OptionPickerOutcome::Opened => {
//!                     option_picker::focus_search("font-picker")
//!                 }
//!                 option_picker::OptionPickerOutcome::None => Task::none(),
//!             }
//!         }
//!     }
//! }
//!
//! // Caller's view:
//! fn view(model: &Model, theme: &HyprnuxTheme) -> Element<Message> {
//!     let config = build_config(&model.font);
//!     option_picker::option_picker(&model.font_picker, config, Message::FontPicker, theme)
//! }
//! ```
//!
//! **Rows** ([`OptionRow`]) carry a generic `value`, a `label`, an optional
//! per-row [`Font`], and an optional `secondary` line. They're grouped
//! ([`OptionGroup`]) under a caller-worded title; a group can be
//! [`OptionGroup::collapsible`] — collapsed, it shows one caller-worded
//! placeholder row (e.g. "Toutes les polices (83)") until expanded or the
//! search box is non-empty (typing always force-expands every group). Once
//! expanded, a collapsible group's own header row is itself clickable to
//! re-collapse it — the same row-click affordance the collapsed placeholder
//! offers for expanding (see
//! [`RowRef::CollapsibleGroupHeader`](model::RowRef::CollapsibleGroupHeader))
//! — and, being `content` inside a controlled
//! [`super::popover::Popover`] (see the module doc above), clicking it
//! never closes the panel. [`OptionPickerConfig`] additionally
//! carries an "unavailable current value" row, a loading row and a
//! no-match string — all caller-worded, since this crate has no i18n of
//! its own (every string drawn here comes from the caller, never a literal
//! in this module).
//!
//! **Search** ([`fold_str`](model::fold_str)) is case- and accent-insensitive over a small,
//! explicit Latin-diacritic table — no new dependency, and deliberately
//! narrow (a ligature like `œ` is left as-is; "'e' matches 'é'" is
//! required, ligature expansion is not). Typing into, clicking
//! into, or wheel-scrolling the search field/row list never closes the
//! panel either, for the same controlled-`Popover` reason.
//!
//! **Keyboard**, while the popover is open: the search field itself takes
//! focus the instant the panel opens — a caller reacting to
//! [`OptionPickerOutcome::Opened`] issues [`focus_search`]'s `Task` (see
//! that function's doc). `ArrowUp`/`ArrowDown` move
//! [`OptionPickerState::highlighted`] across the *visible* rows,
//! skipping headers/status rows (mirroring `menu_button`'s own
//! `MenuList::next_selectable`); `Enter` picks the highlighted row; `Esc`
//! closes the popover — `Popover`'s own `Escape` branch, nothing
//! picker-specific needed (it publishes `OptionPickerEvent::OpenChanged
//! (false)` in controlled mode, same as any other close). The row list
//! scrolls to keep the highlighted row in view, and opening
//! ([`OptionPickerEvent::OpenChanged`]`(true)`) resets the search box,
//! expands whichever group holds the current value so it's actually
//! visible, and highlights/scrolls to it — the same `initial_scroll`/
//! `scroll_into_view` technique `menu_button::MenuList` uses, generalized
//! here to rows of *different* heights. Closing (`OpenChanged(false)`, or
//! picking a real option row) clears that same transient state (search
//! text, highlight) back out.
//!
//! **Row style** ([`OptionRowStyle`]): `Sample` (default) draws the label
//! in the UI font plus a second line — a caller-supplied sample string
//! (e.g. a pangram) — in the option's own font, 56px rows; `Name` draws the
//! label in the option's own font, one line, 36px rows. Both grow
//! with `theme.text_scale()`, like every other control here.
//!
//! **Performance** (rows are shaped lazily): the row list is one `canvas::Program`
//! ([`OptionRowList`]), not a `Column` of widgets — the same technique
//! `menu_button::MenuList`/`stepped_slider` already use. `draw` walks rows
//! by their pre-computed heights and `continue`s past anything outside the
//! viewport *before* ever calling `frame.fill_text` on it, so cosmic-text
//! only ever shapes the handful of rows actually on screen — a 170-row
//! catalog costs the same first-open latency as an 8-row one. See this
//! crate's `fonts::installed_families` benchmark for the
//! *catalog-building* half of the cost this doesn't cover.

use std::collections::HashSet;
use std::rc::Rc;

use iced::widget::{column, stack, Canvas, Space};
use iced::{Color, Element, Font, Length};

use super::focus::Focusable;
use super::menu_button::menu_panel_surface;
use super::popover::{Popover, PopoverAlign, PopoverTrigger};
use crate::internal::state_cache::StateCache;
pub use crate::primitives::form_controls::OptionIcon;
use crate::primitives::form_controls::{themed_trigger, themed_trigger_disabled};
use crate::theme::{HyprnuxTheme, SurfaceLevel};

mod list;
mod model;
#[cfg(test)]
mod tests;
mod trigger;

use list::{draw_rows, DrawRow, OptionRowList};
use model::all_rows;
pub use model::{update, OptionPickerOutcome};
use trigger::resolve_trigger;

/// Same cap `menu_button::MAX_VISIBLE_ROWS` uses, expressed as a height
/// multiple of a `Name`-style row rather than a row count — headers/status
/// rows are shorter, so a panel with a few of those visible ends up
/// slightly taller than 8 *option* rows; an approximation, not a contract.
const MAX_VISIBLE_ROW_HEIGHTS: f32 = 8.0;

// ---------------------------------------------------------------------
// Data
// ---------------------------------------------------------------------

/// One selectable row: the generic `value` [`update`] hands back when this
/// row is picked, its `label`, an optional per-row [`Font`] (the reason
/// this component exists at all — see the module doc), and an optional
/// `secondary` line (shown as dim trailing text in [`OptionRowStyle::Name`]
/// — a foundry name, a tag, anything a caller wants beside the label).
#[derive(Debug, Clone)]
pub struct OptionRow<T> {
    pub value: T,
    pub label: String,
    pub font: Option<Font>,
    pub secondary: Option<String>,
    /// An icon before the label (an app's own icon), see [`Self::leading`].
    pub leading: Option<OptionIcon>,
}

impl<T> OptionRow<T> {
    pub fn new(value: T, label: impl Into<String>) -> Self {
        Self {
            value,
            label: label.into(),
            font: None,
            secondary: None,
            leading: None,
        }
    }

    /// Draws this row's label (and, in [`OptionRowStyle::Sample`], its
    /// sample line) in `font` instead of the picker's UI font.
    pub fn font(mut self, font: Font) -> Self {
        self.font = Some(font);
        self
    }

    /// A dim trailing line, e.g. a foundry name — see this struct's doc.
    pub fn secondary(mut self, text: impl Into<String>) -> Self {
        self.secondary = Some(text.into());
        self
    }

    /// An icon before the label — see [`OptionIcon`]. Once any row of the
    /// list has one, every row keeps the icon's room, so labels stay
    /// aligned.
    pub fn leading(mut self, icon: OptionIcon) -> Self {
        self.leading = Some(icon);
        self
    }
}

/// A titled group of [`OptionRow`]s. `title` is shown as a plain section
/// header once the group is showing its rows (expanded, not collapsible,
/// or the search box is non-empty); pass `""` to show no header at all (a
/// single, ungrouped list still works — an empty title is simply skipped
/// when building rows).
#[derive(Debug, Clone)]
pub struct OptionGroup<T> {
    pub title: String,
    pub options: Vec<OptionRow<T>>,
    /// `Some(label)` — see [`Self::collapsible`] — makes this group start
    /// collapsed behind one caller-worded placeholder row, e.g. "Toutes
    /// les polices (83)" (the count/wording is entirely the caller's;
    /// this crate has no i18n of its own — module doc).
    pub collapsed_label: Option<String>,
}

impl<T> OptionGroup<T> {
    pub fn new(title: impl Into<String>, options: Vec<OptionRow<T>>) -> Self {
        Self {
            title: title.into(),
            options,
            collapsed_label: None,
        }
    }

    /// Starts this group collapsed behind `label` until the user opens it
    /// (a click, or `Enter` while it's keyboard-highlighted) or types a
    /// non-empty search (which force-expands every group — module doc).
    pub fn collapsible(mut self, label: impl Into<String>) -> Self {
        self.collapsed_label = Some(label.into());
        self
    }
}

/// Row style (`--picker-rows sample|name` in the showcase). `Sample` is the
/// default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OptionRowStyle {
    /// The label in the UI font, plus a sample line —
    /// [`OptionPickerConfig::sample_text`], supplied (and translated) by the
    /// caller — drawn in the option's own font, 56px rows.
    #[default]
    Sample,
    /// The label drawn in its own font, one line, 36px rows.
    Name,
}

/// Everything [`option_picker`]/[`update`] need about the current list of
/// options and the picker's caller-worded extra rows — built fresh by the
/// caller on every `view()`/`update()` call (cheap: it only borrows, see
/// [`OptionGroup`]/[`OptionRow`]), the same "rebuild the read model, don't
/// cache it" convention `menu_button`'s `Vec<MenuItem<Message>>` already
/// follows.
pub struct OptionPickerConfig<'a, T> {
    pub groups: &'a [OptionGroup<T>],
    /// The current value — compared against every option's `value`
    /// (`T: PartialEq`) to resolve the trigger's label/font and the
    /// selected row's checkmark. `None` shows [`Self::trigger_placeholder`].
    pub current: Option<&'a T>,
    pub trigger_placeholder: &'a str,
    pub search_placeholder: &'a str,
    /// Shown as the very first row — and as the trigger's own label, in
    /// the UI font — when `current` is `Some` but matches no option in
    /// `groups` at all, e.g. "DM Sans (non disponible)".
    pub unavailable_label: Option<&'a str>,
    /// `Some(text)` shows one status row (e.g. "Chargement…") — the
    /// source's own options aren't ready yet; `groups` can still hold
    /// whatever's already available (e.g. manifest suggestions, which show
    /// unfiltered while loading).
    pub loading_label: Option<&'a str>,
    /// Shown instead of every group's rows once a non-empty search matches
    /// nothing at all.
    pub no_match_label: &'a str,
    pub row_style: OptionRowStyle,
    /// The pangram/sample string [`OptionRowStyle::Sample`] draws under
    /// each label — ignored in [`OptionRowStyle::Name`].
    pub sample_text: &'a str,
    /// Passed straight through to [`menu_panel_surface`]: only a label
    /// (`primitives::glass_panel`'s doc).
    pub instance_key: &'static str,
    /// `true` renders only a dimmed, non-interactive trigger — no
    /// `Popover`, no panel, never opens — see [`Self::disabled`]'s doc.
    /// Default `false` (today's always-live behavior, unchanged).
    pub disabled: bool,
}

impl<'a, T> OptionPickerConfig<'a, T> {
    pub fn new(
        groups: &'a [OptionGroup<T>],
        current: Option<&'a T>,
        trigger_placeholder: &'a str,
        search_placeholder: &'a str,
        no_match_label: &'a str,
        instance_key: &'static str,
    ) -> Self {
        Self {
            groups,
            current,
            trigger_placeholder,
            search_placeholder,
            unavailable_label: None,
            loading_label: None,
            no_match_label,
            row_style: OptionRowStyle::default(),
            sample_text: "",
            instance_key,
            disabled: false,
        }
    }

    pub fn unavailable_label(mut self, label: &'a str) -> Self {
        self.unavailable_label = Some(label);
        self
    }

    pub fn loading_label(mut self, label: &'a str) -> Self {
        self.loading_label = Some(label);
        self
    }

    pub fn row_style(mut self, style: OptionRowStyle) -> Self {
        self.row_style = style;
        self
    }

    pub fn sample_text(mut self, text: &'a str) -> Self {
        self.sample_text = text;
        self
    }

    /// Renders a dimmed, non-interactive trigger with no panel at all — the
    /// `option_picker` counterpart to `primitives::pick_list_disabled`. See
    /// [`option_picker`]'s doc for exactly what changes.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

// ---------------------------------------------------------------------
// Caller-owned state, events, pure update
// ---------------------------------------------------------------------

/// The whole of this component's per-instance state — see the module doc.
/// `Default` starts closed, closed-search, nothing expanded, nothing
/// highlighted; a renderer holding one of these per manifest control can
/// simply `#[derive(Default)]` its own state alongside it.
#[derive(Debug, Clone, Default)]
pub struct OptionPickerState {
    /// The single source of truth [`option_picker`] hands straight to
    /// [`super::popover::Popover::open`] — see the module doc's
    /// "controlled mode" paragraph. Only ever changed by [`update`]
    /// (`OpenChanged`, or a `Pick` of a real option, which also closes).
    pub open: bool,
    pub search: String,
    /// Group indices (into whatever `&[OptionGroup<T>]` `update`/the view
    /// were last called with) the user has explicitly expanded.
    pub expanded: HashSet<usize>,
    /// Index into the current *visible* row list (search/expansion
    /// applied) — recomputed by [`row_refs`](model::row_refs) on every call, so it stays
    /// meaningful across a search that changes which rows exist, as long
    /// as the caller re-derives it via the events below rather than poking
    /// it directly.
    pub highlighted: Option<usize>,
}

/// This widget's Elm "Msg" — see the module doc's wiring example. `Esc`
/// has no event of its own: `Popover`'s own `Escape` handling publishes
/// `OpenChanged(false)` in controlled mode, same as any other close.
#[derive(Debug, Clone, PartialEq)]
pub enum OptionPickerEvent {
    /// Published by `Popover`'s own controlled-mode `on_open_change` — an
    /// anchor press, an outside press, or `Escape` (see
    /// [`super::popover::Popover::open`]'s doc). [`update`] resets/
    /// reveals the current selection on `true`, and clears transient state
    /// on `false` — see this module's own doc.
    OpenChanged(bool),
    SearchChanged(String),
    /// Toggles one group's expansion — the group index is stable across a
    /// search (see [`row_refs`](model::row_refs)'s doc), so a caller reacting to this
    /// directly (rather than through a row click) can pass any group
    /// index it likes.
    ToggleGroup(usize),
    /// Sets the highlighted row directly (mouse hover) to an index into
    /// the current visible-row list, or clears it.
    Highlight(Option<usize>),
    HighlightNext,
    HighlightPrev,
    /// A row at this visible-row index was activated (`Enter`, or a
    /// click/tap) — see [`update`] for what each kind of row does with it.
    Pick(usize),
}

/// Builds the whole control. `state` is read (never written — see the
/// module doc), `config` is consumed (it only borrows), and `on_event`
/// turns this widget's own [`OptionPickerEvent`]s into the caller's
/// `Message`. Whether the panel starts open is entirely `state.open`'s own
/// initial value — the caller's own `OptionPickerState { open: true, ..
/// Default::default() }` (or equivalent) for a QA flag like
/// `--picker-open`, the same "state lives in the caller" shape everything
/// else about this control already follows; there's no separate
/// `option_picker_opened` form the way `menu_button_opened`/`Popover::
/// force_open` still offer for their own, uncontrolled callers.
///
/// **`config.disabled`** (see [`OptionPickerConfig::disabled`]) short-
/// circuits all of the above: it returns only
/// [`themed_trigger_disabled`]'s dimmed field —
/// no `Popover`, no row list, no search field, `state`/`on_event` untouched
/// — so the control can never open, hover, or publish an event while
/// disabled, the same "don't build the interactive machinery at all"
/// approach `primitives::pick_list_disabled` takes for its own trigger.
///
/// [`themed_trigger_disabled`]: crate::primitives::form_controls::themed_trigger_disabled
pub fn option_picker<'a, T, Message>(
    state: &'a OptionPickerState,
    config: OptionPickerConfig<'_, T>,
    on_event: impl Fn(OptionPickerEvent) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message>
where
    T: PartialEq + Clone,
    Message: Clone + 'a,
{
    let shown = resolve_trigger(&config, theme);

    if config.disabled {
        return themed_trigger_disabled(shown.text, shown.font, shown.leading, theme);
    }

    let on_event: Rc<dyn Fn(OptionPickerEvent) -> Message + 'a> = Rc::new(on_event);
    let trigger_radius = theme.radii_for(SurfaceLevel::Regular);

    let trigger = themed_trigger(
        shown.text,
        shown.placeholder,
        shown.font,
        shown.leading,
        theme,
    );
    // Keyboard focus: Tab-reachable, ring-drawn, and
    // Enter/Space/ArrowDown publish `OpenChanged(true)` — this control is
    // already controlled via `OptionPickerState`/`Popover::open` (unlike
    // `primitives::pick_list`'s uncontrolled trigger — see
    // `components::focus::focusable_trigger`'s doc for that one), so there
    // *is* a real `Message` to publish here, the ordinary
    // `Focusable::on_activate` path. Only attached while closed: once
    // `state.open`, this same key would otherwise refire `OpenChanged(true)`
    // (resetting the search box) on any Enter/Space that reaches the
    // trigger's own tree slot uncaptured by the open panel's content.
    let trigger: Element<'a, Message> = if state.open {
        Focusable::new(trigger, trigger_radius, theme).into()
    } else {
        let open_message = (on_event)(OptionPickerEvent::OpenChanged(true));
        Focusable::new(trigger, trigger_radius, theme)
            .on_activate(open_message)
            .activate_on_arrow_down(true)
            .into()
    };

    let refs = all_rows(&config, state);
    let rows = draw_rows(&config, &refs);

    let text_scale = theme.text_scale();
    let name_height = 36.0 * text_scale;
    let sample_height = 56.0 * text_scale;
    let header_height = 28.0 * text_scale;
    let heights: Vec<f32> = rows
        .iter()
        .map(|row| match row {
            DrawRow::Header { .. } | DrawRow::Status { .. } => header_height,
            DrawRow::Collapsed { .. } => name_height,
            DrawRow::Option { .. } => match config.row_style {
                OptionRowStyle::Name => name_height,
                OptionRowStyle::Sample => sample_height,
            },
        })
        .collect();
    let content_height: f32 = heights.iter().sum();
    let max_height = name_height * MAX_VISIBLE_ROW_HEIGHTS;
    let viewport_height = content_height.min(max_height).max(name_height);

    let colors = theme.colors();
    let leading_column = rows.iter().any(|row| {
        matches!(
            row,
            DrawRow::Option {
                leading: Some(_),
                ..
            }
        )
    });
    let list_program = OptionRowList {
        leading_column,
        leading_size: theme.sizing().icon_medium,
        leading_gap: theme.spacing().xs,
        rows,
        heights,
        highlighted: state.highlighted,
        style: config.row_style,
        sample_text: config.sample_text.to_string(),
        ink: colors.text_primary,
        secondary_ink: colors.text_secondary,
        header_ink: colors.text_tertiary,
        disabled_ink: colors.text_disabled,
        highlight: Color {
            a: 0.10,
            ..colors.text_primary
        },
        scrollbar_track: colors.border_subtle,
        scrollbar_thumb: colors.border_emphasis,
        label_font: theme.fonts().menu,
        header_font: theme.fonts().small,
        label_size: theme.typography().menu,
        caption_size: theme.typography().caption,
        icon_size: theme.sizing().icon_small,
        on_event: on_event.clone(),
        cache: StateCache::default(),
    };
    // tiny_skia (the software renderer, and every offscreen shot) does not
    // clip a canvas's text to the canvas: the partial last row's text would
    // spill below the panel. A clipped stack draws the canvas in a layer
    // cut to the list's bounds; the empty first layer sizes it.
    let list: Element<'a, Message> = stack![
        Space::new()
            .width(Length::Fill)
            .height(Length::Fixed(viewport_height)),
        Canvas::new(list_program)
            .width(Length::Fill)
            .height(Length::Fixed(viewport_height)),
    ]
    .clip(true)
    .into();

    let search_on_change = {
        let on_event = on_event.clone();
        move |text: String| (on_event)(OptionPickerEvent::SearchChanged(text))
    };
    let search_on_clear = (on_event)(OptionPickerEvent::SearchChanged(String::new()));
    let search = crate::primitives::search_field_with_id(
        config.search_placeholder,
        &state.search,
        search_on_change,
        search_on_clear,
        search_id(config.instance_key),
        theme,
    );

    let content: Element<'a, Message> = column![search, list]
        .spacing(theme.spacing().xxs)
        .padding(theme.spacing().xxs)
        .into();

    let radius = theme.radii_for(SurfaceLevel::Regular);
    let total_height = viewport_height + theme.sizing().input_height + theme.spacing().xxs * 3.0;
    let panel = menu_panel_surface(
        content,
        Length::Fill,
        total_height,
        radius,
        config.instance_key,
        theme,
    );

    // Controlled mode (module doc: "Why `Popover`'s controlled mode
    // specifically") — `state.open` is the single source of truth, and
    // `OpenChanged` is this widget's only way to ask for a change; content
    // (the search field, the row list) capturing an event never closes
    // the panel on its own, which is exactly what this control needs
    // (searching/scrolling/clicking a group header must never close it).
    let on_open_change = {
        let on_event = on_event.clone();
        move |open: bool| (on_event)(OptionPickerEvent::OpenChanged(open))
    };

    Popover::new(trigger, panel)
        .trigger(PopoverTrigger::Click)
        .align(PopoverAlign::Start)
        .match_anchor_width(true)
        .flip_when_no_room(true)
        .gap(theme.spacing().xxs)
        .open(state.open, on_open_change)
        .into()
}

/// The `text_input::Id` [`option_picker`]'s search field renders with,
/// derived deterministically from `instance_key` — the piece [`focus_search`]
/// is built on; exposed on its own for a caller that wants the bare `Id`
/// (e.g. to compose with another `widget::operation` this module doesn't
/// wrap).
pub fn search_id(instance_key: &str) -> iced::widget::Id {
    iced::widget::Id::from(format!("{instance_key}-option-picker-search"))
}

/// The `Task` that moves keyboard focus to this picker's search field the
/// instant the panel opens. An uncontrolled `Popover` toggles purely inside
/// its own `update` and publishes no message a caller could react to at the
/// exact moment it opens; controlled mode (`Popover::open`, module doc) and
/// [`OptionPickerOutcome::Opened`] provide that moment — a caller reacting
/// to that outcome issues this once, e.g. from its own `update`:
///
/// ```ignore
/// match option_picker::update(&mut state.picker, &config, event) {
///     OptionPickerOutcome::Opened => option_picker::focus_search(instance_key),
///     _ => Task::none(),
/// }
/// ```
pub fn focus_search<Message>(instance_key: &str) -> iced::Task<Message> {
    iced::widget::operation::focus(search_id(instance_key))
}
