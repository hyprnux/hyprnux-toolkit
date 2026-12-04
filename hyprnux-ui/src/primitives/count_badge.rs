//! Count and status badges: the small opaque pill a sidebar entry
//! carries for a count (the Updates count) and the corner badge of a
//! toolbar icon button (an activity indicator). One drawing, shared by
//! [`crate::components::nav_item_with_badge`],
//! [`crate::components::nav_item_rail_with`] and
//! [`crate::primitives::icon_button_with_badge`]. A badge says nothing about
//! what it counts, and its state is never colour alone: a count or a glyph
//! carries it, and a [`IconBadge::Dot`] goes with a tooltip from the caller.
//!
//! The pill is opaque, so it reads the same on the glass sidebar and the
//! glass toolbar. A count is `text_on_accent` on `accent_strong` (the pair
//! the theme keeps at 4.7:1); a text badge is `text_primary` on a neutral
//! ground.
//!
//! [`IconBadge::Progress`] adds a ring around the icon for work under way,
//! with the same count pill on the corner. The ring is drawn over the
//! button's own box, so it never changes the size. Like the skeletons and
//! the indeterminate bar it holds no animation state: an unknown fraction
//! turns with a `phase` the caller passes, from its own frame ticks.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{mouse, renderer, Clipboard, Shell};
use iced::alignment::{Horizontal, Vertical};
use iced::widget::text::LineHeight;
use iced::widget::{column, container, text, Space};
use iced::{Background, Border, Color, Element, Event, Length, Padding, Point, Rectangle, Size};

use crate::contrast::{composite, contrast_ratio};
use crate::icons::{icon_text, IconName};
use crate::primitives::indicator::{ring_canvas, spinner_glyph};
use crate::theme::{FontRole, HyprnuxTheme};
use crate::tokens::badge::{
    BADGE_MAX_COUNT, BADGE_NEUTRAL_TINT, BADGE_RING_STROKE, BADGE_RING_TRACK_TINT,
};
use crate::tokens::colors::SemanticColor;

/// The badge of a sidebar or rail entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavBadge {
    /// A count; past 99 it reads "99+", and 0 draws no badge, so a caller
    /// can pass its raw count.
    Count(u32),
    /// A short word ("New").
    Text(String),
    /// Something to look at, with no count: [`IconBadge::Dot`]'s disc on a
    /// meaning's colour ([`SemanticColor::Accent`] for something new,
    /// [`SemanticColor::Warning`] for something the person should check).
    /// A dot carries no text, so the caller says what it means in the
    /// entry's tooltip.
    Dot(SemanticColor),
}

/// The corner badge of an icon button.
///
/// `PartialEq` only: [`IconBadge::Progress`] holds an `f32`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum IconBadge {
    /// No badge: the button is a plain [`crate::primitives::icon_button`].
    None,
    /// Something new. A dot carries no text, so the caller gives the button
    /// a tooltip that says what it means.
    Dot,
    /// A count; past 99 it reads "99+", and 0 draws no badge.
    Count(u32),
    /// A result: the glyph's shape on its meaning's colour (a warning
    /// triangle on `Warning`, a check on `Success`).
    Glyph(IconName, SemanticColor),
    /// Work under way: a ring around the icon, and the count of what is
    /// under way on the corner (a count pill, as [`IconBadge::Count`]).
    ///
    /// `fraction` `Some(f)` fills the ring from the top, clockwise, to `f`
    /// (clamped to `0.0..=1.0`); `None` is an arc turning with the `phase`
    /// the caller passes to
    /// [`icon_button_with_badge_phase`](crate::primitives::icon_button_with_badge_phase),
    /// and, under reduce motion, the static spinner glyph instead: a still
    /// arc would read as a fraction. `count` `None` or `Some(0)` draws no
    /// pill.
    Progress {
        fraction: Option<f32>,
        count: Option<u32>,
    },
}

/// A count as a badge spells it: "99+" past [`BADGE_MAX_COUNT`].
pub fn count_text(count: u32) -> String {
    if count > BADGE_MAX_COUNT {
        format!("{BADGE_MAX_COUNT}+")
    } else {
        count.to_string()
    }
}

