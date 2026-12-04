use std::rc::Rc;

use iced::widget::{container, row};
use iced::{Element, Length, Point};

use drag_list::DragList;

use super::focus::focusable_trigger;
use super::menu_button::{menu_button, MenuItem};
use super::tooltip::{tooltip, TooltipPosition};
use crate::icons::{icon_text, IconName};
use crate::theme::{Elevation, HyprnuxTheme, SurfaceLevel};

mod drag_list;

/// The line marking the dragged row's empty slot, in logical pixels.
const MARKER_THICKNESS: f32 = 4.0;

/// Drag-and-drop state for `reorderable_list`.
/// The caller stores this in their app state and wires the messages:
/// `on_drag_start(i)` sets `dragging`, `on_drag_over(i)` sets `over`,
/// `on_drag_move(p)` sets `cursor_y` to `p.y`, and a drop or cancel clears it.
/// One state per list: two lists given the same one both show its drag.
#[derive(Debug, Clone, Default)]
pub struct DragState {
    /// Index of the item being dragged (None when idle).
    pub dragging: Option<usize>,
    /// The position the dragged item takes if dropped now.
    pub over: Option<usize>,
    /// The floating copy's top, relative to the list: the pointer's Y minus
    /// where in the row it was grabbed.
    pub cursor_y: f32,
}

/// Caller-supplied (translated) labels for the per-row move menu — see
/// [`ReorderOptions::move_menu`]. Plain `String`s (not `impl Into<String>`)
/// since this struct is built once by the caller and stored, not
/// constructed inline at every call site the way a single label argument
/// usually is.
#[derive(Debug, Clone)]
pub struct ReorderLabels {
    /// Accessible name / tooltip of the trigger itself, e.g. "Move".
    pub menu: String,
    pub move_up: String,
    pub move_down: String,
    pub move_to_top: String,
    pub move_to_bottom: String,
}

/// Optional extras for [`reorderable_list_with`]. `Default` is "none of the
/// above" — a plain drag-only list, identical to what [`reorderable_list`]
/// itself renders.
pub struct ReorderOptions<'a, Message> {
    /// When `Some`, each row gets a trailing "more" trigger opening a
    /// [`super::menu_button`](fn@super::menu_button) with Move up/down/to top/to bottom actions —
    /// a keyboard-reachable alternative to dragging. Hidden entirely on a
    /// single-row list (nothing to move); inert while a drag is in progress.
    pub move_menu: Option<ReorderLabels>,
    /// When `Some`, pressing a row's own background (not the grip, not the
    /// move-menu trigger, not a control inside the caller's item — see
    /// [`reorderable_list_with`]'s doc for why those already win) publishes
    /// `on_item_press(index)`. Ignored while dragging.
    pub on_item_press: Option<Box<dyn Fn(usize) -> Message + 'a>>,
    /// The item (its index in `items`) shown as **selected**: the
    /// row whose sub-page is open beside the list in a master-detail
    /// layout. Same fill as `list_row_pressable_selected`
    /// ([`HyprnuxTheme::selection_fill`]), rounded at the same radius. The
    /// selection follows the item through a drag; toggling it changes
    /// neither the row's size nor its widget tree.
    pub selected: Option<usize>,
}

impl<'a, Message> Default for ReorderOptions<'a, Message> {
    fn default() -> Self {
        Self {
            move_menu: None,
            on_item_press: None,
            selected: None,
        }
    }
}

/// The four move-menu targets for a row at `index` out of `count` rows —
/// `[move_up, move_down, move_to_top, move_to_bottom]`, each `None` when
/// that action doesn't apply (already at the relevant end). Pure and
/// unit-tested (see the `tests` module below) so this logic doesn't need a
/// running `MenuList`/`Popover` to verify.
fn move_targets(index: usize, count: usize) -> [Option<usize>; 4] {
    let up = (index > 0).then(|| index - 1);
    let down = (index + 1 < count).then_some(index + 1);
    let to_top = (index > 0).then_some(0);
    let to_bottom = (index + 1 < count).then_some(count - 1);
    [up, down, to_top, to_bottom]
}

