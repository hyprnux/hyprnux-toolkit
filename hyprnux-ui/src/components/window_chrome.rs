use iced::alignment::{Horizontal, Vertical};
use iced::mouse::{self, Interaction as Cursor};
use iced::widget::button::Status as ButtonStatus;
use iced::widget::canvas::{self, Frame, Geometry, LineCap, Path, Stroke};
use iced::widget::{
    button as iced_button, column, container, row, text, Canvas, MouseArea, Row, Space, Stack,
};
use iced::window::Direction;
use iced::{
    Alignment, Background, Color, Element, Length, Point, Rectangle, Renderer, Size, Theme,
};

use crate::components::popover::{Popover, PopoverAlign};
use crate::theme::{Elevation, FontRole, HyprnuxTheme, SurfaceLevel};

/// Action emitted by the window chrome control cluster —
/// intentionally free of any Hyprland/window-system wiring. A consumer maps
/// each variant to the real dispatch (`iced::window::close`,
/// `hyprctl dispatch togglefloating …`, etc.) in its own `update()`; this
/// crate never shells out or calls `iced::window` itself; `chrome::Controller`
/// does that wiring for an app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChromeAction {
    Close,
    ToggleFloating,
    TogglePin,
    ToggleFullscreen,
    Drag,
    /// The pointer entered (`true`) or left (`false`) the control cluster
    /// as a whole — drives the idle-neutral / hovered-colored+glyph reveal
    /// Pure local UI state: `chrome::Controller` just flips
    /// its own `hovered` field and never dispatches anything for it. For
    /// `ChromeStyle::Handle`, this is also what swaps the bar for the dots.
    ClusterHover(bool),
}

/// Live per-window state the chrome cluster renders against. Fetched once
/// on window-focus-gained and once immediately after any chrome-button
/// press (optimistic update, single verification round-trip) — never
/// polled per-frame or per-render.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChromeState {
    pub floating: bool,
    pub pinned: bool,
    pub fullscreen: bool,
}

/// When the chrome strip renders at all.
///
/// Doubles as `Appearance::window_controls` (`hyprnux_ui::appearance`) —
/// serialized lowercase (`"always"`/`"auto"`/`"hidden"`) to match this
/// codebase's JSON-enum convention (see `hyprnux-shell/config/default.json`'s
/// `"floatingStyle"`/`"barPosition"`).
///
/// Defined in `hyprnux-appearance` since `Appearance` itself stores it;
/// re-exported here so the path
/// `hyprnux_ui::components::window_chrome::ChromeVisibility` resolves too.
pub use hyprnux_appearance::appearance::ChromeVisibility;

/// Which visual family the control cluster renders as — see its doc in
/// `hyprnux-appearance`, which defines it since `Appearance` stores it;
/// re-exported here for the same reason as [`ChromeVisibility`] above.
pub use hyprnux_appearance::appearance::ChromeStyle;

/// Where the controls sit along the window's top edge — see its doc in
/// `hyprnux-appearance`.
pub use hyprnux_appearance::appearance::WindowControlsSide;

/// Specimen-only forced hover state for the showcase's static "Chrome
/// styles" board (Task C, `examples/showcase/pages/window_chrome.rs`) — lets
/// a cell render a hover look deterministically, without a real pointer
/// over it, so it can be screenshotted and cropped reliably. Never
/// constructed by production chrome: `window_controls_cluster`
/// always drive `build_cluster` with `forced: None` (see that function),
/// which makes every button/glyph fall back to real `iced` hover state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForcedHover {
    /// Idle: no hover anywhere in the cluster.
    None,
    /// The cluster-wide hover baseline — for `Dots`, every glyph reveals in
    /// neutral ink with no item singled out; for `Handle`, the bar gives
    /// way to those same dots; for `Menu`, this is "open, no row hovered"
    /// (the popover panel shown, every row in its neutral ink).
    Cluster,
    /// One specific item forced active (its own semantic color/highlight +
    /// ink), siblings left at the `Cluster` baseline. For `Menu`, this
    /// means the popover is open with that one row's background/ink
    /// highlighted (danger fill + white ink for `Close`).
    Item(ChromeAction),
}

/// The window chrome's settings: what `chrome::Controller` reads from the
/// theme and passes to the controls.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ChromeConfig {
    /// Show the window title: the composed shell's sidebar brand
    /// (`components::sidebar_draggable`). Drawn with
    /// `typography().window_title`/`text_primary`/
    /// `theme.fonts().window_title` Medium — KDE "Window title" role.
    /// Default `false`.
    pub show_title: bool,
    pub visibility: ChromeVisibility,
    pub state: ChromeState,
    /// Whether the pointer is over the control cluster — set by
    /// `chrome::Controller` from its own `ClusterHover` handling, never
    /// fetched from Hyprland. `false` (idle-neutral) by
    /// default.
    pub hovered: bool,
    /// Which visual family to render — see [`ChromeStyle`].
    pub style: ChromeStyle,
    /// Where the controls sit — see [`WindowControlsSide`]. Read through
    /// [`Self::placement`], which folds the handle-only centered sides.
    pub side: WindowControlsSide,
}

impl ChromeConfig {
    /// Whether the controls show at all: `visibility` (`Auto` while
    /// floating only) and a style other than [`ChromeStyle::None`].
    pub fn controls_shown(&self) -> bool {
        let visible = match self.visibility {
            ChromeVisibility::Hidden => false,
            ChromeVisibility::Auto => self.state.floating,
            ChromeVisibility::Always => true,
        };
        visible && self.style != ChromeStyle::None
    }

    /// The side the controls actually use for [`Self::style`] (see
    /// [`WindowControlsSide::for_style`]).
    pub fn placement(&self) -> WindowControlsSide {
        self.side.for_style(self.style)
    }
}

/// One row's copy in the `Menu` style's popover (see [`ChromeMenuLabels`]):
/// the action's label plus its keybind hint (e.g. `("Fullscreen",
/// "Super+F")`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChromeMenuEntryLabels {
    pub label: String,
    pub hint: String,
}

impl ChromeMenuEntryLabels {
    pub fn new(label: impl Into<String>, hint: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            hint: hint.into(),
        }
    }
}

/// Localizable copy for [`ChromeStyle::Menu`]'s popover — the
/// Fullscreen/Pin/Float/Close row labels and their Hyprland keybind hints.
/// An app builds it with [`Self::new`] from its four translated labels; the
/// hints stay in the literal Hyprland keybind syntax regardless of locale (a
/// French build still shows "Super+F", only the label translates).
/// `Default` is the English copy, which
/// [`window_controls_cluster`]/[`specimen_cluster`] (which each delegate to
/// their `_with_labels` counterpart) use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChromeMenuLabels {
    pub fullscreen: ChromeMenuEntryLabels,
    pub pin: ChromeMenuEntryLabels,
    pub float: ChromeMenuEntryLabels,
    pub close: ChromeMenuEntryLabels,
}

impl ChromeMenuLabels {
    /// The four rows with these (translated) labels and Hyprland's default
    /// keybinds as their hints.
    pub fn new(
        fullscreen: impl Into<String>,
        pin: impl Into<String>,
        float: impl Into<String>,
        close: impl Into<String>,
    ) -> Self {
        Self {
            fullscreen: ChromeMenuEntryLabels::new(fullscreen, "Super+F"),
            pin: ChromeMenuEntryLabels::new(pin, "Super+Shift+P"),
            float: ChromeMenuEntryLabels::new(float, "Super+V"),
            close: ChromeMenuEntryLabels::new(close, "Super+C"),
        }
    }
}

impl Default for ChromeMenuLabels {
    fn default() -> Self {
        Self::new("Fullscreen", "Pin", "Float", "Close")
    }
}

// -- Shared layout constants --

// -- Dots style --

