//! "glass-items" — real, compositor-rendered liquid glass via
//! `components::glass_item`, with its clipping and z-order (see
//! `internal::subsurface::registry`'s `item_crop`/`restack` doc for the
//! mechanism); this page exists to look at it, not to explain it in
//! prose the way `pages::liquid_glass` does for the in-app shader.
//!
//! Layout, deliberately busy: colorful opaque cards, straddled directly by a
//! floating toolbar capsule and two round buttons, a scrolling list passing
//! underneath a third capsule, a clip demo, and a menu-overlap demo — so a
//! real compositor blur region always has genuinely different content to
//! sample (a card's own color, the transparent gap beside it, or scrolling
//! text), never a flat backdrop of its own. No opaque panel ever sits
//! behind a `glass_item` on this page: that would give the lens nothing to
//! show even when the compositor path is working (see the cards section
//! below).

use iced::widget::{column, container, row, scrollable, text, Space, Stack};
use iced::{Alignment, Border, Color, Element, Length, Padding};

use hyprnux_ui::components::{glass_item, menu_button_opened, MenuItem};
use hyprnux_ui::icons::IconName;
use hyprnux_ui::theme::HyprnuxTheme;
use hyprnux_ui::{primitives, GlassPreset};

use crate::Message;

/// `compositor_active` is `ShowcaseApp::glass_compositor_active`, kept live
/// by `hyprnux_ui::subsurface::capability_changed()` (see
/// `Message::GlassCapabilityChanged`'s doc) — **not** a fresh
/// `is_compositor_active()` read taken here in `view()`: the compositor
/// host connects lazily, from inside a `glass_item`'s own `draw()`, so a
/// `view()`-time call to `is_compositor_active()` can only ever see
/// whatever was true *before* the current frame's own `glass_item`s had a
/// chance to connect, and would show a stale "in-app fallback" readout
/// while the compositor path is in fact active.
///
/// `clip_offset`/`open_menu` are `--clip-offset`/`--open-menu` (see
/// `cli::CliArgs`'s own docs) — both let a QA bench screenshot this page's
/// clip/z-order demos deterministically, with no live pointer input.
pub fn view<'a>(
    theme: &'a HyprnuxTheme,
    compositor_active: bool,
    clip_offset: Option<f32>,
    open_menu: bool,
) -> Element<'a, Message> {
    column![
        status_line(compositor_active, theme),
        cards_with_floating_glass(theme),
        glass_list(theme),
        row![
            glass_scroll_clip_demo(theme, clip_offset),
            glass_menu_overlap_demo(theme, open_menu),
        ]
        .spacing(theme.spacing().lg),
    ]
    .spacing(theme.spacing().lg)
    .into()
}

/// "a label saying which path is active (compositor / in-app fallback)" —
/// the one piece of state on this page that isn't just a `glass_item` call.
/// `active` is `view`'s own `compositor_active` parameter — see its doc for
/// why this does not call `hyprnux_ui::subsurface::is_compositor_active()`
/// directly.
fn status_line<'a>(active: bool, theme: &'a HyprnuxTheme) -> Element<'a, Message> {
    let label = if active {
        "path: compositor (real ext-background-effect-v1 glass)"
    } else {
        "path: in-app fallback (backdrop-sampling shader)"
    };
    let color = if active {
        theme.colors().text_primary
    } else {
        theme.colors().text_secondary
    };

    container(
        text(label)
            .font(theme.fonts().text)
            .size(13.0)
            .style(theme.text_style(color)),
    )
    .padding(theme.spacing().xs)
    .into()
}

// ============================================================================
// Colorful opaque cards, straddled by a floating toolbar capsule and two
// round glass buttons — the densest real test of several simultaneously-
// visible glass items (see `glass_item`'s `id` uniqueness requirement: every
// one below is distinct).
//
// One `Stack`: the cards row *is* the background layer, never an opaque
// solid-color card under the overlay (the lens would sample one flat color
// and look just like the fallback shader even when the real
// `ext-background-effect-v1` path is active). The overlay is positioned by
// exact pixel offset
// (fixed widths below, mirroring `examples/subsurface_probe`'s identical
// layout technique) so the toolbar and buttons straddle real card edges and
// the transparent gaps between them.
// ============================================================================

const VIOLET_WIDTH: f32 = 280.0;
const GAP_1: f32 = 40.0;
const ORANGE_WIDTH: f32 = 200.0;
const GAP_2: f32 = 40.0;
const TEAL_WIDTH: f32 = 160.0;
const CARDS_ROW_WIDTH: f32 = VIOLET_WIDTH + GAP_1 + ORANGE_WIDTH + GAP_2 + TEAL_WIDTH;
const CARD_HEIGHT: f32 = 120.0;

