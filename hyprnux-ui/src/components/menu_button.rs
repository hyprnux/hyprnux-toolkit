//! `menu_button` — a generic click-to-open dropdown menu: a `trigger`
//! element that toggles a floating, glass-backed list of [`MenuItem`] rows
//! below it. Built on [`super::popover::Popover`] in
//! [`super::popover::PopoverTrigger::Click`] mode (see that type's doc) —
//! the same "anchor + real-overlay floating panel" shape
//! `components::window_chrome`'s `ChromeStyle::Menu` popover already uses,
//! generalized here into a reusable, domain-free component per
//! `feedback_shared_ui_components` (project memory: missing UI mechanisms
//! belong in this crate as generic primitives/components, not one-off code
//! local to a single caller).
//!
//! Rows are hand-drawn by a single `canvas::Program` (`MenuList`), the
//! same technique `iced_widget::overlay::menu`'s own `List` widget uses
//! for its `hovered_option` (verified by reading that module's source) and
//! this crate's `components::window_chrome` glyphs already use for
//! font-metrics-independent drawing — not a `Column` of nested `Button`
//! elements. This is what lets mouse hover and `ArrowUp`/`ArrowDown`
//! keyboard navigation share exactly one piece of state (`highlighted:
//! Option<usize>`, tracked in the canvas's own per-frame `Program::State`,
//! persisted across frames, its picture cached per state by
//! `internal::state_cache::StateCache`) without needing a full element-tree
//! rebuild — and driven fresh from the current cursor
//! position on every `CursorMoved`, matching the exact approach
//! `iced_widget::overlay::menu::List::update` takes.
//!
//! `ArrowUp`/`ArrowDown` skip disabled rows entirely (`MenuList::
//! next_selectable`) — `draw`'s highlight rectangle and `mouse_interaction`'s
//! pointer cursor both require `on_select.is_some()`, so a disabled row
//! never shows a landable highlight and keyboard focus is never left
//! invisible there. `Enter` activates the highlighted row (a no-op if
//! nothing is highlighted). The `Program` marks a genuine selection
//! (`Enter` on a valid row, or a left click/tap on *any* row, selectable or
//! not) as `event::Status::Captured` — plain hover/arrow-key navigation
//! never captures — which is exactly the signal `Popover`'s `Click` trigger
//! mode uses to close the menu automatically after a selection, with no
//! coordination code needed between the two. A click on a disabled row
//! still captures (just publishes no message) so the tap is absorbed by the
//! open panel rather than falling through to whatever sits underneath it.
//! `Escape` closes without selecting, handled by `Popover` itself.
//!
//! The floating panel draws through
//! [`crate::internal::glass_backdrop::BackdropGlassProgram`] directly
//! (`theme.glass(Role::Menu)` — the fixed menu material, see
//! `crate::glass::looks`' module doc), never through
//! [`crate::primitives::glass_panel`]/[`crate::components::glass_item`]'s
//! compositor-upgrade path, falling back to the flat `Thick`/`Raised` tint
//! when the theme isn't in `MaterialMode::Glass` at all — see
//! [`menu_panel_surface`]'s doc for why the compositor path specifically is
//! never taken here (hyprglass has no per-item shape override yet, so a
//! menu would come out as a capsule with an unreadable tint).
//!
//! [`MenuItem::checked`] draws a leading checkmark in a row's icon column
//! instead of `icon` — the macOS pop-up-button convention
//! `primitives::pick_list`'s dropdown menu and a sort menu need, reusing this same
//! `MenuList`/[`menu_panel`] machinery rather than a second, parallel
//! implementation. Long lists (more than [`MAX_VISIBLE_ROWS`]) get a fixed
//! viewport height and scroll (mouse wheel, or `ArrowUp`/`ArrowDown`
//! carrying the highlight past the visible edge) with a thin scrollbar
//! drawn along the panel's right edge — see [`menu_panel`]'s doc.
//!
//! [`crate::components::glass_item`]: fn@crate::components::glass_item

use iced::alignment::Vertical;
use iced::mouse;
use iced::widget::canvas::{self, Geometry, Path, Text};
use iced::widget::{container, Canvas, Shader, Space, Stack};
use iced::{
    border, keyboard, touch, Background, Border, Color, Element, Event, Font, Length, Point,
    Rectangle, Renderer, Size, Theme,
};

use super::glass_item::{glass_item_with_hints, ItemHints};
use super::popover::{Popover, PopoverAlign, PopoverTrigger};
use crate::contrast::composite;
use crate::hyprland::HX_MENU_PRESET;
use crate::icons::{IconName, PHOSPHOR_FONT};
use crate::internal::glass_backdrop::BackdropGlassProgram;
use crate::internal::state_cache::StateCache;
use crate::internal::subsurface::{occluder, overlay_hint_shape, OverlayKind};
use crate::internal::text_fade::line_width;
use crate::primitives::glass::compositor_glass_active;
use crate::theme::{
    Elevation, FontRole, HyprnuxTheme, MaterialMode, OverlayGlass, Role, SurfaceLevel,
};