/// Builds one row's move-menu items from [`move_targets`] — a target of
/// `None` renders as [`MenuItem::disabled`] rather than being left out, so
/// the panel always shows the same four rows (macOS's own "Move Up"/"Move
/// Down" convention in an Arrange menu: grayed out at the ends, never
/// missing) except on the single-row list, which never builds a trigger for
/// this at all (see [`reorderable_list_with`]).
fn move_menu_items<'a, Message: Clone + 'a>(
    index: usize,
    count: usize,
    labels: &ReorderLabels,
    on_drop: &dyn Fn(usize, usize) -> Message,
) -> Vec<MenuItem<Message>> {
    let [up, down, to_top, to_bottom] = move_targets(index, count);
    [
        (up, &labels.move_up),
        (down, &labels.move_down),
        (to_top, &labels.move_to_top),
        (to_bottom, &labels.move_to_bottom),
    ]
    .into_iter()
    .map(|(target, label)| match target {
        Some(target) => MenuItem::new(None, label.clone(), on_drop(index, target)),
        None => MenuItem::disabled(None, label.clone()),
    })
    .collect()
}

/// The move menu's trigger: a small ghost "more" glyph, Tab-reachable and
/// keyboard-activatable.
///
/// Deliberately *not* `primitives::icon_button`/`button_with_icon` — those
/// already wrap their content in [`crate::components::focus::focusable`]
/// with a real activation message (see that module's own doc), so wrapping
/// the result a second time in [`focusable_trigger`] would register *two*
/// Tab stops and draw two concentric rings for what is visually one
/// control — confirmed by reading `Focusable::operate`, which calls
/// `content.operate(..)` (registering the inner one) before registering
/// itself. This bare icon has no focus mechanism of its own, so wrapping it
/// once here is exactly [`super::menu_button`](fn@super::menu_button)'s `PopoverTrigger::Click`
/// anchor as [`primitives::pick_list`](crate::primitives::pick_list)'s own trigger builds it
/// (`focusable_trigger` + `Popover` noticing the resulting
/// `shell.is_event_captured()` on Enter/Space/ArrowDown — see
/// `components::popover`'s `is_open_key`) — see `menu_button.rs`'s own doc
/// for why that generalization isn't made inside `menu_button` itself.
fn move_menu_trigger<'a, Message: Clone + 'a>(
    labels: &ReorderLabels,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let icon = icon_text(IconName::DotsThree, theme.sizing().icon_small)
        .style(theme.text_style(theme.colors().text_secondary));
    let padded: Element<'a, Message> = container(icon).padding(theme.spacing().xxs).into();
    let hoverable: Element<'a, Message> = iced::widget::mouse_area(padded)
        .interaction(iced::mouse::Interaction::Pointer)
        .into();
    let focusable: Element<'a, Message> = focusable_trigger(hoverable, theme.radii().small, theme);
    tooltip(focusable, labels.menu.clone(), TooltipPosition::Top, theme)
}

/// A list of items that can be reordered by dragging.
///
/// Each item gets a grip handle. Pressing it and moving a few pixels starts
/// a drag (a click moves nothing): the grabbed item floats with the pointer,
/// kept at the point it was grabbed, while the others shuffle to preview the
/// final order and a line marks its slot. Releasing anywhere drops it at
/// that preview (`on_drop(from, to)`, `to` being its index in the new order)
/// or, if nothing moved, publishes `on_drag_cancel`; so does Escape or the
/// window losing focus. `on_drag_move`'s point is relative to the list: the
/// pointer's X, and the floating copy's top as Y (see [`DragState`]).
///
/// The caller provides two copies of each item: one for the in-place list
/// and one for the floating overlay (iced elements can't be rendered twice).
///
/// Scrolling is handled by the ancestor scrollable — this component does not
/// add its own scrollable wrapper.
///
/// Plain drag-and-drop only — see [`reorderable_list_with`] for the same
/// list plus a keyboard-accessible per-row move menu and/or a "row pressed"
/// message.
#[allow(clippy::too_many_arguments)]
pub fn reorderable_list<'a, Message: Clone + 'a>(
    items: Vec<Element<'a, Message>>,
    floating_items: Vec<Element<'a, Message>>,
    drag_state: &DragState,
    on_drag_start: impl Fn(usize) -> Message + 'a,
    on_drag_move: impl Fn(Point) -> Message + 'a,
    on_drag_over: impl Fn(usize) -> Message + 'a,
    on_drop: impl Fn(usize, usize) -> Message + 'a,
    on_drag_cancel: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    reorderable_list_with(
        items,
        floating_items,
        drag_state,
        on_drag_start,
        on_drag_move,
        on_drag_over,
        on_drop,
        on_drag_cancel,
        ReorderOptions::default(),
        theme,
    )
}