fn cards_with_floating_glass<'a>(theme: &'a HyprnuxTheme) -> Element<'a, Message> {
    let preset = GlassPreset::clear(theme.is_dark());

    let card = |label: &'static str, color: Color, width: f32| {
        container(
            text(label)
                .font(theme.fonts().text)
                .size(14.0)
                .style(theme.text_style(Color::WHITE)),
        )
        .width(Length::Fixed(width))
        .height(Length::Fixed(CARD_HEIGHT))
        .padding(theme.spacing().sm)
        .align_y(Alignment::End)
        .style(move |_theme| container::Style {
            background: Some(iced::Background::Color(color)),
            border: Border {
                radius: theme.radii().medium.into(),
                ..Default::default()
            },
            ..Default::default()
        })
    };

    let cards_row = row![
        card("Violet", Color::from_rgb8(0x6b, 0x29, 0x9e), VIOLET_WIDTH),
        Space::new().width(GAP_1),
        card("Orange", Color::from_rgb8(0xeb, 0x7a, 0x1a), ORANGE_WIDTH),
        Space::new().width(GAP_2),
        card("Teal", Color::from_rgb8(0x0f, 0x8c, 0x85), TEAL_WIDTH),
    ];

    let toolbar_icon = |name: IconName| {
        container(primitives::icon(name, theme.sizing().icon_small, theme))
            .width(Length::Fixed(32.0))
            .height(Length::Fixed(32.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
    };

    // Straddles the Violet/Orange gap, near the row's top: its left half
    // sits on Violet's own color, its right half on Orange's, with the
    // transparent gap between them running straight through its middle.
    const TOOLBAR_WIDTH: f32 = 180.0;
    const TOOLBAR_HEIGHT: f32 = 48.0;
    const TOOLBAR_TOP: f32 = 8.0;
    let toolbar_left = VIOLET_WIDTH + GAP_1 / 2.0 - TOOLBAR_WIDTH / 2.0;
    let toolbar = floating(
        glass_item(
            row![
                toolbar_icon(IconName::Star),
                toolbar_icon(IconName::Gear),
                toolbar_icon(IconName::MagnifyingGlass),
                toolbar_icon(IconName::Heart),
            ]
            .spacing(theme.spacing().xxs),
            Length::Fixed(TOOLBAR_WIDTH),
            Length::Fixed(TOOLBAR_HEIGHT),
            preset,
            "glass-items-toolbar",
        ),
        toolbar_left,
        TOOLBAR_TOP,
    );

    // Both round buttons sit in a lower band than the toolbar (`ROUND_TOP`
    // starts 8px after the toolbar's own bottom edge, `TOOLBAR_TOP +
    // TOOLBAR_HEIGHT`), so neither ever overlaps it — every offset here
    // stays within the row's own bounds (no negative padding, no drawing
    // past the `Stack`'s declared size), just placed to straddle a real
    // card edge or the gap beside one.
    const ROUND_SIZE: f32 = 48.0;
    const ROUND_TOP: f32 = TOOLBAR_TOP + TOOLBAR_HEIGHT + 8.0;
    let round_button = |name: IconName, id: &'static str, left: f32| {
        floating(
            glass_item(
                primitives::icon(name, theme.sizing().icon_medium, theme),
                Length::Fixed(ROUND_SIZE),
                Length::Fixed(ROUND_SIZE),
                preset,
                id,
            ),
            left,
            ROUND_TOP,
        )
    };

    // Straddles Violet's own right edge and the start of the gap beside it —
    // a different edge than the toolbar above, so the two glass items read
    // as distinct, not stacked on the same seam.
    let round_a = round_button(
        IconName::Plus,
        "glass-items-round-a",
        VIOLET_WIDTH - ROUND_SIZE / 2.0,
    );
    // Straddles the Orange/Teal gap, on the row's other side.
    let round_b = round_button(
        IconName::Trash,
        "glass-items-round-b",
        VIOLET_WIDTH + GAP_1 + ORANGE_WIDTH + GAP_2 / 2.0 - ROUND_SIZE / 2.0,
    );

    Stack::new()
        .push(cards_row)
        .push(toolbar)
        .push(round_a)
        .push(round_b)
        .width(Length::Fixed(CARDS_ROW_WIDTH))
        .height(Length::Fixed(CARD_HEIGHT))
        .into()
}

/// Positions `content` at an exact `(left, top)` pixel offset within an
/// enclosing [`Stack`] — every `Stack` layer is otherwise placed at the
/// stack's own top-left corner, so a shrink-wrapped `container` with
/// asymmetric padding is what actually moves it: the container's own box
/// stays anchored at `(0, 0)`, but its padding pushes `content` inward by
/// exactly `(left, top)`. Callers on this page keep both non-negative and
/// within the enclosing `Stack`'s own declared size (see the callers below)
/// — negative padding might work for hanging an item off a card's far edge,
/// but that's unverified against this layout engine and deliberately not
/// exercised here.
fn floating<'a>(content: Element<'a, Message>, left: f32, top: f32) -> Element<'a, Message> {
    container(content)
        .padding(Padding {
            top,
            right: 0.0,
            bottom: 0.0,
            left,
        })
        .into()
}