const PANEL_WIDTH: f32 = 220.0;
const H_PADDING: f32 = 12.0;
const ICON_COLUMN: f32 = 24.0;
/// A panel taller than this many rows switches to a fixed-height, scrolling
/// viewport instead of growing to fit every row — see [`menu_panel`].
const MAX_VISIBLE_ROWS: usize = 8;

/// The width a [`menu_panel`] row needs to show `label` uncut: the
/// leading padding and icon column, the label in the panel's own font, the
/// trailing padding. No trailing text counted.
pub(crate) fn menu_row_width(label: &str, theme: &HyprnuxTheme) -> f32 {
    let (font, size) = row_font(theme);
    H_PADDING + ICON_COLUMN + line_width(label, font, size) + H_PADDING
}

/// A row label's font and size. KDE "Menu" role: the resolved menu family,
/// at menu size, not the body text family/size (see `theme.fonts()`/
/// `typography().menu`'s docs).
fn row_font(theme: &HyprnuxTheme) -> (Font, f32) {
    (
        theme.font_at_weight(FontRole::Menu, theme.typography().weights.regular),
        theme.typography().menu,
    )
}

/// One row of a [`menu_button`] menu: an optional leading icon, a label,
/// the message published on selection, and whether it renders as a
/// destructive action (e.g. "Delete", "Forget network" — `danger` ink and
/// highlight instead of the neutral ones).
#[derive(Debug, Clone)]
pub struct MenuItem<Message> {
    icon: Option<IconName>,
    label: String,
    on_select: Option<Message>,
    destructive: bool,
    checked: bool,
    /// Text drawn at the row's right edge, dimmed — a shortcut.
    trailing: Option<String>,
    /// A divider above the row: it starts a new group.
    separated: bool,
}

impl<Message> MenuItem<Message> {
    /// A selectable row. `label` is `impl Into<String>` (the
    /// `button_with_icon`/`tooltip` convention) so a caller can pass an
    /// owned, translated string.
    pub fn new(icon: Option<IconName>, label: impl Into<String>, on_select: Message) -> Self {
        Self {
            icon,
            label: label.into(),
            on_select: Some(on_select),
            destructive: false,
            checked: false,
            trailing: None,
            separated: false,
        }
    }

    /// A row with no action — rendered dimmed, never selectable by mouse,
    /// keyboard or touch. Useful for a section's momentarily-unavailable
    /// entry (mirrors `list_row_pressable`'s `on_press: None` convention).
    pub fn disabled(icon: Option<IconName>, label: impl Into<String>) -> Self {
        Self {
            icon,
            label: label.into(),
            on_select: None,
            destructive: false,
            checked: false,
            trailing: None,
            separated: false,
        }
    }

    /// Marks this row as a destructive action — `danger` ink, `danger`
    /// highlight fill when active, matching
    /// `components::window_chrome::menu_row`'s `Close` treatment and
    /// `components::feedback::DialogActionKind::Destructive`.
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    /// Shows `text` (a shortcut, "Ctrl+S") dimmed at the row's right edge.
    pub fn trailing(mut self, text: impl Into<String>) -> Self {
        self.trailing = Some(text.into());
        self
    }

    /// Draws a divider above this row, starting a new group of rows.
    pub fn separated(mut self) -> Self {
        self.separated = true;
        self
    }

    /// Marks this row as the current selection: draws a leading checkmark
    /// in its icon column instead of `icon` — the macOS pop-up-button
    /// convention `primitives::pick_list`'s dropdown uses, and a sort menu
    /// opened from `primitives::menu_trigger` ("Sort: A–Z ▾").
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }
}

#[cfg(test)]
impl<Message: Clone> MenuItem<Message> {
    /// Test-only introspection of the crate-private `on_select` field —
    /// lets `components::reorderable`'s own unit tests assert which move-
    /// menu rows come out disabled without a running `MenuList`/`Popover`.
    pub(crate) fn is_selectable(&self) -> bool {
        self.on_select.is_some()
    }

    /// Test-only introspection of the crate-private `on_select` field —
    /// see [`Self::is_selectable`]'s doc.
    pub(crate) fn select_message(&self) -> Option<Message> {
        self.on_select.clone()
    }
}

/// A click-to-open dropdown menu anchored to `trigger`. See the module doc
/// for the interaction contract (click/tap to open and toggle, outside
/// click or `Escape` to dismiss, `ArrowUp`/`ArrowDown`/`Enter` to
/// navigate/activate).
///
/// `label` (e.g. `"wifi-row-menu"`) names its glass in logs, see
/// [`crate::primitives::glass_panel`].
pub fn menu_button<'a, Message: Clone + 'a>(
    trigger: impl Into<Element<'a, Message>>,
    items: Vec<MenuItem<Message>>,
    label: &'static str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    menu_button_impl(trigger, items, label, theme, false)
}