/// A `Dots` glyph's bounding box, as a share of the circle's diameter
/// (`sizing().chrome_dot`): half, with a margin all round, like macOS's
/// dots.
const DOT_GLYPH_SHARE: f32 = 0.5;
/// A `Dots` glyph's stroke (px) per px of diameter: 1px at macOS's 12px.
const DOT_STROKE_SHARE: f32 = 1.0 / 12.0;

// -- Handle style --

/// The idle bar (px).
const HANDLE_BAR_WIDTH: f32 = 36.0;
const HANDLE_BAR_HEIGHT: f32 = 5.0;
/// Idle bar fill alpha over `text_secondary`, shared with the GTK/Qt
/// themes (desktop-sync's `controlsHandle`).
const HANDLE_IDLE_ALPHA: f32 = hyprnux_appearance::appearance::HANDLE_BAR_ALPHA;
/// From the top of the controls' zone to the idle bar's top edge (px).
const HANDLE_TOP_INSET: f32 = 7.0;

// -- Menu style --

/// The "•••" badge (px).
const BADGE_WIDTH: f32 = 28.0;
const BADGE_HEIGHT: f32 = 20.0;
const BADGE_DOT_DIAMETER: f32 = 3.0;
const BADGE_DOT_GAP: f32 = 3.0;
const MENU_WIDTH: f32 = 216.0;
const MENU_ROW_HEIGHT: f32 = 32.0;
const MENU_ROW_H_PADDING: f32 = 10.0;
const MENU_ROW_SPACING: f32 = 8.0;
const MENU_ROW_ICON: f32 = 16.0;
const MENU_ROW_GLYPH_BOX: f32 = 12.0;
const MENU_ROW_STROKE: f32 = 1.5;
const MENU_ROW_RADIUS: f32 = 6.0;
const MENU_PANEL_V_PADDING: f32 = 6.0;
/// Gap between the "•••" badge's bottom edge and the popover panel's top
/// edge, once open.
const MENU_GAP: f32 = 6.0;

/// The width (px) of `style`'s own zone: the dot cells for `Dots` and for
/// `Handle` (whose bar sits in the very zone its dots appear in, so
/// hovering never moves anything; one cell fewer while tiled, see
/// [`dot_order`]), the "•••" badge for `Menu`, nothing for `None`.
pub(crate) fn zone_width(theme: &HyprnuxTheme, style: ChromeStyle, state: ChromeState) -> f32 {
    match style {
        ChromeStyle::Dots | ChromeStyle::Handle => {
            dot_order(WindowControlsSide::Right, state).len() as f32 * theme.sizing().chrome_cell
        }
        ChromeStyle::Menu => BADGE_WIDTH,
        ChromeStyle::None => 0.0,
    }
}

/// The gap (px) between the content's scrollbar and the nearest dot in
/// the right corner.
const SCROLLBAR_CLEARANCE: f32 = 3.0;

/// From the edge of the pane the controls sit over to `style`'s zone (px),
/// so its visible part (the nearest dot, the badge's dots) sits
/// `chrome_edge` from the window's edge in the left corner (macOS). On the
/// right the content pane's scrollbar runs up to the window's top, so the
/// nearest dot sits past it instead, when that's further in. The cell's
/// own slack around the dot, or the badge's around its dots, is taken off.
pub(crate) fn zone_inset(
    theme: &HyprnuxTheme,
    style: ChromeStyle,
    side: WindowControlsSide,
) -> f32 {
    let sizing = theme.sizing();
    let slack = match style {
        ChromeStyle::Menu => (BADGE_WIDTH - (3.0 * BADGE_DOT_DIAMETER + 2.0 * BADGE_DOT_GAP)) / 2.0,
        _ => (sizing.chrome_cell - sizing.chrome_dot) / 2.0,
    };
    let edge = match side {
        WindowControlsSide::Right => sizing
            .chrome_edge
            .max(super::scrollbar::BAR_ROOM + SCROLLBAR_CLEARANCE),
        _ => sizing.chrome_edge,
    };
    (edge - slack).max(0.0)
}

/// The room (px) the controls take at the window's left edge, for content
/// sharing the top band with them there (the sidebar's brand row): their
/// inset plus their zone when the theme's controls sit in the left corner
/// ([`WindowControlsSide::Left`] after [`WindowControlsSide::for_style`]),
/// else `0`. A centered handle takes no corner room. It follows the
/// window's live state ([`HyprnuxTheme::set_window_state`]): none while
/// `Auto` hides the controls on a tiled window, one cell less without Pin.
/// Until the app hands it over, it's the floating window's room.
pub fn window_controls_leading_width(theme: &HyprnuxTheme) -> f32 {
    let config = ChromeConfig {
        state: theme.window_state().unwrap_or(ChromeState {
            floating: true,
            ..ChromeState::default()
        }),
        ..theme.chrome_config()
    };
    if !config.controls_shown() || config.placement() != WindowControlsSide::Left {
        return 0.0;
    }
    zone_inset(theme, config.style, WindowControlsSide::Left)
        + zone_width(theme, config.style, config.state)
}

/// The window-chrome control cluster for `style`: its own zone only, with
/// no inset or placement around it (see `chrome::Controller::controls_overlay`
/// for those). `cell_height` is the
/// band the zone fills (the dots' hit cells stretch to it). `side` only
/// orients the `Menu` popover (opening toward the window's inside).
///
/// Every style is a pure renderer over `hovered`: it does not decide *when*
/// `hovered` flips. A caller wraps the result in a `MouseArea` emitting
/// `ChromeAction::ClusterHover` on enter/exit and feeds the result back in
/// as `hovered`.
///
/// Renders [`ChromeStyle::Menu`]'s popover in today's English; see
/// [`window_controls_cluster_with_labels`] for the localizable form.
pub fn window_controls_cluster<'a, M: Clone + 'a>(
    state: ChromeState,
    hovered: bool,
    style: ChromeStyle,
    cell_height: f32,
    side: WindowControlsSide,
    theme: &HyprnuxTheme,
    on_action: &(impl Fn(ChromeAction) -> M + 'a),
) -> Element<'a, M> {
    window_controls_cluster_with_labels(
        state,
        hovered,
        style,
        cell_height,
        side,
        &ChromeMenuLabels::default(),
        theme,
        on_action,
    )
}

/// [`window_controls_cluster`] with caller-supplied copy for
/// [`ChromeStyle::Menu`]'s popover — see [`ChromeMenuLabels`].
#[allow(clippy::too_many_arguments)]
pub fn window_controls_cluster_with_labels<'a, M: Clone + 'a>(
    state: ChromeState,
    hovered: bool,
    style: ChromeStyle,
    cell_height: f32,
    side: WindowControlsSide,
    labels: &ChromeMenuLabels,
    theme: &HyprnuxTheme,
    on_action: &(impl Fn(ChromeAction) -> M + 'a),
) -> Element<'a, M> {
    build_cluster(
        style,
        state,
        hovered,
        cell_height,
        side,
        labels,
        theme,
        on_action,
        None,
    )
}

/// Specimen-only: renders one style's cluster with a [`ForcedHover`]
/// state pinned, instead of a real pointer — the showcase's static "Chrome
/// styles" board uses this so every cell in the grid is deterministic and
/// croppable. Never used by production chrome; see [`ForcedHover`]'s doc.
///
/// Renders [`ChromeStyle::Menu`]'s popover in today's English; see
/// [`specimen_cluster_with_labels`] for the localizable form.
pub fn specimen_cluster<'a, M: Clone + 'a>(
    style: ChromeStyle,
    state: ChromeState,
    cell_height: f32,
    side: WindowControlsSide,
    theme: &HyprnuxTheme,
    forced: ForcedHover,
    on_action: &(impl Fn(ChromeAction) -> M + 'a),
) -> Element<'a, M> {
    specimen_cluster_with_labels(
        style,
        state,
        cell_height,
        side,
        &ChromeMenuLabels::default(),
        theme,
        forced,
        on_action,
    )
}