// ============================================================================
// A list, scrolling underneath a pinned glass capsule — `Stack`'d rather
// than laid out above/below it, so the rows visibly pass *behind* the lens
// as the list scrolls instead of just sitting next to it. This exercises
// `glass_item`'s "fully clipped/off-screen ⇒ not presented" rule (see
// `internal::subsurface::registry`'s doc) once this whole section scrolls
// out of the page's own ambient viewport — but not the *partial*-clip crop:
// `pinned` is `Stack`-positioned at a fixed offset,
// never itself moved, so it is always either fully visible or fully
// clipped, never partially. `glass_scroll_clip_demo` below is where the
// partial crop is actually exercised.
// ============================================================================

fn glass_list<'a>(theme: &'a HyprnuxTheme) -> Element<'a, Message> {
    let preset = GlassPreset::clear(theme.is_dark());

    let mut rows = column![].spacing(theme.spacing().xxs);
    for i in 0..16u32 {
        rows = rows.push(
            container(
                text(format!("Row {:02} — plain content, no glass", i + 1))
                    .font(theme.fonts().text)
                    .size(13.0)
                    .style(theme.text_style(theme.colors().text_secondary)),
            )
            .padding(theme.spacing().xs),
        );
    }

    let pinned = container(glass_item(
        text("Pinned — the list scrolls underneath this")
            .font(theme.fonts().text)
            .size(13.0)
            .style(theme.text_style(theme.colors().text_primary)),
        Length::Fixed(320.0),
        Length::Fixed(40.0),
        preset,
        "glass-items-list-pin",
    ))
    .width(Length::Fill)
    .align_x(Alignment::Center)
    .padding(Padding {
        top: theme.spacing().xs,
        ..Padding::ZERO
    });

    Stack::new()
        .push(
            scrollable(rows)
                .height(Length::Fixed(220.0))
                .width(Length::Fill),
        )
        .push(pinned)
        .width(Length::Fill)
        .height(Length::Fixed(220.0))
        .into()
}

// ============================================================================
// Scroll-clip demo — a `glass_item` capsule cropped by a clipping
// ancestor's viewport edge, exercising `internal::subsurface::registry`'s
// `item_crop`/`Item::set_crop` (the partial clip `glass_list` above never
// reaches — see that section's comment).
//
// Deterministic by construction, not by live scrolling: the capsule's own
// vertical position is `container` padding driven directly by
// `--clip-offset` (or an already-half-clipped default, so the page shows
// the crop with no flag at all), inside a `container().clip(true)` viewport
// band. A real, live-scrolling `iced::widget::scrollable` is deliberately
// *not* used here: `Scrollable` only ever applies its scroll offset as a
// **render-time** translation (`renderer.with_translation` around its
// content's `draw` call — see `iced_widget::scrollable::Scrollable::draw`),
// never by moving its content's actual `layout::Layout` bounds. A
// `glass_item`'s compositor subsurface is positioned from exactly those
// (unmoved) bounds (`registry.rs`'s `item_geometry`), so nesting one inside
// a live `Scrollable` would compute the right crop *ratio* against the
// scrolled viewport while still positioning the subsurface at its
// *unscrolled* screen coordinates — correct containment, wrong on-screen
// position, and not something this page should demonstrate as if it were
// correct. `container().clip(true)` applies no such translation (it only
// narrows the viewport it hands to its child — same source doc), so this
// demo's `bounds` are always the capsule's true, final position: a faithful
// test of the crop with none of that unrelated gap.
//
// Limit: a compositor `Item` cannot read the ambient renderer's current
// transformation stack (`iced_graphics::layer::Layer::transformation`, not
// exposed by `iced_wgpu::Renderer`), so it cannot track a live
// `Scrollable`'s translation the way it tracks `layout`-driven position
// changes.
// ============================================================================

const CLIP_VIEWPORT_WIDTH: f32 = 260.0;
const CLIP_VIEWPORT_HEIGHT: f32 = 72.0;
const CLIP_CAPSULE_HEIGHT: f32 = 64.0;

/// Default `--clip-offset` (logical px the capsule's top is pushed down
/// from the viewport's own top edge) — chosen so the capsule is already
/// half cropped by the viewport's bottom edge with no flag passed at all.
const CLIP_OFFSET_DEFAULT: f32 = CLIP_VIEWPORT_HEIGHT - CLIP_CAPSULE_HEIGHT / 2.0;