/// Same as [`menu_button`], but starts with its menu already open (see
/// [`Popover::force_open`]) instead of waiting for a click. Not a normal
/// product affordance — for a scenario that needs a `menu_button`'s panel
/// visible without a live pointer, e.g. `showcase`'s `--open-menu`
/// deterministically exercising the compositor z-order handling against another,
/// already-drawn `glass_item` it overlaps.
pub fn menu_button_opened<'a, Message: Clone + 'a>(
    trigger: impl Into<Element<'a, Message>>,
    items: Vec<MenuItem<Message>>,
    label: &'static str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    menu_button_impl(trigger, items, label, theme, true)
}

/// [`menu_button`] with a panel `width` wide, for rows that carry more
/// than a label (an app menu's shortcuts); `force_open` as in
/// [`menu_button_opened`].
pub(crate) fn menu_button_wide<'a, Message: Clone + 'a>(
    trigger: impl Into<Element<'a, Message>>,
    items: Vec<MenuItem<Message>>,
    width: f32,
    label: &'static str,
    theme: &HyprnuxTheme,
    force_open: bool,
) -> Element<'a, Message> {
    menu_button_panel(trigger, items, width, label, theme, force_open)
}

fn menu_button_impl<'a, Message: Clone + 'a>(
    trigger: impl Into<Element<'a, Message>>,
    items: Vec<MenuItem<Message>>,
    label: &'static str,
    theme: &HyprnuxTheme,
    force_open: bool,
) -> Element<'a, Message> {
    menu_button_panel(trigger, items, PANEL_WIDTH, label, theme, force_open)
}

fn menu_button_panel<'a, Message: Clone + 'a>(
    trigger: impl Into<Element<'a, Message>>,
    items: Vec<MenuItem<Message>>,
    width: f32,
    label: &'static str,
    theme: &HyprnuxTheme,
    force_open: bool,
) -> Element<'a, Message> {
    let radius = theme.radii().medium;
    let panel = menu_panel(items, Length::Fixed(width), radius, label, theme);

    Popover::new(trigger, panel)
        .trigger(PopoverTrigger::Click)
        .align(PopoverAlign::Start)
        .gap(theme.spacing().xxs)
        .force_open(force_open)
        .into()
}

/// Builds a menu/dropdown panel: the row-list-plus-material machinery
/// shared by [`menu_button`] and `primitives::pick_list`'s popover menu —
/// see the module doc. `width` is the panel's own rendered width (a fixed
/// pixel width for `menu_button`; `primitives::pick_list` instead relies on
/// `Popover::match_anchor_width` and passes `Length::Fill`, letting the
/// popover pin it to the trigger's own measured width). `radius`/
/// `label` are threaded straight through to [`menu_panel_surface`] —
/// `radius` so a caller's own intended corner (`menu_button`'s
/// `theme.radii().medium`; `pick_list`'s `theme.radii_for(SurfaceLevel::
/// Regular)`, matching its trigger's own frame) never drifts from what the
/// panel actually draws.
pub(crate) fn menu_panel<'a, Message: Clone + 'a>(
    items: Vec<MenuItem<Message>>,
    width: Length,
    radius: f32,
    label: &'static str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let colors = theme.colors();
    let row_height = theme.sizing().nav_item_height;
    // See `MAX_VISIBLE_ROWS`'s doc: past that many rows the panel stops
    // growing and `MenuList` scrolls internally instead.
    let visible_rows = items.len().clamp(1, MAX_VISIBLE_ROWS);
    let viewport_height = row_height * visible_rows as f32;
    let (label_font, label_size) = row_font(theme);

    let list = MenuList {
        items,
        row_height,
        ink: colors.text_primary,
        secondary_ink: colors.text_secondary,
        danger: colors.danger,
        disabled_ink: colors.text_disabled,
        separator: colors.border_subtle,
        highlight: Color {
            a: 0.10,
            ..colors.text_primary
        },
        danger_highlight: Color {
            a: 0.14,
            ..colors.danger
        },
        scrollbar_track: colors.border_subtle,
        scrollbar_thumb: colors.border_emphasis,
        label_font,
        label_size,
        icon_size: theme.sizing().icon_small,
        cache: StateCache::default(),
    };

    let canvas: Element<'a, Message> = Canvas::new(list)
        .width(width)
        .height(Length::Fixed(viewport_height))
        .into();

    menu_panel_surface(canvas, width, viewport_height, radius, label, theme)
}