/// [`specimen_cluster`] with caller-supplied copy for [`ChromeStyle::Menu`]'s
/// popover — see [`ChromeMenuLabels`].
#[allow(clippy::too_many_arguments)]
pub fn specimen_cluster_with_labels<'a, M: Clone + 'a>(
    style: ChromeStyle,
    state: ChromeState,
    cell_height: f32,
    side: WindowControlsSide,
    labels: &ChromeMenuLabels,
    theme: &HyprnuxTheme,
    forced: ForcedHover,
    on_action: &(impl Fn(ChromeAction) -> M + 'a),
) -> Element<'a, M> {
    let hovered = !matches!(forced, ForcedHover::None);
    build_cluster(
        style,
        state,
        hovered,
        cell_height,
        side,
        labels,
        theme,
        on_action,
        Some(forced),
    )
}

/// Shared entry point behind both [`window_controls_cluster`] (production,
/// `forced: None`) and [`specimen_cluster`] (showcase-only, `forced: Some`)
/// — the one place that dispatches on [`ChromeStyle`].
#[allow(clippy::too_many_arguments)]
fn build_cluster<'a, M: Clone + 'a>(
    style: ChromeStyle,
    state: ChromeState,
    hovered: bool,
    cell_height: f32,
    side: WindowControlsSide,
    labels: &ChromeMenuLabels,
    theme: &HyprnuxTheme,
    on_action: &(impl Fn(ChromeAction) -> M + 'a),
    forced: Option<ForcedHover>,
) -> Element<'a, M> {
    match style {
        ChromeStyle::Dots => {
            dots_cluster_inner(state, hovered, cell_height, side, theme, on_action, forced)
        }
        ChromeStyle::Handle => {
            handle_cluster_inner(state, hovered, cell_height, side, theme, on_action, forced)
        }
        ChromeStyle::Menu => menu_cluster_inner(state, side, labels, theme, on_action, forced),
        ChromeStyle::None => Space::new().into(),
    }
}

// == Vector glyph rendering (shared by all three styles) ==
//
// Every chrome glyph is drawn as canvas geometry, never a font glyph. A
// font glyph carries ascent/descent metrics baked into the font's own
// design — its visual weight is never symmetric around the box a layout
// engine centers it in, so a font glyph (`icons::icon_text`) inside a
// `center_x`/`center_y` container still reads off-center, noticeably so
// under 3x zoom. `draw_chrome_glyph` instead authors
// every shape symmetric around `(0, 0)` relative to `frame.center()` —
// the exact midpoint iced already computed for the canvas's own bounds —
// so there is no font-metrics bias left to be off by.

/// A single chrome glyph, drawn as vector geometry (see the section doc
/// above). `Fullscreen` is not state-dependent (it always shows the same
/// "expand" icon regardless of `state.fullscreen`); `Float`/`Tile` are the
/// two states of the float/tile toggle button, swapped by the caller on
/// `state.floating`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChromeGlyph {
    Close,
    Fullscreen,
    Float,
    Tile,
    Pin,
    /// The `Handle` style's idle "•••" badge glyph.
    Dots3,
}

/// Resolves whether a chrome cell is "active" (its own semantic
/// color/highlight + ink) — the **single** place both the sibling
/// `iced_button`'s fill style and this cell's [`ChromeGlyphCanvas`] decide
/// this, so the two can never disagree. `force_active: Some(_)` (the
/// showcase's static specimen board, via [`ForcedHover`]) pins the result,
/// ignoring `real_active` entirely; `None` (production) defers to
/// `real_active` — the button's own `ButtonStatus::{Hovered,Pressed}` on
/// the fill side, `cursor.is_over(bounds)` on the canvas side. Those two
/// "real" signals are computed by different iced mechanisms (button
/// `Status` vs. a raw cursor check), but they observe the *same* bounds
/// (the canvas is sized/positioned to exactly match its button's content
/// area) and get redrawn together, so they agree in practice — see
/// `ChromeGlyphCanvas`'s doc for why a whole-frame redraw is guaranteed
/// whenever either would flip.
fn resolve_active(force_active: Option<bool>, real_active: bool) -> bool {
    force_active.unwrap_or(real_active)
}

/// Resolves the ink a chrome glyph should draw with, or `None` to hide it
/// entirely. `show_when_idle` is `always_visible || cluster_visible`
/// (already OR'd by the caller, since both are known statically —
/// unlike `active`, neither ever depends on a live cursor). Pure and
/// `#[cfg(test)]`-covered: this is the exact state machine Task A/B
/// specify (`Dots`: hidden while idle, neutral while cluster-hovered,
/// semantic-color+ink only for the active item; `Menu` rows: always
/// visible, semantic only for the active item).
fn resolve_glyph_ink(
    show_when_idle: bool,
    active: bool,
    neutral_ink: Color,
    active_ink: Color,
) -> Option<Color> {
    if active {
        Some(active_ink)
    } else if show_when_idle {
        Some(neutral_ink)
    } else {
        None
    }
}

/// The final, fully-resolved ink decision for one [`ChromeGlyphCanvas`].
/// Splitting this into an enum means the specimen path (`Fixed`) never
/// touches `cursor.is_over` at all — no runtime branch, no possibility of
/// it silently resolving differently than the fixed value `glyph_canvas`
/// already computed via [`resolve_active`]/[`resolve_glyph_ink`] at
/// construction time.
#[derive(Debug, Clone, Copy)]
enum GlyphInk {
    /// Already resolved (specimen board, `force_active: Some(_)`) — draw
    /// with exactly this ink, or don't draw at all (`None`).
    Fixed(Option<Color>),
    /// Production (`force_active: None`): resolve fresh every redraw from
    /// the real cursor via [`resolve_glyph_ink`].
    Live {
        neutral: Color,
        active: Color,
        show_when_idle: bool,
    },
}

/// Vector glyph canvas backing every chrome button's icon. Draws straight
/// into its own bounds via [`draw_chrome_glyph`] for guaranteed centering
/// (see the section doc above).
///
/// Reactivity has no event plumbing of its own: `GlyphInk::Live` reads the
/// *real* cursor position fresh on every redraw via `cursor.is_over(bounds)`,
/// and stays in sync with the sibling `iced_button`'s own status-driven
/// fill because both key off the same bounds and get redrawn together —
/// `iced_widget::button::Button::update` calls `shell.request_redraw()`
/// whenever its computed `Status` changes (verified by reading
/// `iced_widget-0.14.2/src/button.rs`), which repaints the whole frame —
/// this canvas included — with the cursor position current as of that
/// repaint; no bespoke event handling is needed here to piggy-back on it.
/// `GlyphInk::Fixed` (the showcase's static specimen board, Task C, via
/// [`ForcedHover`]) instead is already resolved, so a specimen cell is
/// deterministic regardless of where the pointer actually is.
struct ChromeGlyphCanvas {
    glyph: ChromeGlyph,
    ink: GlyphInk,
    glyph_box: f32,
    stroke_width: f32,
}

impl<M> canvas::Program<M> for ChromeGlyphCanvas {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let ink = match self.ink {
            GlyphInk::Fixed(ink) => ink,
            GlyphInk::Live {
                neutral,
                active,
                show_when_idle,
            } => resolve_glyph_ink(show_when_idle, cursor.is_over(bounds), neutral, active),
        };

        let Some(ink) = ink else {
            return Vec::new();
        };

        let mut frame = Frame::new(renderer, bounds.size());
        let center = frame.center();
        draw_chrome_glyph(
            &mut frame,
            self.glyph,
            center,
            self.glyph_box,
            self.stroke_width,
            ink,
        );
        vec![frame.into_geometry()]
    }
}