fn glass_scroll_clip_demo<'a>(
    theme: &'a HyprnuxTheme,
    clip_offset: Option<f32>,
) -> Element<'a, Message> {
    let preset = GlassPreset::clear(theme.is_dark());
    let offset = clip_offset.unwrap_or(CLIP_OFFSET_DEFAULT).max(0.0);
    let capsule_width = CLIP_VIEWPORT_WIDTH - theme.spacing().lg;

    let capsule = glass_item(
        text("Half-clipped by the viewport below")
            .font(theme.fonts().text)
            .size(12.0)
            .style(theme.text_style(theme.colors().text_primary)),
        Length::Fixed(capsule_width),
        Length::Fixed(CLIP_CAPSULE_HEIGHT),
        preset,
        "glass-items-clip-capsule",
    );

    let positioned = container(capsule).padding(Padding {
        top: offset,
        ..Padding::ZERO
    });

    let border_color = theme.colors().border_subtle;
    let radius = theme.radii().medium;
    let clip_viewport = container(positioned)
        .width(Length::Fixed(CLIP_VIEWPORT_WIDTH))
        .height(Length::Fixed(CLIP_VIEWPORT_HEIGHT))
        .clip(true)
        .style(move |_theme| container::Style {
            border: Border {
                color: border_color,
                width: 1.0,
                radius: radius.into(),
            },
            ..Default::default()
        });

    column![
        primitives::caption(
            "Scroll clip — glass item cropped by a clipping ancestor (--clip-offset N)",
            theme,
        ),
        clip_viewport,
    ]
    .spacing(theme.spacing().xs)
    .into()
}

// ============================================================================
// Menu-overlap demo — a `menu_button` (whose open
// panel is itself a `glass_item`, via `glass_panel` — see `menu_button`'s
// module doc) positioned to overlap an already-drawn `glass_item`,
// exercising `internal::subsurface::registry`'s per-frame z-order
// (`Registry::restack`): the panel is drawn — i.e. its own `Handle::visible`
// call happens — *after* `underlay`'s, since `Popover`'s floating content
// is an iced overlay, drawn in a separate, final pass after the base widget
// tree; it must end up stacked *above* `underlay`, not below it (a single
// `place_above(parent)` at creation time inserts at the *bottom* of the
// subsurface stack, so an earlier-created item would end up on top of a
// later one — backwards for "the thing opened later should be on top").
//
// `--open-menu` forces the menu open (`components::menu_button_opened`,
// `Popover::force_open`) so this can be screenshotted without a live click.
//
// Also the occluder demo: by default (`OverlayGlass::InApp`) the open menu
// panel draws through the in-app `BackdropGlassProgram` shader
// (`menu_panel_surface`), not `glass_item` — but `underlay`'s subsurface
// still sits above the *window's own surface* regardless, and would paint
// through the panel on top of it. `menu_panel_surface` wraps that in-app
// panel in `internal::subsurface::occluder`, so `underlay` falls back to
// in-app glass for as long as the menu covers it — see
// `components::glass_item`'s module doc, "Occluded by an in-app overlay".
// ============================================================================

fn glass_menu_overlap_demo<'a>(theme: &'a HyprnuxTheme, open_menu: bool) -> Element<'a, Message> {
    let preset = GlassPreset::clear(theme.is_dark());

    // Drawn first (this frame's earlier `Handle::visible` call, in the base
    // widget tree) — the menu panel opened over it must end up on top.
    let underlay = glass_item(
        primitives::icon(IconName::Star, theme.sizing().icon_medium, theme),
        Length::Fixed(120.0),
        Length::Fixed(64.0),
        preset,
        "glass-items-menu-underlay",
    );
    let underlay_positioned = container(underlay).padding(Padding {
        top: 40.0,
        left: 24.0,
        ..Padding::ZERO
    });

    let trigger = primitives::button_with_icon(
        IconName::DotsThreeVertical,
        "Actions",
        primitives::ButtonVariant::Secondary,
        Message::Noop,
        theme,
    );
    let items = vec![
        MenuItem::new(Some(IconName::Star), "Favorite", Message::Noop),
        MenuItem::new(Some(IconName::Trash), "Delete", Message::Noop).destructive(),
    ];
    let menu = if open_menu {
        menu_button_opened(trigger, items, "glass-items-menu-overlap", theme)
    } else {
        hyprnux_ui::components::menu_button(trigger, items, "glass-items-menu-overlap", theme)
    };

    let stage = Stack::new()
        .push(underlay_positioned)
        .push(menu)
        .width(Length::Fixed(220.0))
        .height(Length::Fixed(150.0));

    column![
        primitives::caption(
            "Menu overlap — open menu z-order vs. an earlier glass item (--open-menu). \
             The star button switches to in-app glass while the menu covers it, \
             instead of its subsurface painting through the panel.",
            theme,
        ),
        stage,
    ]
    .spacing(theme.spacing().xs)
    .into()
}