/// Glass-or-flat-fallback surface behind a menu panel's rows.
///
/// Draws through [`BackdropGlassProgram`] directly — the same in-app shader
/// every `glass_item` falls back to — rather than
/// [`crate::primitives::glass_panel`]/[`crate::components::glass_item`],
/// which would let it upgrade to real compositor glass whenever a host is
/// connected. A menu specifically must never take that path: it would
/// show up as "transparent, no effect". hyprglass has no per-item shape
/// override yet (see `primitives::glass::compositor_glass_active`'s doc),
/// so every compositor glass item renders as a capsule at `min(w,h)/2` of
/// its own box regardless of `radius`
/// below — wrong for a rectangular row-list panel — and its `item-clear`
/// preset is tuned for a small decorative pill, not text-heavy rows that
/// must stay legible over whatever busy content sits behind them. This is
/// the exact same reasoning `components::feedback::modal_overlay`'s scrim
/// doc gives for skipping the same path (read it) — a full-window scrim and
/// a small menu panel arrive at the same conclusion from different angles
/// (aspect ratio there, per-item shape/tint here).
///
/// The border overlay is `Stack`ed on top of the shader rather than a
/// `container` style wrapping it (the same technique `components::
/// action_bar`'s `glass_bar` helper uses), so the border survives the
/// shader's own edge antialiasing.
///
/// `pub(crate)` (not `fn`, unqualified) so `components::option_picker`
/// reuses this exact surface behind its own search-field-plus-rows panel,
/// rather than duplicating the glass/flat fallback split.
///
/// The in-app-shader branch (this function's non-`Compositor` return)
/// wraps its whole panel in `internal::subsurface::occluder`, so an
/// already-drawn `glass_item` this panel happens to overlap correctly falls
/// back to in-app glass while covered — see `glass_item.rs`'s module doc,
/// "occluded" section.
///
/// [`crate::components::glass_item`]: fn@crate::components::glass_item
pub(crate) fn menu_panel_surface<'a, Message: 'a>(
    content: Element<'a, Message>,
    width: Length,
    height: f32,
    radius: f32,
    label: &'static str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let height = Length::Fixed(height);

    if matches!(theme.material_mode(), MaterialMode::Glass(_)) {
        let preset = theme.glass(Role::Menu).with_corner_radius(radius);

        if theme.overlay_glass() == OverlayGlass::Compositor {
            // **Experimental** (see `OverlayGlass`'s doc) — real compositor
            // glass via `glass_item_with_hints`, same
            // `preset`/`label` as the fallback shader below, so a
            // frame where the compositor path can't actually be taken
            // (`!compositor_glass_active()`) still draws pixel-identical to
            // it. The panel already has an exact known size here
            // (`width`/`height`, from the row count above), unlike the
            // dialog panel — no sizing trick needed.
            //
            // Hints the compositor with the fixed menu preset, plus this panel's own
            // corner radius on all four corners — harmless on a plugin that doesn't
            // implement the hint protocol (every request is a documented no-op). No border
            // overlay on this branch: see `primitives::glass::compositor_glass_active`'s doc.
            let hints = ItemHints {
                preset: Some(HX_MENU_PRESET.to_string()),
                shape: overlay_hint_shape(OverlayKind::Menu, radius),
            };
            let glass = glass_item_with_hints(content, width, height, preset, label, hints);
            return if compositor_glass_active() {
                glass
            } else {
                Stack::new()
                    .push(glass)
                    .push(menu_border(radius, theme))
                    .width(width)
                    .height(height)
                    .into()
            };
        }

        let panel: Element<'a, Message> = Stack::new()
            .push(menu_glass(radius, label, theme))
            .push(content)
            .push(menu_border(radius, theme))
            .width(width)
            .height(height)
            .into();

        // In-app path only — see `glass_item.rs`'s module doc, "occluded"
        // section: marks this panel's own bounds so a `glass_item` sitting
        // underneath it (e.g. an earlier-drawn `glass_item` this menu
        // happens to overlap) falls back to in-app glass while covered,
        // instead of its subsurface painting straight through this panel.
        occluder(panel)
    } else {
        container(content)
            .width(width)
            .height(height)
            .style(menu_flat_style(radius, theme))
            .into()
    }
}

/// The in-app menu glass (`Role::Menu`) filling its bounds: the bottom
/// layer of [`menu_panel_surface`] and `popover_panel`.
pub(crate) fn menu_glass<'a, Message: 'a>(
    radius: f32,
    label: &'static str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let preset = theme.glass(Role::Menu).with_corner_radius(radius);
    Shader::new(BackdropGlassProgram::new(preset, label))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// A menu surface's hairline border filling its bounds, stacked over the
/// glass so the border survives the shader's own edge antialiasing (the
/// technique `components::action_bar`'s `glass_bar` uses too). One
/// definition, so the border reads the same over the in-app shader and over
/// `glass_item`'s fallback shader.
pub(crate) fn menu_border<'a, Message: 'a>(
    radius: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let border = menu_border_line(radius, theme);
    container(Space::new().width(Length::Fill).height(Length::Fill))
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_theme: &Theme| container::Style {
            border,
            ..Default::default()
        })
        .into()
}