/// Builds the glyph canvas element from the raw inputs every call site has
/// (`always_visible`, `cluster_visible`, `force_active`) — shared by
/// `dot_button`/`menu_row`/`menu_badge`. Internally resolves eagerly into
/// `GlyphInk::Fixed` whenever `force_active` is known (the specimen
/// board), or defers to `GlyphInk::Live` otherwise (production).
#[allow(clippy::too_many_arguments)]
fn glyph_canvas<'a, M: 'a>(
    glyph: ChromeGlyph,
    neutral_ink: Color,
    active_ink: Color,
    always_visible: bool,
    cluster_visible: bool,
    force_active: Option<bool>,
    width: f32,
    height: f32,
    glyph_box: f32,
    stroke_width: f32,
) -> Element<'a, M> {
    let show_when_idle = always_visible || cluster_visible;
    let ink = match force_active {
        Some(active) => GlyphInk::Fixed(resolve_glyph_ink(
            show_when_idle,
            active,
            neutral_ink,
            active_ink,
        )),
        None => GlyphInk::Live {
            neutral: neutral_ink,
            active: active_ink,
            show_when_idle,
        },
    };

    Canvas::new(ChromeGlyphCanvas {
        glyph,
        ink,
        glyph_box,
        stroke_width,
    })
    .width(Length::Fixed(width))
    .height(Length::Fixed(height))
    .into()
}

/// Draws `glyph` as geometry centered on `center` (always `frame.center()`
/// in practice) within a `glyph_box`-side bounding square. See the section
/// doc above for why this is exact where a font glyph wasn't.
fn draw_chrome_glyph(
    frame: &mut Frame,
    glyph: ChromeGlyph,
    center: Point,
    glyph_box: f32,
    stroke_width: f32,
    color: Color,
) {
    let h = glyph_box / 2.0;
    let stroke = Stroke::default()
        .with_color(color)
        .with_width(stroke_width)
        .with_line_cap(LineCap::Round);

    match glyph {
        ChromeGlyph::Close => {
            let path = Path::new(|p| {
                p.move_to(Point::new(center.x - h, center.y - h));
                p.line_to(Point::new(center.x + h, center.y + h));
                p.move_to(Point::new(center.x - h, center.y + h));
                p.line_to(Point::new(center.x + h, center.y - h));
            });
            frame.stroke(&path, stroke);
        }
        ChromeGlyph::Fullscreen => {
            // Two small filled triangles pointing at opposite corners —
            // macOS's solid "expand" glyph, not an outlined one.
            let leg = glyph_box * 0.46;
            let gap = glyph_box * 0.08;
            let top_left = Path::new(|p| {
                p.move_to(Point::new(center.x - h, center.y - h + leg));
                p.line_to(Point::new(center.x - h + leg, center.y - h));
                p.line_to(Point::new(center.x - h + gap, center.y - h + gap));
                p.close();
            });
            let bottom_right = Path::new(|p| {
                p.move_to(Point::new(center.x + h, center.y + h - leg));
                p.line_to(Point::new(center.x + h - leg, center.y + h));
                p.line_to(Point::new(center.x + h - gap, center.y + h - gap));
                p.close();
            });
            frame.fill(&top_left, color);
            frame.fill(&bottom_right, color);
        }
        ChromeGlyph::Float => {
            let side = glyph_box * 0.8;
            let top_left = Point::new(center.x - side / 2.0, center.y - side / 2.0);
            let path = Path::rounded_rectangle(
                top_left,
                Size::new(side, side),
                iced::border::radius(glyph_box * 0.14),
            );
            frame.stroke(&path, stroke);
        }
        ChromeGlyph::Tile => {
            // Window-over-window: two overlapping outlined squares.
            let side = glyph_box * 0.58;
            let offset = glyph_box * 0.22;
            let radius = iced::border::radius(glyph_box * 0.10);
            let back = Path::rounded_rectangle(
                Point::new(
                    center.x - side / 2.0 - offset / 2.0,
                    center.y - side / 2.0 - offset / 2.0,
                ),
                Size::new(side, side),
                radius,
            );
            let front = Path::rounded_rectangle(
                Point::new(
                    center.x - side / 2.0 + offset / 2.0,
                    center.y - side / 2.0 + offset / 2.0,
                ),
                Size::new(side, side),
                radius,
            );
            frame.stroke(&back, stroke);
            frame.stroke(&front, stroke);
        }
        ChromeGlyph::Pin => {
            // A pushpin, simplified to a dot with a stem.
            let r = glyph_box * 0.20;
            let head = Point::new(center.x, center.y - h * 0.30);
            let circle = Path::circle(head, r);
            frame.fill(&circle, color);
            let stem = Path::new(|p| {
                p.move_to(Point::new(center.x, head.y + r));
                p.line_to(Point::new(center.x, center.y + h * 0.65));
            });
            frame.stroke(&stem, stroke);
        }
        ChromeGlyph::Dots3 => {
            let r = BADGE_DOT_DIAMETER / 2.0;
            let pitch = BADGE_DOT_DIAMETER + BADGE_DOT_GAP;
            for i in -1..=1 {
                let dot = Path::circle(Point::new(center.x + i as f32 * pitch, center.y), r);
                frame.fill(&dot, color);
            }
        }
    }
}

// == Dots style ==

#[allow(clippy::too_many_arguments)]
fn dots_cluster_inner<'a, M: Clone + 'a>(
    state: ChromeState,
    hovered: bool,
    cell_height: f32,
    side: WindowControlsSide,
    theme: &HyprnuxTheme,
    on_action: &(impl Fn(ChromeAction) -> M + 'a),
    forced: Option<ForcedHover>,
) -> Element<'a, M> {
    let colors = theme.colors();
    let dot = theme.sizing().chrome_dot;
    let cell = theme.sizing().chrome_cell;
    let neutral_ink = colors.text_secondary;
    // A dark ink over a saturated fill, macOS-traffic-light-style, rather
    // than the neutral ink — the contrast against `chrome_close`'s red or
    // `chrome_float`'s yellow reads better dark than light.
    let active_ink = Color::BLACK;
    let idle = colors.chrome_idle;
    let float_glyph = if state.floating {
        ChromeGlyph::Tile
    } else {
        ChromeGlyph::Float
    };

    let dots = dot_order(side, state).into_iter().map(|action| {
        let (glyph, active_color) = match action {
            ChromeAction::ToggleFullscreen => (ChromeGlyph::Fullscreen, colors.chrome_fullscreen),
            ChromeAction::TogglePin => (ChromeGlyph::Pin, colors.chrome_pin),
            ChromeAction::ToggleFloating => (float_glyph, colors.chrome_float),
            ChromeAction::Close => (ChromeGlyph::Close, colors.chrome_close),
            ChromeAction::Drag | ChromeAction::ClusterHover(_) => {
                unreachable!("dot_order lists the four dot actions only")
            }
        };
        dot_button(
            action,
            glyph,
            idle,
            active_color,
            neutral_ink,
            active_ink,
            hovered,
            dot,
            cell,
            cell_height,
            forced,
            on_action(action),
        )
    });
    Row::with_children(dots)
        .spacing(0.0)
        .align_y(Alignment::Center)
        .into()
}

/// The dots from left to right. Close sits at the edge it's nearest: last
/// on the right (Windows, GNOME), first in the left corner (macOS), the
/// order [`gtk_decoration_layout`](hyprnux_appearance::appearance::gtk_decoration_layout)
/// gives GTK apps too. Pin only shows on a floating window: Hyprland pins
/// floating windows only.
fn dot_order(side: WindowControlsSide, state: ChromeState) -> Vec<ChromeAction> {
    let mut order = vec![ChromeAction::ToggleFullscreen];
    if state.floating {
        order.push(ChromeAction::TogglePin);
    }
    order.extend([ChromeAction::ToggleFloating, ChromeAction::Close]);
    if side.is_left() {
        order.reverse();
    }
    order
}