/// [`reorderable_list`] plus optional extras — see [`ReorderOptions`]'s own
/// doc for what each one does. Identical drag-and-drop behavior either way;
/// `reorderable_list` itself is just this function called with
/// `ReorderOptions::default()`.
///
/// `on_item_press` only ever fires for a genuine background press: the
/// list captures a grip press before the row sees it, the move-menu
/// trigger's own `Popover`/`Focusable` capture their own press first,
/// and iced's `MouseArea::update` — the row's own outer area — calls
/// `content.update(..)` *before* checking `shell.is_event_captured()`
/// (confirmed by reading `iced_widget-0.14.2/src/mouse_area.rs`), so it
/// skips its own `on_press` whenever anything nested already claimed the
/// event — a control inside the caller's own `item` element included, with
/// no extra wiring needed here.
#[allow(clippy::too_many_arguments)]
pub fn reorderable_list_with<'a, Message: Clone + 'a>(
    items: Vec<Element<'a, Message>>,
    floating_items: Vec<Element<'a, Message>>,
    drag_state: &DragState,
    on_drag_start: impl Fn(usize) -> Message + 'a,
    on_drag_move: impl Fn(Point) -> Message + 'a,
    on_drag_over: impl Fn(usize) -> Message + 'a,
    on_drop: impl Fn(usize, usize) -> Message + 'a,
    on_drag_cancel: Message,
    options: ReorderOptions<'a, Message>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let on_drop: Rc<dyn Fn(usize, usize) -> Message + 'a> = Rc::new(on_drop);
    let ReorderOptions {
        move_menu,
        on_item_press,
        selected,
    } = options;
    let selection_fill = theme.selection_fill();
    // `list_row_pressable_selected`'s highlight radius (see `lists.rs`'s
    // `row_content`), so both kinds of selected row match.
    let selection_radius = (theme.radii_for(SurfaceLevel::Regular) - theme.spacing().xxs).max(0.0);
    let count = items.len();
    let dragging = drag_state.dragging.filter(|&from| from < count);
    let is_dragging = dragging.is_some();

    // Each row: grip, item, then the move menu. The grip is a plain icon:
    // the list itself turns a press on it into a drag.
    let rows = items
        .into_iter()
        .enumerate()
        .map(|(index, item)| {
            let grip = icon_text(IconName::DotsSixVertical, theme.sizing().icon_small).style(
                theme.text_style(if is_dragging {
                    theme.colors().accent
                } else {
                    theme.colors().text_secondary
                }),
            );

            // The item takes the row's free width, so a trailing move-menu
            // trigger sits at the row's end whatever width the caller's
            // item asks for.
            let mut item_row = row![grip, container(item).width(Length::Fill)]
                .spacing(theme.spacing().xs)
                .align_y(iced::Alignment::Center)
                .width(Length::Fill);

            // Move menu (keyboard-accessible drag alternative): trailing
            // trigger per row, only when there's somewhere to move to (a
            // single-row list has nothing to reorder, so it gets no trigger
            // at all). It stays during a drag, so no row changes size.
            if count > 1 {
                if let Some(labels) = &move_menu {
                    let trigger = move_menu_trigger(labels, theme);
                    let menu_items = move_menu_items(index, count, labels, on_drop.as_ref());
                    // A single shared key: at most one row's move menu is
                    // ever open at a time (opening a second one, like any
                    // other `Popover`-based panel, closes the first via its
                    // own outside-press-closes behavior first) — the exact
                    // assumption `primitives::pick_list`'s own fixed
                    // `"pick-list-menu"` instance key already documents.
                    item_row = item_row.push(menu_button(
                        trigger,
                        menu_items,
                        "reorderable-move-menu",
                        theme,
                    ));
                }
            }

            let fill = (selected == Some(index)).then_some(selection_fill);
            let styled = container(item_row)
                .padding(theme.spacing().xxs)
                .width(Length::Fill)
                .style(move |_: &iced::Theme| container::Style {
                    background: fill.map(Into::into),
                    border: iced::Border {
                        radius: selection_radius.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                });

            let mut area = iced::widget::mouse_area(styled);
            if let Some(on_item_press) = &on_item_press {
                area = area.on_press(on_item_press(index));
            }
            area.into()
        })
        .collect();

    let floating = dragging
        .and_then(|from| floating_items.into_iter().nth(from))
        .map(|item| floating_card(item, theme));

    let drag = dragging.map(|from| drag_list::Drag {
        from,
        over: drag_state.over,
        top: drag_state.cursor_y,
    });
    let shadow = theme.shadow(Elevation::Raised);
    let look = drag_list::Look {
        spacing: theme.spacing().xxs,
        grip_slop: theme.spacing().xxs,
        marker_color: theme.colors().accent,
        marker_thickness: MARKER_THICKNESS,
        shadow_reach: shadow.blur_radius + shadow.offset.x.abs().max(shadow.offset.y.abs()),
    };
    let callbacks = drag_list::Callbacks {
        on_drag_start: Box::new(on_drag_start),
        on_drag_move: Box::new(on_drag_move),
        on_drag_over: Box::new(on_drag_over),
        on_drop,
        on_drag_cancel,
    };
    DragList::new(rows, floating, drag, look, callbacks).into()
}

/// The dragged row's copy, floating above the list: the same elevation as
/// any Raised surface, on a theme-adaptive Base-tier fill.
fn floating_card<'a, Message: 'a>(
    item: Element<'a, Message>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let accent = theme.colors().accent;
    let radius = theme.radii().medium;
    let fill_style = theme.surface_style(SurfaceLevel::Base, Elevation::Flat);
    let fill_background = fill_style(&theme.iced_theme()).background;
    let shadow = theme.shadow(Elevation::Raised);

    let grip = icon_text(IconName::DotsSixVertical, theme.sizing().icon_small)
        .style(theme.text_style(accent));
    let content = row![grip, item]
        .spacing(theme.spacing().xs)
        .align_y(iced::Alignment::Center)
        .width(Length::Fill);

    container(content)
        .padding(theme.spacing().xs)
        .width(Length::Fill)
        .style(move |_: &iced::Theme| container::Style {
            background: fill_background,
            border: iced::Border {
                color: accent,
                width: 2.0,
                radius: radius.into(),
            },
            shadow,
            ..Default::default()
        })
        .into()
}

#[cfg(test)]
mod drag_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_targets_disables_up_and_top_on_the_first_row() {
        assert_eq!(move_targets(0, 5), [None, Some(1), None, Some(4)]);
    }

    #[test]
    fn move_targets_disables_down_and_bottom_on_the_last_row() {
        assert_eq!(move_targets(4, 5), [Some(3), None, Some(0), None]);
    }

    #[test]
    fn move_targets_enables_everything_in_the_middle() {
        assert_eq!(move_targets(2, 5), [Some(1), Some(3), Some(0), Some(4)]);
    }

    #[test]
    fn move_targets_disables_everything_for_a_single_row() {
        assert_eq!(move_targets(0, 1), [None, None, None, None]);
    }

    fn labels() -> ReorderLabels {
        ReorderLabels {
            menu: "Move".into(),
            move_up: "Move up".into(),
            move_down: "Move down".into(),
            move_to_top: "Move to top".into(),
            move_to_bottom: "Move to bottom".into(),
        }
    }

    #[test]
    fn move_menu_items_disables_rows_that_dont_apply() {
        let labels = labels();
        let items = move_menu_items(0, 3, &labels, &|from, to| (from, to));
        assert_eq!(items.len(), 4);
        // Move up / Move to top are disabled on the first row (no `on_select`).
        assert!(!items[0].is_selectable());
        assert!(items[1].is_selectable());
        assert!(!items[2].is_selectable());
        assert!(items[3].is_selectable());
    }

    #[test]
    fn move_menu_items_publishes_the_drop_targets_on_select() {
        let labels = labels();
        let items = move_menu_items(2, 5, &labels, &|from, to| (from, to));
        assert_eq!(items[0].select_message(), Some((2, 1)));
        assert_eq!(items[1].select_message(), Some((2, 3)));
        assert_eq!(items[2].select_message(), Some((2, 0)));
        assert_eq!(items[3].select_message(), Some((2, 4)));
    }
}