/// The flat menu surface outside `MaterialMode::Glass`: the `Thick`/
/// `Raised` tint with the hairline border, mixed over the window's opaque
/// tint so the panel is fully opaque. `Thick` alone is 0.94 (dark) / 0.95
/// (light): with no blur to soften it, the page's text under an open menu
/// would show through it, sharp.
pub(crate) fn menu_flat_style(
    radius: f32,
    theme: &HyprnuxTheme,
) -> impl Fn(&Theme) -> container::Style + 'static {
    let base_style = theme.surface_style(SurfaceLevel::Thick, Elevation::Raised);
    let border = menu_border_line(radius, theme);
    let ground = theme.opaque_base();
    move |t: &Theme| {
        let style = base_style(t);
        let background = match style.background {
            Some(Background::Color(tint)) => composite(tint, ground),
            _ => ground,
        };
        container::Style {
            background: Some(background.into()),
            border,
            ..style
        }
    }
}

fn menu_border_line(radius: f32, theme: &HyprnuxTheme) -> Border {
    Border {
        color: theme.colors().border_subtle,
        width: 1.0,
        radius: radius.into(),
    }
}

/// Hand-drawn row list — see the module doc for why this is a single
/// `canvas::Program` rather than nested `Button`s.
struct MenuList<Message> {
    items: Vec<MenuItem<Message>>,
    row_height: f32,
    ink: Color,
    secondary_ink: Color,
    danger: Color,
    disabled_ink: Color,
    separator: Color,
    highlight: Color,
    danger_highlight: Color,
    /// See `MenuList::draw`'s scrollbar track/thumb — reuses
    /// `theme.scrollbar_style()`'s own two tokens, so a scrolled menu's bar
    /// reads as the same control as `themed_scrollable`'s everywhere else.
    scrollbar_track: Color,
    scrollbar_thumb: Color,
    label_font: Font,
    label_size: f32,
    icon_size: f32,
    cache: StateCache<MenuListState>,
}

/// Which row is current — mouse hover and keyboard navigation share this
/// one field, matching `iced_widget::overlay::menu::List`'s own
/// `hovered_option` convention. `scroll_offset` is `None` until the first
/// wheel/keyboard scroll ever touches this list — see
/// [`MenuList::effective_scroll`]'s doc for why the *initial* (pre-
/// interaction) scroll position is computed on the fly in `draw`/`update`
/// instead of being seeded here.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct MenuListState {
    highlighted: Option<usize>,
    scroll_offset: Option<f32>,
}

impl<Message> MenuList<Message> {
    /// Advances from `current` by `step` positions (mod `len`), skipping
    /// disabled rows (`on_select.is_none()`), so `ArrowUp`/`ArrowDown` never
    /// land keyboard focus on a row that draws no highlight at all (see
    /// `draw`'s `active` check, which also requires `on_select.is_some()`).
    /// `step` is `1` for `ArrowDown`, `len - 1` for `ArrowUp` (i.e. -1 mod
    /// `len`) — with `current: None` this reproduces the previous
    /// unconditional `map_or(0, ..)` / `map_or(len - 1, ..)` starting point
    /// when every row happens to be selectable. Returns `None` when no row
    /// in the list is selectable at all (highlight then stays put).
    fn next_selectable(&self, current: Option<usize>, len: usize, step: usize) -> Option<usize> {
        let start = current.unwrap_or(if step == 1 { len - 1 } else { 0 });
        let mut i = start;
        for _ in 0..len {
            i = (i + step) % len;
            if self
                .items
                .get(i)
                .is_some_and(|item| item.on_select.is_some())
            {
                return Some(i);
            }
        }
        None
    }

    /// The list's full, unscrolled content height.
    fn content_height(&self) -> f32 {
        self.row_height * self.items.len().max(1) as f32
    }

    /// The largest valid scroll offset for a `viewport_height`-tall window —
    /// `0.0` whenever every row already fits (nothing to scroll).
    fn max_scroll(&self, viewport_height: f32) -> f32 {
        (self.content_height() - viewport_height).max(0.0)
    }

    /// Where this list should sit scrolled to *before* any wheel/keyboard
    /// interaction has ever touched it — the row carrying `checked` (macOS
    /// pop-up-button "open already scrolled to the current selection"), or
    /// the top if none does.
    ///
    /// This is computed purely from `self`/`viewport_height`, never written
    /// into `MenuListState`, because there is nowhere to write it that runs
    /// early enough: `canvas::Program::State: Default` (see
    /// `iced_widget-0.14.2/src/canvas/program.rs`) is what `Canvas::state()`
    /// calls to build a fresh `MenuListState`, and `Default::default()` has
    /// no way to see *this* `MenuList` instance's own `items`/`checked` flag
    /// — the same "`Widget::state()` runs once, from data a bare `Default`
    /// impl can't reach" shape of problem `Popover::force_open`'s doc
    /// describes solving by overriding `state()` directly. A bare `Canvas`
    /// widget gives this `Program` no such override, so both `Self::draw`
    /// and `Self::update` instead call [`Self::effective_scroll`], which
    /// falls back to this function exactly while `state.scroll_offset` is
    /// still `None` — a purely functional substitute that needs no mutation
    /// at all, and stops applying the instant a real scroll happens.
    fn initial_scroll(&self, viewport_height: f32) -> f32 {
        let max_scroll = self.max_scroll(viewport_height);
        let Some(index) = self.items.iter().position(|item| item.checked) else {
            return 0.0;
        };
        let row_bottom = (index + 1) as f32 * self.row_height;
        (row_bottom - viewport_height).clamp(0.0, max_scroll)
    }