/// A single `Dots`-style hit cell: `cell_width`-wide (`0` spacing between
/// cells at the caller's row, so the visible gap between circles is
/// entirely the `cell_width - dot` slack either side), `cell_height`-tall,
/// the `dot`-diameter circle centered within it. Every dot it draws can be
/// pressed: a dot that can't act isn't drawn at all ([`dot_order`]).
#[allow(clippy::too_many_arguments)]
fn dot_button<'a, M: Clone + 'a>(
    action: ChromeAction,
    glyph: ChromeGlyph,
    idle_color: Color,
    hover_color: Color,
    neutral_ink: Color,
    active_ink: Color,
    cluster_visible: bool,
    dot: f32,
    cell_width: f32,
    cell_height: f32,
    forced: Option<ForcedHover>,
    on_press: M,
) -> Element<'a, M> {
    let force_active = forced.map(|f| matches!(f, ForcedHover::Item(a) if a == action));

    let glyph_element = glyph_canvas(
        glyph,
        neutral_ink,
        active_ink,
        false,
        cluster_visible,
        force_active,
        dot,
        dot,
        dot * DOT_GLYPH_SHARE,
        (dot * DOT_STROKE_SHARE).max(1.0),
    );

    let glyph_box = container(glyph_element)
        .width(dot)
        .height(dot)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center);

    let circle = iced_button(glyph_box)
        .width(dot)
        .height(dot)
        .padding(0.0)
        .on_press(on_press.clone())
        .style(dot_style(idle_color, hover_color, dot, force_active));

    let centered = container(circle)
        .width(cell_width)
        .height(cell_height)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center);

    MouseArea::new(centered).on_press(on_press).into()
}

/// Resolves the visible circle's fill for a `Dots` button. Idle: flat
/// `idle_color` fill. Active (real hover/press, or `force_active`):
/// `hover_color` at full opacity, darkened 6% while really pressed.
/// The glyph's own ink is resolved separately by `ChromeGlyphCanvas`, keyed
/// off the identical `force_active` value passed in here, so the two never
/// disagree about whether this item is "active".
fn dot_style(
    idle: Color,
    hover: Color,
    diameter: f32,
    force_active: Option<bool>,
) -> impl Fn(&Theme, ButtonStatus) -> iced_button::Style {
    move |_theme, status| {
        let active = resolve_active(
            force_active,
            matches!(status, ButtonStatus::Hovered | ButtonStatus::Pressed),
        );
        let mut fill = if active { hover } else { idle };
        if force_active.is_none() && status == ButtonStatus::Pressed {
            fill = darken(fill, 0.06);
        }

        iced_button::Style {
            background: Some(Background::Color(fill)),
            text_color: Color::TRANSPARENT,
            border: iced::border::rounded(diameter),
            ..Default::default()
        }
    }
}

// == Handle style ==
//
// A thin bar at the top of the controls' zone, doubling as the drag
// handle. Hovering the zone swaps the bar for the `Dots` cluster, drawn in
// that very zone (the dot cells' width, `cell_height` tall), so the reveal
// moves nothing around it.

/// See the section doc above. `hovered` is the cluster-wide hover signal a
/// caller's `MouseArea` drives (see [`window_controls_cluster`]); `forced`
/// is the specimen board's override (`ForcedHover::None` = the bar,
/// anything else = the dots, with `Item` singling one out).
fn handle_cluster_inner<'a, M: Clone + 'a>(
    state: ChromeState,
    hovered: bool,
    cell_height: f32,
    side: WindowControlsSide,
    theme: &HyprnuxTheme,
    on_action: &(impl Fn(ChromeAction) -> M + 'a),
    forced: Option<ForcedHover>,
) -> Element<'a, M> {
    let revealed = match forced {
        Some(ForcedHover::None) => false,
        Some(_) => true,
        None => hovered,
    };

    let content: Element<'a, M> = if revealed {
        dots_cluster_inner(state, true, cell_height, side, theme, on_action, forced)
    } else {
        container(handle_bar(theme))
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(iced::Padding {
                top: HANDLE_TOP_INSET,
                ..iced::Padding::ZERO
            })
            .align_x(Alignment::Center)
            .align_y(Alignment::Start)
            .into()
    };

    // The zone is the drag handle too; a dot's own press (a button)
    // captures first, so only the space around the dots drags.
    MouseArea::new(
        container(content)
            .width(zone_width(theme, ChromeStyle::Handle, state))
            .height(cell_height),
    )
    .interaction(Cursor::Grab)
    .on_press(on_action(ChromeAction::Drag))
    .into()
}

/// The handle's idle bar: a `HANDLE_BAR_WIDTH`x`HANDLE_BAR_HEIGHT` pill in
/// `text_secondary` at `HANDLE_IDLE_ALPHA`.
fn handle_bar<'a, M: 'a>(theme: &HyprnuxTheme) -> Element<'a, M> {
    let color = Color {
        a: HANDLE_IDLE_ALPHA,
        ..theme.colors().text_secondary
    };

    container(
        Space::new()
            .width(HANDLE_BAR_WIDTH)
            .height(HANDLE_BAR_HEIGHT),
    )
    .style(move |_theme: &Theme| container::Style {
        background: Some(Background::Color(color)),
        border: iced::border::rounded(HANDLE_BAR_HEIGHT / 2.0),
        ..Default::default()
    })
    .into()
}

// == Menu style ==
//
// A "•••" badge that opens a small glass popover menu underneath it — one
// row per action, each with its icon, label and real Hyprnux keybind hint.
// In production (`forced: None`) that popover is a real, interactive
// overlay (`components::popover::Popover`), so it can float over whatever
// content sits below the badge without being clipped. It opens toward the
// window's inside: aligned on the badge's leading edge in the left corner,
// its trailing edge in the right one. The specimen board (`forced:
// Some(_)`) renders the badge and (once "open") the same panel content in a
// plain in-flow column instead, which is fully deterministic for a static
// screenshot.

/// See the section doc above.
fn menu_cluster_inner<'a, M: Clone + 'a>(
    state: ChromeState,
    side: WindowControlsSide,
    labels: &ChromeMenuLabels,
    theme: &HyprnuxTheme,
    on_action: &(impl Fn(ChromeAction) -> M + 'a),
    forced: Option<ForcedHover>,
) -> Element<'a, M> {
    let badge = menu_badge(theme);
    let (align, edge) = if side.is_left() {
        (PopoverAlign::Start, Alignment::Start)
    } else {
        (PopoverAlign::End, Alignment::End)
    };

    match forced {
        None => Popover::new(badge, menu_panel(state, labels, theme, on_action, forced))
            .align(align)
            .gap(MENU_GAP)
            .into(),
        Some(f) => {
            let mut col = column![container(badge)
                .width(Length::Fixed(MENU_WIDTH))
                .align_x(edge)]
            .spacing(MENU_GAP);
            if !matches!(f, ForcedHover::None) {
                col = col.push(menu_panel(state, labels, theme, on_action, forced));
            }
            col.into()
        }
    }
}

/// The idle `Menu` badge: a `BADGE_WIDTH`x`BADGE_HEIGHT` box showing a
/// centered "•••" in `text_secondary`. Purely visual: the [`Popover`]
/// around it detects the hover that opens the menu.
fn menu_badge<'a, M: 'a>(theme: &HyprnuxTheme) -> Element<'a, M> {
    let ink = theme.colors().text_secondary;
    let dots = glyph_canvas(
        ChromeGlyph::Dots3,
        ink,
        ink,
        true,
        true,
        Some(false),
        BADGE_WIDTH,
        BADGE_HEIGHT,
        0.0,
        0.0,
    );

    container(dots)
        .width(BADGE_WIDTH)
        .height(BADGE_HEIGHT)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .into()
}