/// The count pill: `text` in `text_on_accent` on `accent_strong`, at
/// [`crate::tokens::Sizing::count_badge`] high; a single character makes a
/// circle. Public for a count drawn somewhere this crate has no sibling
/// for; `text` is usually [`count_text`].
pub fn count_badge<'a, Message: 'a>(text: &str, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let colors = theme.colors();
    pill(
        text,
        opaque(colors.accent_strong),
        colors.text_on_accent,
        theme,
    )
}

/// The badge a nav item draws at its end, or `None` for a zero count: a
/// count on the accent pill, a word on the neutral one.
pub(crate) fn nav_badge<'a, Message: 'a>(
    badge: &NavBadge,
    theme: &HyprnuxTheme,
) -> Option<Element<'a, Message>> {
    match badge {
        NavBadge::Count(0) => None,
        NavBadge::Count(count) => Some(count_badge(&count_text(*count), theme)),
        NavBadge::Text(word) => Some(pill(
            word,
            neutral_pill_fill(theme),
            theme.text_primary(),
            theme,
        )),
        NavBadge::Dot(color) => Some(dot(*color, theme)),
    }
}

/// The dot badge's disc: `badge_dot` wide, on `color`, opaque.
fn dot<'a, Message: 'a>(color: SemanticColor, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let size = theme.sizing().badge_dot;
    disc(
        size,
        opaque(theme.colors().resolve(color)),
        Space::new().into(),
    )
}

/// The badge an icon button pins to its icon's corner, or `None`.
pub(crate) fn icon_badge<'a, Message: 'a>(
    badge: IconBadge,
    theme: &HyprnuxTheme,
) -> Option<Element<'a, Message>> {
    match badge {
        IconBadge::None | IconBadge::Count(0) => None,
        IconBadge::Count(count)
        | IconBadge::Progress {
            count: Some(count @ 1..),
            ..
        } => Some(count_badge(&count_text(count), theme)),
        IconBadge::Progress { .. } => None,
        IconBadge::Dot => Some(dot(SemanticColor::Accent, theme)),
        IconBadge::Glyph(icon, meaning) => {
            let fill = opaque(theme.colors().resolve(meaning));
            let glyph = icon_text(icon, theme.sizing().count_badge_glyph)
                .line_height(LineHeight::Relative(1.0))
                .style(theme.text_style(ink_on(fill)));
            Some(disc(theme.sizing().count_badge, fill, glyph.into()))
        }
    }
}

/// The ring an icon button draws around its icon for a
/// [`IconBadge::Progress`], or `None` for any other badge: a square canvas
/// [`ring_side`] wide, for the caller to center on the icon.
pub(crate) fn icon_ring<'a, Message: 'a>(
    badge: IconBadge,
    phase: f32,
    theme: &HyprnuxTheme,
) -> Option<Element<'a, Message>> {
    let IconBadge::Progress { fraction, .. } = badge else {
        return None;
    };
    let colors = theme.colors();
    if shows_spinner_glyph(fraction, theme.reduce_motion()) {
        return Some(spinner_glyph(ring_side(theme), colors.accent, theme));
    }
    let track = Color {
        a: BADGE_RING_TRACK_TINT,
        ..colors.text_primary
    };
    Some(ring_canvas(
        fraction.map(ring_fraction),
        ring_start_degrees(phase),
        ring_side(theme),
        BADGE_RING_STROKE,
        colors.accent,
        track,
    ))
}

/// The ring's outer diameter: the icon with a little air all round, never
/// wider than the button.
pub(crate) fn ring_side(theme: &HyprnuxTheme) -> f32 {
    let side = theme.sizing().icon_medium + 2.0 * theme.spacing().xxs;
    side.min(theme.sizing().control_height)
}