    /// The scroll offset to actually draw/hit-test against this frame —
    /// [`Self::initial_scroll`] until the first real scroll, `state`'s own
    /// value after that.
    fn effective_scroll(&self, state: &MenuListState, viewport_height: f32) -> f32 {
        state
            .scroll_offset
            .unwrap_or_else(|| self.initial_scroll(viewport_height))
    }

    /// Nudges `current` by the least amount needed to bring `row` fully
    /// into a `viewport_height`-tall window — used after `ArrowUp`/
    /// `ArrowDown` moves the highlight, so keyboard focus is never left
    /// scrolled out of view (the same guarantee `next_selectable` already
    /// gives against landing on a row that draws no highlight at all).
    fn scroll_into_view(&self, current: f32, row: usize, viewport_height: f32) -> f32 {
        let row_top = row as f32 * self.row_height;
        let row_bottom = row_top + self.row_height;
        let max_scroll = self.max_scroll(viewport_height);
        if row_top < current {
            row_top.clamp(0.0, max_scroll)
        } else if row_bottom > current + viewport_height {
            (row_bottom - viewport_height).clamp(0.0, max_scroll)
        } else {
            current
        }
    }
}

impl<Message: Clone> canvas::Program<Message> for MenuList<Message> {
    type State = MenuListState;