/// The popover's contents: a `Thick`/`Raised` glass card (same convention
/// as `tooltip()` — a floating surface over other glass never stacks
/// translucency on translucency) holding one [`menu_row`] per action, in
/// the same Fullscreen/Pin/Float/Close order every other style uses.
/// `labels`'s strings are cloned into each row, so it doesn't need to
/// outlive this call.
fn menu_panel<'a, M: Clone + 'a>(
    state: ChromeState,
    labels: &ChromeMenuLabels,
    theme: &HyprnuxTheme,
    on_action: &(impl Fn(ChromeAction) -> M + 'a),
    forced: Option<ForcedHover>,
) -> Element<'a, M> {
    let colors = theme.colors();
    let ink = colors.text_secondary;
    let danger = colors.danger;
    let highlight = Color {
        a: 0.10,
        ..colors.text_primary
    };
    let float_glyph = if state.floating {
        ChromeGlyph::Tile
    } else {
        ChromeGlyph::Float
    };

    let rows = column![
        menu_row(
            ChromeAction::ToggleFullscreen,
            ChromeGlyph::Fullscreen,
            labels.fullscreen.label.clone(),
            labels.fullscreen.hint.clone(),
            theme,
            ink,
            danger,
            highlight,
            forced,
            Some(on_action(ChromeAction::ToggleFullscreen)),
        ),
        menu_row(
            ChromeAction::TogglePin,
            ChromeGlyph::Pin,
            labels.pin.label.clone(),
            labels.pin.hint.clone(),
            theme,
            ink,
            danger,
            highlight,
            forced,
            state.floating.then(|| on_action(ChromeAction::TogglePin)),
        ),
        menu_row(
            ChromeAction::ToggleFloating,
            float_glyph,
            labels.float.label.clone(),
            labels.float.hint.clone(),
            theme,
            ink,
            danger,
            highlight,
            forced,
            Some(on_action(ChromeAction::ToggleFloating)),
        ),
        menu_row(
            ChromeAction::Close,
            ChromeGlyph::Close,
            labels.close.label.clone(),
            labels.close.hint.clone(),
            theme,
            ink,
            danger,
            highlight,
            forced,
            Some(on_action(ChromeAction::Close)),
        ),
    ]
    .spacing(0.0);

    let base_style = theme.surface_style(SurfaceLevel::Thick, Elevation::Raised);
    let radius = theme.radii().medium;
    let panel_style = move |t: &Theme| {
        let mut style = base_style(t);
        style.border.radius = radius.into();
        style
    };

    container(rows)
        .width(Length::Fixed(MENU_WIDTH))
        .padding(iced::Padding {
            top: MENU_PANEL_V_PADDING,
            bottom: MENU_PANEL_V_PADDING,
            left: 0.0,
            right: 0.0,
        })
        .style(panel_style)
        .into()
}

/// A single `Menu` row: icon + label + trailing keybind hint, full width,
/// `MENU_ROW_HEIGHT` tall. Idle: `ink` (`text_secondary`) icon, and — since
/// the label/hint `text()` elements below deliberately have no `.style()`
/// of their own — both inherit whatever `text_color` [`menu_row_style`]
/// resolves for the row's own button `Status`, so label and hint always
/// match the icon's ink exactly, in both real hover (`forced: None`,
/// `ButtonStatus`-driven) and the specimen board's forced states alike.
/// Hovered/forced-active: `highlight` background (or solid `danger` +
/// white ink for `Close`).
/// `on_press: None` renders disabled (Pin while tiled): dimmed, no
/// icon/on_press.
#[allow(clippy::too_many_arguments)]
fn menu_row<'a, M: Clone + 'a>(
    action: ChromeAction,
    glyph: ChromeGlyph,
    label: String,
    hint: String,
    theme: &HyprnuxTheme,
    ink: Color,
    danger: Color,
    highlight: Color,
    forced: Option<ForcedHover>,
    on_press: Option<M>,
) -> Element<'a, M> {
    let is_close = action == ChromeAction::Close;
    let force_active = forced.map(|f| matches!(f, ForcedHover::Item(a) if a == action));
    let disabled = on_press.is_none();
    let active_ink = if is_close { Color::WHITE } else { ink };

    let icon: Element<'a, M> = if disabled {
        Space::new()
            .width(MENU_ROW_ICON)
            .height(MENU_ROW_ICON)
            .into()
    } else {
        glyph_canvas(
            glyph,
            ink,
            active_ink,
            true,
            true,
            force_active,
            MENU_ROW_ICON,
            MENU_ROW_ICON,
            MENU_ROW_GLYPH_BOX,
            MENU_ROW_STROKE,
        )
    };

    let content = row![
        container(icon)
            .width(MENU_ROW_ICON)
            .height(MENU_ROW_ICON)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
        // A context-menu row: KDE "Menu" role — the resolved menu family, at
        // menu size (matches `components::menu_button::menu_panel`'s own
        // row treatment).
        text(label)
            .font(theme.font_at_weight(FontRole::Menu, theme.typography().weights.medium))
            .size(theme.typography().menu),
        Space::new().width(Length::Fill),
        text(hint)
            .font(theme.font_at_weight(FontRole::Menu, theme.typography().weights.regular))
            .size(theme.typography().label),
    ]
    .spacing(MENU_ROW_SPACING)
    .align_y(Alignment::Center);

    let padded = container(content)
        .width(Length::Fill)
        .padding([0.0, MENU_ROW_H_PADDING]);

    let button = iced_button(padded)
        .width(Length::Fill)
        .height(MENU_ROW_HEIGHT)
        .padding(0.0)
        .on_press_maybe(on_press.clone())
        .style(menu_row_style(
            is_close,
            danger,
            highlight,
            ink,
            force_active,
        ));

    match on_press {
        Some(message) => MouseArea::new(button).on_press(message).into(),
        None => button.into(),
    }
}

/// Resolves a `menu_row`'s background + text color: `resolve_active`
/// decides the highlight, disabled rows dim, a real press darkens.
fn menu_row_style(
    is_close: bool,
    danger: Color,
    highlight: Color,
    ink: Color,
    force_active: Option<bool>,
) -> impl Fn(&Theme, ButtonStatus) -> iced_button::Style {
    move |_theme, status| {
        if status == ButtonStatus::Disabled {
            return iced_button::Style {
                background: None,
                text_color: Color { a: 0.35, ..ink },
                border: iced::border::rounded(MENU_ROW_RADIUS),
                ..Default::default()
            };
        }

        let active = resolve_active(
            force_active,
            matches!(status, ButtonStatus::Hovered | ButtonStatus::Pressed),
        );
        let (mut background, text_color) = if !active {
            (None, ink)
        } else if is_close {
            (Some(Background::Color(danger)), Color::WHITE)
        } else {
            (Some(Background::Color(highlight)), ink)
        };
        if force_active.is_none() && status == ButtonStatus::Pressed {
            if let Some(Background::Color(c)) = background {
                background = Some(Background::Color(darken(c, 0.06)));
            }
        }

        iced_button::Style {
            background,
            text_color,
            border: iced::border::rounded(MENU_ROW_RADIUS),
            ..Default::default()
        }
    }
}

/// Darkens a color's RGB by `amount` (0.0-1.0), leaving alpha untouched —
/// the chrome cluster's 6% pressed-state darken.
fn darken(c: Color, amount: f32) -> Color {
    Color {
        r: (c.r * (1.0 - amount)).max(0.0),
        g: (c.g * (1.0 - amount)).max(0.0),
        b: (c.b * (1.0 - amount)).max(0.0),
        a: c.a,
    }
}
/// Drag-to-move region using iced 0.14 `MouseArea`.
/// Emits `on_drag` on mouse press — the app should handle it with
/// `iced::window::drag(id)`.
pub fn drag_region<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    on_drag: Message,
    _theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    MouseArea::new(container(content).width(Length::Fill))
        .on_press(on_drag)
        .into()
}

/// Edge grab-strip width (px): the always-present 4px edge of a floating window.
const RESIZE_EDGE: f32 = 4.0;
/// Corner grab-square side (px) — bigger than the edge strip so diagonal
/// resize has a real hit target where two edges would otherwise only
/// give an L-shaped sliver.
const RESIZE_CORNER: f32 = 10.0;