/// A progress fraction as the ring draws it: `0.0..=1.0`, and 0 for a
/// value that is not a number.
fn ring_fraction(fraction: f32) -> f32 {
    if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Whether the ring gives way to the static spinner glyph: an indeterminate
/// ring under reduce motion, where a still arc would pass for a fraction.
fn shows_spinner_glyph(fraction: Option<f32>, reduce_motion: bool) -> bool {
    fraction.is_none() && reduce_motion
}

/// Where an indeterminate ring's arc starts, in degrees from the 3 o'clock
/// axis: the top, plus one turn per cycle of `phase` (wrapping). At the
/// top for a `phase` that is not a number.
fn ring_start_degrees(phase: f32) -> f32 {
    let turn = if !phase.is_finite() {
        0.0
    } else {
        phase.rem_euclid(1.0)
    };
    -90.0 + turn * 360.0
}

/// `badge` pinned to the top-right corner of a square `icon`-px glyph whose
/// own top-left sits at `origin` in `base`: the badge's left cap is
/// centered on that corner, so it covers only the glyph's corner and a
/// longer count grows to the right. `base` keeps its own size, and the
/// badge is drawn only: it takes no events.
pub(crate) fn on_icon_corner<'a, Message: 'a>(
    base: impl Into<Element<'a, Message>>,
    badge: Element<'a, Message>,
    origin: Point,
    icon: f32,
) -> Element<'a, Message> {
    Element::new(CornerBadge {
        base: base.into(),
        badge,
        anchor: Point::new(origin.x + icon, origin.y),
    })
}

/// A pill of `label` at the count badge height, never narrower than tall.
fn pill<'a, Message: 'a>(
    label: &str,
    fill: Color,
    ink: Color,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let height = theme.sizing().count_badge;
    let label = text(label.to_string())
        .size(theme.typography().label)
        .font(theme.font_at_weight(FontRole::Small, theme.typography().weights.semibold))
        .line_height(LineHeight::Relative(1.0))
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .style(theme.text_style(ink));
    // The zero-height space keeps a one-character pill a circle.
    let content = column![
        Space::new().width(Length::Fixed(height)).height(0.0),
        container(label)
            .center_y(Length::Fixed(height))
            .padding([0.0, theme.spacing().xxs]),
    ]
    .align_x(iced::Alignment::Center);
    container(content)
        .style(move |_theme: &iced::Theme| container::Style {
            background: Some(Background::Color(fill)),
            border: Border {
                radius: (height / 2.0).into(),
                ..Border::default()
            },
            ..Default::default()
        })
        .into()
}

/// A `size`-px disc of `fill` with `content` centered on it.
fn disc<'a, Message: 'a>(
    size: f32,
    fill: Color,
    content: Element<'a, Message>,
) -> Element<'a, Message> {
    container(content)
        .center_x(Length::Fixed(size))
        .center_y(Length::Fixed(size))
        .style(move |_theme: &iced::Theme| container::Style {
            background: Some(Background::Color(fill)),
            border: Border {
                radius: (size / 2.0).into(),
                ..Border::default()
            },
            ..Default::default()
        })
        .into()
}

fn opaque(color: Color) -> Color {
    Color { a: 1.0, ..color }
}

/// The neutral pill's ground: `text_primary` at [`BADGE_NEUTRAL_TINT`] over
/// the opaque window tint, so it is solid whatever glass it sits on.
pub(crate) fn neutral_pill_fill(theme: &HyprnuxTheme) -> Color {
    composite(
        Color {
            a: BADGE_NEUTRAL_TINT,
            ..theme.text_primary()
        },
        theme.opaque_base(),
    )
}

/// The ground style of [`neutral_pill`]: [`neutral_pill_fill`], a 1 px
/// `border_emphasis` stroke and a radius of half
/// [`crate::tokens::Sizing::badge_height`].
pub(crate) fn neutral_pill_style(theme: &HyprnuxTheme) -> container::Style {
    container::Style {
        background: Some(Background::Color(neutral_pill_fill(theme))),
        border: Border {
            color: theme.colors().border_emphasis,
            width: 1.0,
            radius: (theme.sizing().badge_height / 2.0).into(),
        },
        ..container::Style::default()
    }
}