    fn update(
        &self,
        state: &mut MenuListState,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let len = self.items.len();
        if len == 0 {
            return None;
        }
        let viewport_height = bounds.height;

        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some(position) = cursor.position_in(bounds) {
                    let scroll = self.effective_scroll(state, viewport_height);
                    let row = (((position.y + scroll) / self.row_height) as usize).min(len - 1);
                    if state.highlighted != Some(row) {
                        state.highlighted = Some(row);
                        return Some(canvas::Action::request_redraw());
                    }
                }
                None
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                // Matches `iced_widget::scrollable`'s own sign convention
                // for this event (verified against
                // `iced_widget-0.14.2/src/scrollable.rs`) so a menu scrolls
                // the same direction a real `themed_scrollable` would.
                if !cursor.is_over(bounds) {
                    return None;
                }
                let max_scroll = self.max_scroll(viewport_height);
                if max_scroll <= 0.0 {
                    return None;
                }
                let dy = match *delta {
                    mouse::ScrollDelta::Lines { y, .. } => -y * 60.0,
                    mouse::ScrollDelta::Pixels { y, .. } => -y,
                };
                let current = self.effective_scroll(state, viewport_height);
                state.scroll_offset = Some((current + dy).clamp(0.0, max_scroll));
                Some(canvas::Action::request_redraw().and_capture())
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, .. }) => match key {
                keyboard::Key::Named(keyboard::key::Named::ArrowDown) => {
                    let next = self.next_selectable(state.highlighted, len, 1);
                    if let Some(next) = next {
                        state.highlighted = Some(next);
                        let scroll = self.effective_scroll(state, viewport_height);
                        state.scroll_offset =
                            Some(self.scroll_into_view(scroll, next, viewport_height));
                        Some(canvas::Action::request_redraw())
                    } else {
                        None
                    }
                }
                keyboard::Key::Named(keyboard::key::Named::ArrowUp) => {
                    let prev = self.next_selectable(state.highlighted, len, len - 1);
                    if let Some(prev) = prev {
                        state.highlighted = Some(prev);
                        let scroll = self.effective_scroll(state, viewport_height);
                        state.scroll_offset =
                            Some(self.scroll_into_view(scroll, prev, viewport_height));
                        Some(canvas::Action::request_redraw())
                    } else {
                        None
                    }
                }
                keyboard::Key::Named(keyboard::key::Named::Enter) => state
                    .highlighted
                    .and_then(|i| self.items.get(i))
                    .and_then(|item| item.on_select.clone())
                    .map(|message| canvas::Action::publish(message).and_capture()),
                _ => None,
            },
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. }) => {
                let position = match event {
                    Event::Touch(touch::Event::FingerPressed { position, .. }) => bounds
                        .contains(*position)
                        .then(|| Point::new(position.x - bounds.x, position.y - bounds.y)),
                    _ => cursor.position_in(bounds),
                };
                position.map(|position| {
                    let scroll = self.effective_scroll(state, viewport_height);
                    let row = (((position.y + scroll) / self.row_height) as usize).min(len - 1);
                    // A click physically inside the open panel is always
                    // absorbed here, selectable row or not — a click on a
                    // disabled row is a no-op tap, not an event that should
                    // fall through to whatever's rendered underneath the
                    // floating panel (`Popover`'s Click-outside-press branch
                    // only treats a click as "outside" when it misses both
                    // the popup and the anchor bounds, so an inside miss
                    // like this one needs its own capture).
                    match self.items.get(row).and_then(|item| item.on_select.clone()) {
                        Some(message) => canvas::Action::publish(message).and_capture(),
                        None => canvas::Action::capture(),
                    }
                })
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &MenuListState,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        // `highlighted`/`scroll_offset` change without a view rebuild, so
        // the cache is keyed on `state` (see `StateCache`).
        let scroll = self.effective_scroll(state, bounds.height);
        let content_height = self.content_height();
        let scrollable = content_height > bounds.height + 0.5;

        let geometry = self.cache.draw(renderer, bounds.size(), state, |frame| {
            for (i, item) in self.items.iter().enumerate() {
                let row_top = self.row_height * i as f32 - scroll;
                if row_top + self.row_height < 0.0 || row_top > bounds.height {
                    continue;
                }
                // Before any hover/keyboard interaction has ever touched
                // this list (`state.highlighted: None`), the row carrying
                // `checked` shows the same highlight a real hover would —
                // the macOS pop-up-button "already highlighted on the
                // current selection" look — computed here purely from
                // `item.checked`, for the identical "nowhere earlier to
                // seed this" reason `initial_scroll`'s doc gives. Every
                // `menu_button` row leaves `checked` false, so this changes
                // nothing for that existing caller.
                let active = match state.highlighted {
                    Some(h) => h == i,
                    None => item.checked,
                } && item.on_select.is_some();
                let disabled = item.on_select.is_none();

                if active {
                    let fill = if item.destructive {
                        self.danger_highlight
                    } else {
                        self.highlight
                    };
                    frame.fill(
                        &Path::rounded_rectangle(
                            Point::new(4.0, row_top + 2.0),
                            Size::new(bounds.width - 8.0, self.row_height - 4.0),
                            border::radius(6.0),
                        ),
                        fill,
                    );
                }

                let ink = if disabled {
                    self.disabled_ink
                } else if item.destructive {
                    self.danger
                } else {
                    self.ink
                };

                let mut x = H_PADDING;
                if item.checked {
                    frame.fill_text(Text {
                        content: IconName::Check.codepoint().to_string(),
                        position: Point::new(x, row_top + self.row_height / 2.0),
                        size: self.icon_size.into(),
                        color: ink,
                        font: PHOSPHOR_FONT,
                        align_y: Vertical::Center,
                        ..Text::default()
                    });
                } else if let Some(icon) = item.icon {
                    frame.fill_text(Text {
                        content: icon.codepoint().to_string(),
                        position: Point::new(x, row_top + self.row_height / 2.0),
                        size: self.icon_size.into(),
                        color: if disabled {
                            self.disabled_ink
                        } else {
                            self.secondary_ink
                        },
                        font: PHOSPHOR_FONT,
                        align_y: Vertical::Center,
                        ..Text::default()
                    });
                }
                x += ICON_COLUMN;

                frame.fill_text(Text {
                    content: item.label.clone(),
                    position: Point::new(x, row_top + self.row_height / 2.0),
                    size: self.label_size.into(),
                    color: ink,
                    font: self.label_font,
                    align_y: Vertical::Center,
                    ..Text::default()
                });

                if let Some(trailing) = &item.trailing {
                    frame.fill_text(Text {
                        content: trailing.clone(),
                        position: Point::new(
                            bounds.width - H_PADDING,
                            row_top + self.row_height / 2.0,
                        ),
                        size: self.label_size.into(),
                        color: if disabled {
                            self.disabled_ink
                        } else {
                            self.secondary_ink
                        },
                        font: self.label_font,
                        align_x: iced::widget::text::Alignment::Right,
                        align_y: Vertical::Center,
                        ..Text::default()
                    });
                }

                if item.separated && i > 0 {
                    frame.fill(
                        &Path::rectangle(
                            Point::new(H_PADDING, row_top),
                            Size::new(bounds.width - 2.0 * H_PADDING, 1.0),
                        ),
                        self.separator,
                    );
                }
            }

            if scrollable {
                const TRACK_WIDTH: f32 = 3.0;
                const TRACK_INSET: f32 = 3.0;
                let track_x = bounds.width - TRACK_INSET - TRACK_WIDTH;
                frame.fill(
                    &Path::rectangle(
                        Point::new(track_x, 0.0),
                        Size::new(TRACK_WIDTH, bounds.height),
                    ),
                    self.scrollbar_track,
                );

                let max_scroll = self.max_scroll(bounds.height).max(1.0);
                let thumb_height =
                    (bounds.height * bounds.height / content_height).clamp(24.0, bounds.height);
                let thumb_y = (scroll / max_scroll) * (bounds.height - thumb_height);
                frame.fill(
                    &Path::rounded_rectangle(
                        Point::new(track_x, thumb_y),
                        Size::new(TRACK_WIDTH, thumb_height),
                        border::radius(TRACK_WIDTH / 2.0),
                    ),
                    self.scrollbar_thumb,
                );
            }
        });

        vec![geometry]
    }

    fn mouse_interaction(
        &self,
        state: &MenuListState,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        // Matches `draw`'s `active` condition: only a *selectable*
        // highlighted row shows the pointer cursor, so the affordance never
        // disagrees with the (absent) highlight rectangle on a disabled row.
        let over_selectable = state
            .highlighted
            .and_then(|i| self.items.get(i))
            .is_some_and(|item| item.on_select.is_some());

        if cursor.is_over(bounds) && over_selectable {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flat_menu_is_opaque_so_the_page_never_shows_through() {
        for dark in [true, false] {
            let mut theme = HyprnuxTheme::new(false);
            theme.set_dark(dark);
            assert_eq!(theme.material_mode(), MaterialMode::Opaque);
            let tint = theme.surface_fill(SurfaceLevel::Thick);
            assert!(tint.a < 1.0, "Thick alone lets the page through");
            let style = menu_flat_style(8.0, &theme)(&Theme::Dark);
            let Some(Background::Color(fill)) = style.background else {
                panic!("a colour fill");
            };
            assert_eq!(fill, composite(tint, theme.opaque_base()), "dark={dark}");
            assert_eq!(fill.a, 1.0, "dark={dark}");
        }
    }

    fn item(checked: bool) -> MenuItem<()> {
        MenuItem::new(None, "row", ()).checked(checked)
    }

    fn list(items: Vec<MenuItem<()>>, row_height: f32) -> MenuList<()> {
        MenuList {
            items,
            row_height,
            ink: Color::BLACK,
            secondary_ink: Color::BLACK,
            danger: Color::BLACK,
            disabled_ink: Color::BLACK,
            separator: Color::BLACK,
            highlight: Color::BLACK,
            danger_highlight: Color::BLACK,
            scrollbar_track: Color::BLACK,
            scrollbar_thumb: Color::BLACK,
            label_font: Font::default(),
            label_size: 14.0,
            icon_size: 14.0,
            cache: StateCache::default(),
        }
    }

    #[test]
    fn max_scroll_is_zero_when_every_row_already_fits() {
        let list = list(vec![item(false); 3], 20.0);
        assert_eq!(list.max_scroll(200.0), 0.0);
    }

    #[test]
    fn max_scroll_is_the_overflow_amount_when_content_is_taller() {
        let list = list(vec![item(false); 10], 20.0);
        // content = 10 * 20 = 200, viewport = 80 -> 120 left to scroll.
        assert_eq!(list.max_scroll(80.0), 120.0);
    }

    #[test]
    fn initial_scroll_is_zero_with_no_checked_row() {
        let list = list(vec![item(false); 10], 20.0);
        assert_eq!(list.initial_scroll(80.0), 0.0);
    }

    #[test]
    fn initial_scroll_is_zero_when_the_checked_row_is_already_visible() {
        let mut items = vec![item(false); 10];
        items[1] = item(true);
        let list = list(items, 20.0);
        assert_eq!(list.initial_scroll(80.0), 0.0);
    }

    #[test]
    fn initial_scroll_brings_a_late_checked_row_to_the_bottom_edge() {
        let mut items = vec![item(false); 10];
        items[9] = item(true); // row_bottom = 200
        let list = list(items, 20.0);
        // 200 - 80 viewport = 120, which is also this list's own max_scroll.
        assert_eq!(list.initial_scroll(80.0), 120.0);
    }

    #[test]
    fn scroll_into_view_scrolls_up_when_the_row_is_above_the_viewport() {
        let list = list(vec![item(false); 10], 20.0);
        assert_eq!(list.scroll_into_view(100.0, 2, 80.0), 40.0);
    }

    #[test]
    fn scroll_into_view_scrolls_down_when_the_row_is_below_the_viewport() {
        let list = list(vec![item(false); 10], 20.0);
        assert_eq!(list.scroll_into_view(0.0, 9, 80.0), 120.0);
    }

    #[test]
    fn scroll_into_view_leaves_the_offset_untouched_when_already_visible() {
        let list = list(vec![item(false); 10], 20.0);
        assert_eq!(list.scroll_into_view(40.0, 3, 80.0), 40.0);
    }

    #[test]
    fn next_selectable_skips_disabled_rows() {
        let items = vec![
            MenuItem::new(None, "a", ()),
            MenuItem::disabled(None, "b"),
            MenuItem::new(None, "c", ()),
        ];
        let list = list(items, 20.0);
        assert_eq!(list.next_selectable(Some(0), 3, 1), Some(2));
        assert_eq!(list.next_selectable(Some(2), 3, 2), Some(0));
    }

    #[test]
    fn next_selectable_is_none_when_nothing_is_selectable() {
        let items = vec![MenuItem::disabled(None, "a"), MenuItem::disabled(None, "b")];
        let list = list(items, 20.0);
        assert_eq!(list.next_selectable(None, 2, 1), None);
    }
}