/// Wraps `content` in an always-present 4px edge (+corner) resize frame
/// for a floating, forced-CSD window: Hyprland's
/// `xdg-decoration` handler always reports `MODE_SERVER_SIDE` but never
/// paints anything, so a client requesting `decorations: false` (every
/// consumer of this crate) has no native resize affordance at all unless
/// it draws one. `on_resize` is called with the edge/corner's
/// `iced::window::Direction`; the caller's `update()` maps it to
/// `iced::window::drag_resize(id, direction)`.
///
/// Only meaningful while the window is floating — a tiled window is
/// compositor-managed and `drag_resize` on it is a no-op. Use
/// [`resize_frame_when`] with `state.floating` rather than choosing between
/// `resize_frame(content, ..)` and bare `content`: that switch changes the
/// tree's shape above `content` and resets every widget state inside it.
/// Hiding chrome (`Hidden`/tiled-`Auto`) must never also remove this: it is
/// independent of `ChromeVisibility`.
pub fn resize_frame<'a, M: Clone + 'a>(
    content: impl Into<Element<'a, M>>,
    on_resize: impl Fn(Direction) -> M + 'a,
) -> Element<'a, M> {
    resize_frame_when(content, true, on_resize)
}

/// [`resize_frame`], with its grab strips only while `floating`. `content`
/// sits in the same `Stack` either way, so floating or tiling the window
/// keeps every widget state in `content` (scroll offsets, focus, a text
/// cursor) instead of rebuilding it.
pub fn resize_frame_when<'a, M: Clone + 'a>(
    content: impl Into<Element<'a, M>>,
    floating: bool,
    on_resize: impl Fn(Direction) -> M + 'a,
) -> Element<'a, M> {
    let frame = Stack::new().push(content.into());
    if !floating {
        return frame.into();
    }

    let strip = |dir: Direction,
                 cursor: Cursor,
                 width: Length,
                 height: Length,
                 align_x: Horizontal,
                 align_y: Vertical|
     -> Element<'a, M> {
        let area = MouseArea::new(Space::new().width(width).height(height))
            .interaction(cursor)
            .on_press(on_resize(dir));
        container(area)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(align_x)
            .align_y(align_y)
            .into()
    };

    let edge = Length::Fixed(RESIZE_EDGE);
    let corner = Length::Fixed(RESIZE_CORNER);

    frame
        // Edges, drawn first so the corners (below) win the overlap.
        .push(strip(
            Direction::North,
            Cursor::ResizingVertically,
            Length::Fill,
            edge,
            Horizontal::Center,
            Vertical::Top,
        ))
        .push(strip(
            Direction::South,
            Cursor::ResizingVertically,
            Length::Fill,
            edge,
            Horizontal::Center,
            Vertical::Bottom,
        ))
        .push(strip(
            Direction::West,
            Cursor::ResizingHorizontally,
            edge,
            Length::Fill,
            Horizontal::Left,
            Vertical::Center,
        ))
        .push(strip(
            Direction::East,
            Cursor::ResizingHorizontally,
            edge,
            Length::Fill,
            Horizontal::Right,
            Vertical::Center,
        ))
        // Corners, on top of the edges.
        .push(strip(
            Direction::NorthWest,
            Cursor::ResizingDiagonallyUp,
            corner,
            corner,
            Horizontal::Left,
            Vertical::Top,
        ))
        .push(strip(
            Direction::NorthEast,
            Cursor::ResizingDiagonallyDown,
            corner,
            corner,
            Horizontal::Right,
            Vertical::Top,
        ))
        .push(strip(
            Direction::SouthWest,
            Cursor::ResizingDiagonallyDown,
            corner,
            corner,
            Horizontal::Left,
            Vertical::Bottom,
        ))
        .push(strip(
            Direction::SouthEast,
            Cursor::ResizingDiagonallyUp,
            corner,
            corner,
            Horizontal::Right,
            Vertical::Bottom,
        ))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Floating and tiled wrap `content` in the same shape, so the
    /// floating state flipping keeps `content`'s widget state (here, a
    /// scrollable's) instead of rebuilding its subtree.
    #[test]
    fn resize_frame_when_keeps_content_at_the_same_tree_position() {
        use iced::advanced::widget::Tree;

        let tree_for = |floating: bool| {
            let content = iced::widget::scrollable(Space::new());
            let element: Element<'_, ()> = resize_frame_when(content, floating, |_| ());
            Tree::new(element.as_widget())
        };
        let tiled = tree_for(false);
        let floating = tree_for(true);

        assert_eq!(tiled.tag, floating.tag);
        assert_eq!(tiled.children[0].tag, floating.children[0].tag);
        assert_eq!(
            tiled.children[0].tag,
            Tree::new(Element::<'_, ()>::from(iced::widget::scrollable(Space::new())).as_widget())
                .tag,
            "content must be the stack's first child in both states"
        );
        assert_eq!(tiled.children.len(), 1, "no grab strips while tiled");
        assert!(floating.children.len() > 1, "grab strips while floating");
    }

    const ACTIONS: [ChromeAction; 4] = [
        ChromeAction::ToggleFullscreen,
        ChromeAction::TogglePin,
        ChromeAction::ToggleFloating,
        ChromeAction::Close,
    ];

    /// Mirrors the exact `force_active`/`always_visible`/`cluster_visible`
    /// wiring `dot_button`/`menu_row`/`handle_cluster_inner` build from a
    /// style + `ForcedHover`, then resolves through the *real*
    /// `resolve_active`/`resolve_glyph_ink` — the same two functions
    /// `glyph_canvas` calls at render time — so a test can assert the
    /// per-cell outcome without constructing any `Element`/canvas at all.
    /// `None` = hidden, `Some(true)` = shows in its semantic ("active")
    /// ink, `Some(false)` = shows in neutral ink. `Handle` idle and `Menu`
    /// closed have no per-action cell at all (the bar, the badge).
    fn specimen_ink(style: ChromeStyle, forced: ForcedHover, action: ChromeAction) -> Option<bool> {
        let force_active = Some(matches!(forced, ForcedHover::Item(a) if a == action));
        let active = resolve_active(force_active, false);

        let show_when_idle = match style {
            ChromeStyle::Dots => !matches!(forced, ForcedHover::None),
            ChromeStyle::Handle | ChromeStyle::Menu => {
                if matches!(forced, ForcedHover::None) {
                    return None;
                }
                true
            }
            ChromeStyle::None => return None,
        };

        resolve_glyph_ink(show_when_idle, active, Color::BLACK, Color::WHITE)
            .map(|ink| ink == Color::WHITE)
    }

    #[test]
    fn resolve_active_forced_ignores_real_signal() {
        assert!(resolve_active(Some(true), false));
        assert!(!resolve_active(Some(false), true));
    }

    #[test]
    fn resolve_active_live_falls_back_to_real_signal() {
        assert!(resolve_active(None, true));
        assert!(!resolve_active(None, false));
    }

    #[test]
    fn resolve_glyph_ink_hides_when_neither_visible_nor_active() {
        assert_eq!(
            resolve_glyph_ink(false, false, Color::BLACK, Color::WHITE),
            None
        );
    }

    #[test]
    fn resolve_glyph_ink_shows_neutral_when_visible_baseline_but_not_active() {
        assert_eq!(
            resolve_glyph_ink(true, false, Color::BLACK, Color::WHITE),
            Some(Color::BLACK)
        );
    }

    #[test]
    fn resolve_glyph_ink_shows_active_ink_regardless_of_baseline_visibility() {
        assert_eq!(
            resolve_glyph_ink(false, true, Color::BLACK, Color::WHITE),
            Some(Color::WHITE)
        );
    }

    #[test]
    fn dots_idle_hides_every_glyph() {
        for action in ACTIONS {
            assert_eq!(
                specimen_ink(ChromeStyle::Dots, ForcedHover::None, action),
                None,
                "{action:?} must be hidden while idle"
            );
        }
    }

    #[test]
    fn dots_cluster_hover_reveals_every_glyph_in_neutral_ink() {
        for action in ACTIONS {
            assert_eq!(
                specimen_ink(ChromeStyle::Dots, ForcedHover::Cluster, action),
                Some(false),
                "{action:?} must show a neutral-ink glyph on cluster hover"
            );
        }
    }

    #[test]
    fn dots_item_hover_activates_only_that_item() {
        let forced = ForcedHover::Item(ChromeAction::ToggleFloating);
        assert_eq!(
            specimen_ink(ChromeStyle::Dots, forced, ChromeAction::ToggleFloating),
            Some(true)
        );
        for sibling in [
            ChromeAction::ToggleFullscreen,
            ChromeAction::TogglePin,
            ChromeAction::Close,
        ] {
            assert_eq!(
                specimen_ink(ChromeStyle::Dots, forced, sibling),
                Some(false),
                "{sibling:?} must stay at the neutral cluster-hover baseline, not go dark"
            );
        }
    }

    #[test]
    fn dots_hover_close_activates_only_close() {
        let forced = ForcedHover::Item(ChromeAction::Close);
        assert_eq!(
            specimen_ink(ChromeStyle::Dots, forced, ChromeAction::Close),
            Some(true)
        );
        assert_eq!(
            specimen_ink(ChromeStyle::Dots, forced, ChromeAction::ToggleFullscreen),
            Some(false)
        );
    }

    #[test]
    fn handle_idle_has_no_per_action_cells() {
        for action in ACTIONS {
            assert_eq!(
                specimen_ink(ChromeStyle::Handle, ForcedHover::None, action),
                None
            );
        }
    }

    /// The handle's hover reveal is the `Dots` cluster itself, in
    /// the dots' own zone.
    #[test]
    fn handle_revealed_matches_dots_exactly() {
        for forced in [ForcedHover::Cluster, ForcedHover::Item(ChromeAction::Close)] {
            for action in ACTIONS {
                assert_eq!(
                    specimen_ink(ChromeStyle::Handle, forced, action),
                    specimen_ink(ChromeStyle::Dots, forced, action),
                    "{action:?} under {forced:?}: the revealed handle must match Dots"
                );
            }
        }
        let theme = HyprnuxTheme::new(true);
        for floating in [false, true] {
            let state = ChromeState {
                floating,
                ..ChromeState::default()
            };
            assert_eq!(
                zone_width(&theme, ChromeStyle::Handle, state),
                zone_width(&theme, ChromeStyle::Dots, state)
            );
        }
    }

    #[test]
    fn none_shows_nothing_and_takes_no_room() {
        let theme = HyprnuxTheme::new(true);
        assert_eq!(
            zone_width(&theme, ChromeStyle::None, ChromeState::default()),
            0.0
        );
        let config = ChromeConfig {
            visibility: ChromeVisibility::Always,
            style: ChromeStyle::None,
            ..ChromeConfig::default()
        };
        assert!(!config.controls_shown());
    }

    /// `windowControls` is honored by the controls themselves.
    #[test]
    fn controls_follow_the_visibility_setting() {
        let config = |visibility, floating| ChromeConfig {
            visibility,
            state: ChromeState {
                floating,
                ..ChromeState::default()
            },
            ..ChromeConfig::default()
        };
        assert!(config(ChromeVisibility::Always, false).controls_shown());
        assert!(!config(ChromeVisibility::Hidden, true).controls_shown());
        assert!(!config(ChromeVisibility::Auto, false).controls_shown());
        assert!(config(ChromeVisibility::Auto, true).controls_shown());
    }

    /// The sidebar's brand makes room for controls in the left
    /// corner only.
    #[test]
    fn controls_take_leading_room_in_the_left_corner_only() {
        let mut theme = HyprnuxTheme::new(true);
        let dots = zone_inset(&theme, ChromeStyle::Dots, WindowControlsSide::Left)
            + 4.0 * theme.sizing().chrome_cell;
        theme.set_chrome_style(ChromeStyle::Dots);
        theme.set_chrome_side(WindowControlsSide::Left);
        assert_eq!(window_controls_leading_width(&theme), dots);
        theme.set_chrome_side(WindowControlsSide::Center);
        assert_eq!(
            window_controls_leading_width(&theme),
            0.0,
            "dots read centered as the right corner"
        );
        theme.set_chrome_style(ChromeStyle::Handle);
        assert_eq!(
            window_controls_leading_width(&theme),
            0.0,
            "a centered handle takes none"
        );
        theme.set_chrome_side(WindowControlsSide::Right);
        assert_eq!(window_controls_leading_width(&theme), 0.0);
        theme.set_chrome_style(ChromeStyle::None);
        theme.set_chrome_side(WindowControlsSide::Left);
        assert_eq!(window_controls_leading_width(&theme), 0.0);
    }

    /// Close at the edge it's nearest, the GTK layout's order.
    #[test]
    fn close_comes_first_in_the_left_corner_and_last_elsewhere() {
        use ChromeAction::*;
        let floating = ChromeState {
            floating: true,
            ..ChromeState::default()
        };
        assert_eq!(
            dot_order(WindowControlsSide::Left, floating),
            [Close, ToggleFloating, TogglePin, ToggleFullscreen]
        );
        for side in [WindowControlsSide::Center, WindowControlsSide::Right] {
            assert_eq!(
                dot_order(side, floating),
                [ToggleFullscreen, TogglePin, ToggleFloating, Close]
            );
        }
    }

    /// A tiled window can't be pinned, so Pin isn't there, and its
    /// cell goes with it.
    #[test]
    fn a_tiled_window_has_no_pin_dot() {
        use ChromeAction::*;
        let tiled = ChromeState::default();
        assert_eq!(
            dot_order(WindowControlsSide::Right, tiled),
            [ToggleFullscreen, ToggleFloating, Close]
        );
        assert_eq!(
            dot_order(WindowControlsSide::Left, tiled),
            [Close, ToggleFloating, ToggleFullscreen]
        );
        let theme = HyprnuxTheme::new(true);
        assert_eq!(
            zone_width(&theme, ChromeStyle::Dots, tiled),
            3.0 * theme.sizing().chrome_cell
        );
    }

    /// In the left corner the nearest dot sits `chrome_edge` from
    /// the window's edge; on the right it clears the content's scrollbar.
    #[test]
    fn the_nearest_dot_sits_chrome_edge_in_and_clear_of_the_scrollbar() {
        let theme = HyprnuxTheme::new(true);
        let sizing = theme.sizing();
        let slack = (sizing.chrome_cell - sizing.chrome_dot) / 2.0;
        let left = zone_inset(&theme, ChromeStyle::Dots, WindowControlsSide::Left);
        assert_eq!(left + slack, sizing.chrome_edge);
        let right = zone_inset(&theme, ChromeStyle::Dots, WindowControlsSide::Right);
        assert!(right + slack > crate::components::scrollbar::BAR_ROOM);
    }

    #[test]
    fn only_the_handle_is_centered() {
        use WindowControlsSide::*;
        assert_eq!(Center.for_style(ChromeStyle::Handle), Center);
        assert_eq!(Center.for_style(ChromeStyle::Dots), Right);
        assert_eq!(Center.for_style(ChromeStyle::Menu), Right);
        assert_eq!(Left.for_style(ChromeStyle::Menu), Left);
        assert_eq!(Left.for_style(ChromeStyle::Handle), Left);
    }

    #[test]
    fn menu_collapsed_has_no_per_action_cells() {
        for action in ACTIONS {
            assert_eq!(
                specimen_ink(ChromeStyle::Menu, ForcedHover::None, action),
                None
            );
        }
    }

    /// Every `Menu` row is visible once the popover is open, only the
    /// hovered/forced row singled out.
    #[test]
    fn menu_open_shows_every_row_and_singles_out_one() {
        for action in ACTIONS {
            assert_eq!(
                specimen_ink(ChromeStyle::Menu, ForcedHover::Cluster, action),
                Some(false)
            );
        }
        let forced = ForcedHover::Item(ChromeAction::Close);
        assert_eq!(
            specimen_ink(ChromeStyle::Menu, forced, ChromeAction::Close),
            Some(true)
        );
        assert_eq!(
            specimen_ink(ChromeStyle::Menu, forced, ChromeAction::TogglePin),
            Some(false)
        );
    }
}