/// An opaque neutral pill around `content`: [`neutral_pill_style`] on a
/// ground [`crate::tokens::Sizing::badge_height`] high, `content` centred
/// vertically, so a mark or a count reads on any picture. `padding` is the
/// caller's: a text pill pads its sides, an icon chip that is already a
/// square of the pill's height takes none.
pub(crate) fn neutral_pill<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    padding: impl Into<Padding>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let style = neutral_pill_style(theme);
    container(content)
        .padding(padding)
        .center_y(Length::Fixed(theme.sizing().badge_height))
        .style(move |_: &iced::Theme| style)
        .into()
}

/// White or black, whichever reads better on `fill`, as `badge` picks.
fn ink_on(fill: Color) -> Color {
    if contrast_ratio(Color::WHITE, fill) >= contrast_ratio(Color::BLACK, fill) {
        Color::WHITE
    } else {
        Color::BLACK
    }
}

/// [`on_icon_corner`]'s widget: lays `badge` out at its natural size around
/// `anchor`, and reports `base`'s size only.
struct CornerBadge<'a, Message> {
    base: Element<'a, Message>,
    badge: Element<'a, Message>,
    anchor: Point,
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for CornerBadge<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.base), Tree::new(&self.badge)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.base, &self.badge]);
    }

    fn size(&self) -> Size<Length> {
        self.base.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.base.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let base = self
            .base
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        let badge = self.badge.as_widget_mut().layout(
            &mut tree.children[1],
            renderer,
            &layout::Limits::new(Size::ZERO, Size::INFINITE),
        );
        let height = badge.size().height;
        let badge = badge.move_to(Point::new(
            self.anchor.x - height / 2.0,
            self.anchor.y - height / 2.0,
        ));
        layout::Node::with_children(base.size(), vec![base, badge])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        if let Some(base) = layout.children().next() {
            self.base
                .as_widget_mut()
                .operate(&mut tree.children[0], base, renderer, operation);
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if let Some(base) = layout.children().next() {
            self.base.as_widget_mut().update(
                &mut tree.children[0],
                event,
                base,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let mut children = layout.children();
        if let Some(base) = children.next() {
            self.base.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                base,
                cursor,
                viewport,
            );
        }
        if let Some(badge) = children.next() {
            self.badge.as_widget().draw(
                &tree.children[1],
                renderer,
                theme,
                style,
                badge,
                cursor,
                viewport,
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        layout
            .children()
            .next()
            .map(|base| {
                self.base.as_widget().mouse_interaction(
                    &tree.children[0],
                    base,
                    cursor,
                    viewport,
                    renderer,
                )
            })
            .unwrap_or_default()
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: iced::Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        let base = layout.children().next()?;
        self.base.as_widget_mut().overlay(
            &mut tree.children[0],
            base,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_count_past_99_reads_99_plus() {
        assert_eq!(count_text(0), "0");
        assert_eq!(count_text(7), "7");
        assert_eq!(count_text(99), "99");
        assert_eq!(count_text(100), "99+");
        assert_eq!(count_text(u32::MAX), "99+");
    }

    #[test]
    fn a_zero_count_draws_no_badge() {
        let theme = HyprnuxTheme::new(true);
        assert!(nav_badge::<()>(&NavBadge::Count(0), &theme).is_none());
        assert!(nav_badge::<()>(&NavBadge::Count(3), &theme).is_some());
        assert!(nav_badge::<()>(&NavBadge::Dot(SemanticColor::Accent), &theme).is_some());
        assert!(nav_badge::<()>(&NavBadge::Dot(SemanticColor::Warning), &theme).is_some());
        assert!(icon_badge::<()>(IconBadge::Count(0), &theme).is_none());
        assert!(icon_badge::<()>(IconBadge::None, &theme).is_none());
        assert!(icon_badge::<()>(IconBadge::Dot, &theme).is_some());
    }

    #[test]
    fn a_progress_fraction_is_clamped_to_the_ring() {
        assert_eq!(ring_fraction(-0.5), 0.0);
        assert_eq!(ring_fraction(0.0), 0.0);
        assert_eq!(ring_fraction(0.4), 0.4);
        assert_eq!(ring_fraction(1.0), 1.0);
        assert_eq!(ring_fraction(7.0), 1.0);
        assert_eq!(ring_fraction(f32::INFINITY), 0.0);
        assert_eq!(ring_fraction(f32::NAN), 0.0);
    }

    /// The arc starts at the top and makes one turn per cycle of phase; a
    /// broken phase leaves it at the top.
    #[test]
    fn an_indeterminate_arc_turns_with_the_phase() {
        assert_eq!(ring_start_degrees(0.0), -90.0);
        assert_eq!(ring_start_degrees(0.25), 0.0);
        assert_eq!(ring_start_degrees(0.5), 90.0);
        assert_eq!(ring_start_degrees(1.0), -90.0);
        assert_eq!(ring_start_degrees(1.25), 0.0);
        assert_eq!(ring_start_degrees(-0.25), 180.0);
        assert_eq!(ring_start_degrees(f32::NAN), -90.0);
    }

    /// Under reduce motion an indeterminate ring is the spinner glyph, never
    /// a still arc that would pass for a fraction; a fraction keeps its ring.
    #[test]
    fn reduce_motion_trades_the_indeterminate_arc_for_the_glyph() {
        assert!(shows_spinner_glyph(None, true));
        assert!(!shows_spinner_glyph(None, false));
        assert!(!shows_spinner_glyph(Some(0.28), true));
        assert!(!shows_spinner_glyph(Some(0.28), false));
        let mut theme = HyprnuxTheme::new(true);
        theme.set_reduce_motion(true);
        let badge = IconBadge::Progress {
            fraction: None,
            count: None,
        };
        assert!(icon_ring::<()>(badge, 0.3, &theme).is_some());
    }

    /// A progress badge draws the same pill as a count, or none for no
    /// count or a zero one; only a progress badge has a ring.
    #[test]
    fn a_progress_badge_carries_a_count_pill_and_a_ring() {
        let theme = HyprnuxTheme::new(true);
        let progress = |fraction, count| IconBadge::Progress { fraction, count };
        assert!(icon_badge::<()>(progress(Some(0.4), Some(3)), &theme).is_some());
        assert!(icon_badge::<()>(progress(None, Some(120)), &theme).is_some());
        assert!(icon_badge::<()>(progress(Some(0.4), Some(0)), &theme).is_none());
        assert!(icon_badge::<()>(progress(None, None), &theme).is_none());
        for badge in [progress(None, None), progress(Some(1.0), Some(3))] {
            assert!(icon_ring::<()>(badge, 0.0, &theme).is_some());
        }
        for badge in [IconBadge::None, IconBadge::Dot, IconBadge::Count(3)] {
            assert!(icon_ring::<()>(badge, 0.0, &theme).is_none());
        }
        // The pill's text is the count's, "99+" past 99.
        assert_eq!(count_text(3), "3");
        assert_eq!(count_text(120), "99+");
    }

    /// The ring fits inside the button whatever the text scale.
    #[test]
    fn the_ring_fits_the_button() {
        let theme = HyprnuxTheme::new(true);
        let side = ring_side(&theme);
        assert!(side > theme.sizing().icon_medium);
        assert!(side <= theme.sizing().control_height);
    }

    /// The badge's text clears 4.5:1 on its own opaque ground, in both
    /// modes and for a pale accent too.
    #[test]
    fn badge_text_reads_on_its_ground() {
        for dark in [true, false] {
            for accent in [None, Some("#F5D90A"), Some("#E9F5FF")] {
                let mut theme = HyprnuxTheme::new(true);
                theme.set_dark(dark);
                theme.set_accent(accent);
                let colors = theme.colors();
                let count = contrast_ratio(colors.text_on_accent, opaque(colors.accent_strong));
                assert!(count >= 4.5, "count {count} (dark {dark}, {accent:?})");
                let ground = neutral_pill_fill(&theme);
                for ink in [theme.text_primary(), theme.text_secondary()] {
                    let ratio = contrast_ratio(ink, ground);
                    assert!(ratio >= 4.5, "neutral {ratio} (dark {dark})");
                }
            }
        }
    }

    /// The neutral pill's ground is one set of values: the opaque neutral
    /// fill, a 1 px emphasis stroke, a radius of half the height.
    #[test]
    fn the_neutral_pill_ground_is_one_opaque_stroked_round_ended_style() {
        for dark in [true, false] {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            let style = neutral_pill_style(&theme);
            let fill = neutral_pill_fill(&theme);
            assert_eq!(fill.a, 1.0, "opaque (dark {dark})");
            assert_eq!(style.background, Some(Background::Color(fill)));
            assert_eq!(style.border.color, theme.colors().border_emphasis);
            assert_eq!(style.border.width, 1.0);
            let radius: [f32; 4] = style.border.radius.into();
            assert_eq!(radius, [theme.sizing().badge_height / 2.0; 4]);
        }
    }

    /// The pill ground a screen draws, as the recorder writes it: the
    /// stroked quads with a radius of half `badge_height`, bounds left out.
    fn pill_grounds(drawn: &str, theme: &HyprnuxTheme) -> Vec<String> {
        let radius = theme.sizing().badge_height / 2.0;
        drawn
            .lines()
            .filter(|line| line.trim_start().starts_with("quad "))
            .filter(|line| line.ends_with(&format!("radius {radius},{radius},{radius},{radius}")))
            .filter(|line| line.contains(" border "))
            .map(|line| line[line.find(" fill ").expect("a quad has a fill")..].to_string())
            .collect()
    }

    /// The tile mark and the slideshow's "+N" pill draw the same ground,
    /// in both modes: same fill, stroke colour and width, radius.
    #[test]
    fn the_tile_mark_and_the_slideshow_pill_draw_the_same_ground() {
        use crate::components::{
            slideshow_preview, tile_grid, GridTile, SlideshowPreviewOptions, TileGridOptions,
            TileMarker, TileMarkerKind,
        };
        for dark in [true, false] {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            let room = Size::new(480.0, 240.0);

            let tiles = vec![GridTile::new(0, "Tile", false)
                .with_marker(TileMarker::new(TileMarkerKind::Slideshow, "Slideshow"))];
            let grid: Element<'_, ()> = tile_grid(
                tiles,
                TileGridOptions::default(),
                |_, _| Space::new().width(Length::Fill).height(60.0).into(),
                |_| (),
                &theme,
            );
            let mark = pill_grounds(&crate::render_golden::record(grid, room, &theme), &theme);

            let pictures: Vec<_> = (0..5)
                .map(|_| iced::widget::image::Handle::from_rgba(1, 1, vec![0, 0, 0, 255]))
                .collect();
            let slideshow: Element<'_, ()> =
                slideshow_preview(&pictures, 0, SlideshowPreviewOptions::default(), &theme);
            let more = pill_grounds(
                &crate::render_golden::record(slideshow, room, &theme),
                &theme,
            );

            assert_eq!(mark.len(), 1, "one mark ground (dark {dark}): {mark:?}");
            assert_eq!(
                more.len(),
                1,
                "one more pill ground (dark {dark}): {more:?}"
            );
            assert_eq!(mark, more, "(dark {dark})");
        }
    }

    /// The badge is drawn over the icon's corner without changing the size
    /// the button reports.
    #[test]
    fn a_corner_badge_keeps_the_base_size() {
        let theme = HyprnuxTheme::new(true);
        let base = Space::new().width(36.0).height(36.0);
        let badge = count_badge::<()>("120", &theme);
        let mut element = on_icon_corner(base, badge, Point::new(8.0, 8.0), 20.0);
        let mut tree = Tree::new(&element);
        let renderer = crate::internal::test_support::renderer();
        let node = element.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(400.0, 400.0)),
        );
        assert_eq!(node.size(), Size::new(36.0, 36.0));
        let badge = &node.children()[1];
        let height = theme.sizing().count_badge;
        assert_eq!(badge.size().height, height);
        // The left cap is centered on the icon's top-right corner.
        assert_eq!(badge.bounds().x + height / 2.0, 8.0 + 20.0);
        assert_eq!(badge.bounds().y + height / 2.0, 8.0);
    }
}
