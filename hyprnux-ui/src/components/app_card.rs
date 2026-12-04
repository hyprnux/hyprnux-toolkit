//! One app as a tile or a row: its icon, title, one line of
//! summary, a row of badges and an optional trailing control (a compact
//! `install_button`). Generic: the caller draws the icon and the badges and
//! gets a press back; the card knows nothing about apps.
//!
//! The press area is the whole card, a button *under* the content, and the
//! trailing control is drawn above it, never inside it: the card is not a
//! button around another button. Over the trailing control the card does
//! not take the press nor show its hover. A tile is one Tab stop (give its
//! trailing control `tab_stop: false`, it is a pointer shortcut); a row is
//! two, the row then its trailing control.
//!
//! Every text slot has a fixed height and the title and summary are cut to
//! one line with "…", so every card of a layout has the same height and
//! [`app_card_skeleton`] draws exactly that size while the data loads
//! ([`app_card_skeleton_captioned`] for cards with a caption line).

use iced::widget::{button, column, container, row, Space, Stack};
use iced::{Background, Border, Color, Element, Font, Length};

use crate::components::focus::Focusable;
use crate::contrast::composite;
use crate::primitives::skeleton::{skeleton_block, skeleton_line};
use crate::theme::{FontRole, HyprnuxTheme, SurfaceLevel};
use crate::tint::Tint;
use crate::tokens::app_icon_radius;

/// What a card shows.
pub struct AppCardContent<'a, Message> {
    /// Drawn by the caller: a real icon clipped to `app_icon_radius`, or
    /// `app_icon_fallback`, at `Sizing::app_card_tile_icon` or
    /// `app_card_row_icon`.
    pub icon: Element<'a, Message>,
    pub title: String,
    /// A second, smaller line right under the title, telling apart two
    /// apps of the same name (their package). Cut in the middle, whole on
    /// hover. `Some` adds one caption line to the card's height, so a grid
    /// gives one to every card or to none (`Some("")` keeps an empty line).
    /// Every form shows it but [`app_card_poster`].
    pub caption: Option<String>,
    /// One line, cut with "…".
    pub summary: Option<String>,
    /// `source_badge` and the like.
    pub badges: Vec<Element<'a, Message>>,
    /// A compact `install_button`, or anything; drawn above the press area.
    pub trailing: Option<Element<'a, Message>>,
}

/// The two forms of [`app_card`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CardLayout {
    /// Icon on top, text under it. Fills its width: a grid column, or a
    /// fixed width the caller gives it on a shelf (a horizontal scroll has
    /// no width to fill).
    #[default]
    Tile,
    /// Full width, icon leading, like a list row.
    Row,
}

/// [`app_card`]'s options, built with `..Default::default()`.
#[derive(Debug, Clone, Default)]
pub struct AppCardOptions {
    pub layout: CardLayout,
    /// Unavailable: no press, no Tab stop, `text_disabled` ink and a veiled
    /// icon. The card leaves its trailing control as given: pass it
    /// disabled too (`InstallButtonOptions::disabled`).
    pub dimmed: bool,
    /// QA: draws the hover look without a pointer, as
    /// `PressableRowOptions::highlighted` does.
    pub highlighted: bool,
    /// So the app can give focus back to the card (the one Back returns
    /// to), with `iced::widget::operation::focus(id)`.
    pub id: Option<iced::widget::Id>,
    /// [`app_card_feature`]'s plate and [`app_card_poster`]'s whole card:
    /// the icon's own tint (`tint::tint_from_rgba`), computed once per
    /// icon. `None` is the window's neutral tint; [`app_card`] has none.
    pub backdrop: Option<Tint>,
}

/// The card. See the module doc for its press area and Tab stops.
pub fn app_card<'a, Message: Clone + 'a>(
    content: AppCardContent<'a, Message>,
    options: AppCardOptions,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let AppCardContent {
        icon,
        title,
        caption,
        summary,
        badges,
        trailing,
    } = content;
    let colors = theme.colors();
    let (icon, title_ink, summary_ink) = dimmable(
        icon,
        options.dimmed,
        (colors.text_primary, colors.text_secondary),
        theme,
    );
    let title = one_line(title, Slot::Title, title_ink, theme);
    let caption = caption.map(|caption| caption_line(caption, summary_ink, theme));
    let summary = one_line(
        summary.unwrap_or_default(),
        Slot::Summary,
        summary_ink,
        theme,
    );
    let badges = row(badges)
        .spacing(theme.spacing().xxs)
        .align_y(iced::Alignment::Center);
    let badge_height = theme.sizing().badge_height;
    let gap = theme.spacing().xxs;

    let body: Element<'a, Message> = match options.layout {
        CardLayout::Tile => {
            // The trailing control sits in the icon's row, at its end, so it
            // never covers the text.
            let top = row![icon, Space::new().width(Length::Fill)]
                .extend(trailing)
                .align_y(iced::Alignment::Start);
            column![top, Space::new().height(theme.spacing().xs), title]
                .extend(caption)
                .push(summary)
                .push(
                    container(badges)
                        .height(Length::Fixed(badge_height))
                        .clip(true)
                        .align_y(iced::Alignment::Center),
                )
                .spacing(gap)
                .into()
        }
        CardLayout::Row => {
            let second = row![summary, badges]
                .spacing(theme.spacing().xs)
                .align_y(iced::Alignment::Center);
            let text = column![title]
                .extend(caption)
                .push(container(second).height(Length::Fixed(row_second_line(theme))))
                .spacing(gap)
                .width(Length::Fill);
            row![icon, text]
                .extend(trailing)
                .spacing(theme.spacing().sm)
                .align_y(iced::Alignment::Center)
                .into()
        }
    };
    let body = container(body)
        .padding(card_padding(theme))
        .width(Length::Fill);

    let radius = theme.radii_for(SurfaceLevel::Regular);
    let surface = Surface::of(theme, options.highlighted);
    under_press(
        body.into(),
        options,
        on_press,
        move |status| surface.style(status, radius),
        radius,
        theme,
    )
}

/// One app as a feature card: its icon on a plate of `options.backdrop`
/// (the window's neutral tint without one) at the card's start, then the
/// title with the trailing control at its end, two lines of summary and a
/// `meta` line under them (its license, its source). For a category's grid
/// of a few dozen apps, where a tile says too little. `content.badges` go
/// at the end of the meta line. Same press area and Tab stops as a tile.
/// Its height is the plate's or the text column's, the taller (the column
/// at a large text scale), the same for every card whatever its summary.
pub fn app_card_feature<'a, Message: Clone + 'a>(
    content: AppCardContent<'a, Message>,
    meta: Vec<Element<'a, Message>>,
    options: AppCardOptions,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    use crate::tokens::app_card::{FEATURE_PLATE, SUMMARY_LINES};
    let AppCardContent {
        icon,
        title,
        caption,
        summary,
        badges,
        trailing,
    } = content;
    let colors = theme.colors();
    let (icon, title_ink, summary_ink) = dimmable(
        icon,
        options.dimmed,
        (colors.text_primary, colors.text_secondary),
        theme,
    );
    let tint = backdrop(&options, theme);
    let plate = container(icon)
        .center_x(Length::Fixed(FEATURE_PLATE))
        .center_y(Length::Fixed(FEATURE_PLATE))
        .style(plate_style(tint, theme.radii().large));

    let title = one_line(title, Slot::Heading, title_ink, theme);
    let caption = caption.map(|caption| caption_line(caption, summary_ink, theme));
    let heading = row![container(title).width(Length::Fill)]
        .extend(trailing)
        .spacing(theme.spacing().xs)
        .align_y(iced::Alignment::Center);
    // Wrapped, then cut at the last whole line the slot holds.
    let summary_height = Slot::Summary.height(theme) * SUMMARY_LINES;
    let summary = container(
        iced::widget::text(summary.unwrap_or_default())
            .font(Slot::Summary.font(theme))
            .size(Slot::Summary.size(theme))
            .line_height(iced::widget::text::LineHeight::Relative(LINE))
            .style(theme.text_style(summary_ink)),
    )
    .height(Length::Fixed(summary_height))
    .clip(true);
    let meta = container(
        row(meta.into_iter().chain(badges))
            .spacing(theme.spacing().xs)
            .align_y(iced::Alignment::Center),
    )
    .height(Length::Fixed(theme.sizing().badge_height))
    .clip(true)
    .align_y(iced::Alignment::Center);
    let text = column![heading]
        .extend(caption)
        .push(summary)
        .push(meta)
        .spacing(theme.spacing().xxs)
        .width(Length::Fill);
    let body = container(
        row![plate, text]
            .spacing(theme.spacing().sm)
            .align_y(iced::Alignment::Center),
    )
    .padding(card_padding(theme))
    .width(Length::Fill);

    let radius = theme.radii_for(SurfaceLevel::Regular);
    let surface = Surface::of(theme, options.highlighted);
    under_press(
        body.into(),
        options,
        on_press,
        move |status| surface.style(status, radius),
        radius,
        theme,
    )
}

/// One app as a poster: the whole card in `options.backdrop`'s gradient
/// (the window's neutral tint without one), its icon in the middle, and a
/// band at the foot with the title, the summary on one line and the
/// trailing control, in the tint's ink. For a shelf of a few picked apps.
/// Fills its width, at `tokens::app_card::POSTER_HEIGHT`. Same press area
/// and Tab stops as a tile; `content.badges` are not shown.
pub fn app_card_poster<'a, Message: Clone + 'a>(
    content: AppCardContent<'a, Message>,
    options: AppCardOptions,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    use crate::tokens::app_card::POSTER_HEIGHT;
    let AppCardContent {
        icon,
        title,
        summary,
        trailing,
        ..
    } = content;
    let tint = backdrop(&options, theme);
    let (icon, title_ink, summary_ink) =
        dimmable(icon, options.dimmed, (tint.ink, tint.ink), theme);
    let words = column![
        one_line(title, Slot::Title, title_ink, theme),
        one_line(
            summary.unwrap_or_default(),
            Slot::Summary,
            summary_ink,
            theme
        ),
    ]
    .width(Length::Fill);
    let band_fill = tint.end;
    let band_radius = theme.radii().medium;
    let band = container(
        row![words]
            .extend(trailing)
            .spacing(theme.spacing().xs)
            .align_y(iced::Alignment::Center),
    )
    .padding([theme.spacing().xs, theme.spacing().sm])
    .width(Length::Fill)
    .style(move |_theme: &iced::Theme| container::Style {
        background: Some(Background::Color(band_fill)),
        border: Border {
            radius: band_radius.into(),
            ..Border::default()
        },
        ..Default::default()
    });
    let body = container(
        column![
            container(icon)
                .center_x(Length::Fill)
                .center_y(Length::Fill),
            band
        ]
        .spacing(theme.spacing().xs),
    )
    .padding(theme.spacing().xs)
    .width(Length::Fill)
    .height(Length::Fixed(POSTER_HEIGHT));

    let radius = theme.radii().large;
    let highlighted = options.highlighted;
    let colors = *theme.colors();
    under_press(
        body.into(),
        options,
        on_press,
        move |status| {
            let overlay = match status {
                _ if highlighted => Some(colors.hover_overlay),
                button::Status::Hovered => Some(colors.hover_overlay),
                button::Status::Pressed => Some(colors.pressed_overlay),
                _ => None,
            };
            let lift = |c: Color| overlay.map_or(c, |o| composite(o, c));
            let lifted = Tint {
                start: lift(tint.start),
                end: lift(tint.end),
                ..tint
            };
            button::Style {
                background: Some(Background::Gradient(lifted.gradient(iced::Radians::PI))),
                border: Border {
                    radius: radius.into(),
                    ..Border::default()
                },
                ..button::Style::default()
            }
        },
        radius,
        theme,
    )
}

/// `options.backdrop`, or the window's neutral tint.
fn backdrop(options: &AppCardOptions, theme: &HyprnuxTheme) -> Tint {
    options
        .backdrop
        .unwrap_or_else(|| crate::tint::neutral(theme))
}

/// A card's icon and its title and summary inks: as given, or, dimmed, the
/// icon veiled and both inks `text_disabled`.
fn dimmable<'a, Message: 'a>(
    icon: Element<'a, Message>,
    dimmed: bool,
    (title, summary): (Color, Color),
    theme: &HyprnuxTheme,
) -> (Element<'a, Message>, Color, Color) {
    if dimmed {
        let disabled = theme.colors().text_disabled;
        (veiled(icon, theme), disabled, disabled)
    } else {
        (icon, title, summary)
    }
}

/// An icon plate in `tint`'s gradient, top to bottom.
fn plate_style(tint: Tint, radius: f32) -> impl Fn(&iced::Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Gradient(tint.gradient(iced::Radians::PI))),
        border: Border {
            radius: radius.into(),
            ..Border::default()
        },
        ..Default::default()
    }
}

/// `body` over the card's press area: one Tab stop sending `on_press`
/// (none when dimmed), drawn in `style`, under everything the body holds.
/// Shared with `category_card`.
pub(crate) fn under_press<'a, Message: Clone + 'a>(
    body: Element<'a, Message>,
    options: AppCardOptions,
    on_press: Message,
    style: impl Fn(button::Status) -> button::Style + 'a,
    radius: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let press = button(Space::new().width(Length::Fill).height(Length::Fill))
        .padding(0)
        .style(move |_theme, status| style(status));
    let press: Element<'a, Message> = if options.dimmed {
        press.into()
    } else {
        let mut focus =
            Focusable::new(press.on_press(on_press.clone()), radius, theme).on_activate(on_press);
        if let Some(id) = options.id {
            focus = focus.id(id);
        }
        focus.into()
    };
    Stack::new().push(body).push_under(press).into()
}

/// A placeholder of exactly an [`app_card`]'s size in `layout` (with a
/// summary), its icon, lines and badges as skeleton shapes at `phase`
/// (`primitives::skeleton_phase`).
pub fn app_card_skeleton<'a, Message: 'a>(
    layout: CardLayout,
    phase: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    skeleton(layout, false, phase, theme)
}

/// [`app_card_skeleton`] for a grid whose cards have a caption: one
/// caption line more, so nothing jumps when the data arrives.
pub fn app_card_skeleton_captioned<'a, Message: 'a>(
    layout: CardLayout,
    phase: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    skeleton(layout, true, phase, theme)
}

fn skeleton<'a, Message: 'a>(
    layout: CardLayout,
    captioned: bool,
    phase: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let shape = |share: u16, slot: Slot| -> Element<'a, Message> {
        let line = skeleton_line(Length::FillPortion(share), slot.size(theme), phase, theme);
        container(row![
            line,
            Space::new().width(Length::FillPortion(10 - share))
        ])
        .height(Length::Fixed(slot.height(theme)))
        .align_y(iced::Alignment::Center)
        .into()
    };
    let icon = |side: f32| {
        skeleton_block(
            Length::Fixed(side),
            Length::Fixed(side),
            app_icon_radius(side),
            phase,
            theme,
        )
    };
    let badge = || {
        skeleton_block(
            Length::Fixed(theme.sizing().badge_height * 2.5),
            Length::Fixed(theme.sizing().badge_height),
            theme.sizing().badge_height / 2.0,
            phase,
            theme,
        )
    };
    let gap = theme.spacing().xxs;
    let caption = || captioned.then(|| shape(5, Slot::Caption));
    let body: Element<'a, Message> = match layout {
        CardLayout::Tile => column![
            icon(theme.sizing().app_card_tile_icon),
            Space::new().height(theme.spacing().xs),
            shape(7, Slot::Title),
        ]
        .extend(caption())
        .push(shape(9, Slot::Summary))
        .push(row![badge(), badge()].spacing(gap))
        .spacing(gap)
        .into(),
        CardLayout::Row => row![
            icon(theme.sizing().app_card_row_icon),
            column![shape(4, Slot::Title)]
                .extend(caption())
                .push(
                    container(shape(7, Slot::Summary))
                        .height(Length::Fixed(row_second_line(theme)))
                        .align_y(iced::Alignment::Center),
                )
                .spacing(gap)
                .width(Length::Fill),
        ]
        .spacing(theme.spacing().sm)
        .align_y(iced::Alignment::Center)
        .into(),
    };
    let rest = Surface::of(theme, false).rest;
    let radius = theme.radii_for(SurfaceLevel::Regular);
    container(body)
        .padding(card_padding(theme))
        .width(Length::Fill)
        .style(move |_theme: &iced::Theme| container::Style {
            background: Some(Background::Color(rest)),
            border: Border {
                radius: radius.into(),
                ..Border::default()
            },
            ..Default::default()
        })
        .into()
}

fn card_padding(theme: &HyprnuxTheme) -> f32 {
    theme.spacing().sm
}

/// A row card's second line holds the summary and the badges: the taller
/// of the two.
fn row_second_line(theme: &HyprnuxTheme) -> f32 {
    Slot::Summary.height(theme).max(theme.sizing().badge_height)
}

/// The text slots, each one line tall at a fixed height. Shared with
/// `category_card`.
#[derive(Clone, Copy)]
pub(crate) enum Slot {
    Title,
    /// The line under the title (the package).
    Caption,
    Summary,
    /// A feature card's title, a size up.
    Heading,
    /// A line of body text in the text font (a category card's description).
    Body,
}

impl Slot {
    pub(crate) fn size(self, theme: &HyprnuxTheme) -> f32 {
        match self {
            Slot::Title | Slot::Body => theme.typography().body,
            Slot::Caption | Slot::Summary => theme.typography().caption,
            Slot::Heading => theme.typography().heading_small,
        }
    }

    fn font(self, theme: &HyprnuxTheme) -> Font {
        match self {
            Slot::Title => theme.font_at_weight(FontRole::Text, theme.typography().weights.medium),
            Slot::Caption => theme.fonts().small,
            Slot::Summary | Slot::Body => theme.fonts().text,
            Slot::Heading => {
                theme.font_at_weight(FontRole::Text, theme.typography().weights.semibold)
            }
        }
    }

    pub(crate) fn height(self, theme: &HyprnuxTheme) -> f32 {
        (self.size(theme) * LINE).ceil()
    }
}

/// The text slots' line height.
const LINE: f32 = 1.3;

/// `content` on one line in `slot`'s size and font, cut with "…" to the
/// width it is given, the cut kept across frames (`internal::one_line`).
pub(crate) fn one_line<'a, Message: 'a>(
    content: String,
    slot: Slot,
    ink: Color,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    crate::internal::one_line::one_line(
        content,
        slot.size(theme),
        slot.font(theme),
        LINE,
        ink,
        slot.height(theme),
    )
}

/// The caption line: one line at the caption size, cut in the middle (a
/// package's start and end tell it apart), the whole text on hover when
/// cut.
fn caption_line<'a, Message: 'a>(
    caption: String,
    ink: Color,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let line = crate::primitives::text_ellipsis(caption, theme)
        .size(Slot::Caption.size(theme))
        .font(Slot::Caption.font(theme))
        .color(ink)
        .cut(crate::primitives::Cut::Middle)
        .tooltip_when_cut();
    container(line)
        .height(Length::Fixed(Slot::Caption.height(theme)))
        .into()
}

/// A dimmed card's icon: the window's tint over it at half strength.
fn veiled<'a, Message: 'a>(
    icon: Element<'a, Message>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let veil = Color {
        a: crate::tokens::app_card::DIMMED_VEIL,
        ..theme.opaque_base()
    };
    Stack::new()
        .push(icon)
        .push(
            container(Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_theme: &iced::Theme| container::Style {
                    background: Some(Background::Color(veil)),
                    ..Default::default()
                }),
        )
        .into()
}

/// The card's fill at rest, hovered and pressed: the `Regular` surface with
/// a quiet hover.
#[derive(Clone, Copy)]
pub(crate) struct Surface {
    rest: Color,
    hover: Color,
    pressed: Color,
    highlighted: bool,
}

impl Surface {
    pub(crate) fn of(theme: &HyprnuxTheme, highlighted: bool) -> Self {
        let fill = theme.surface_fill(SurfaceLevel::Regular);
        let colors = theme.colors();
        Self {
            rest: fill,
            hover: composite(colors.hover_overlay, fill),
            pressed: composite(colors.pressed_overlay, fill),
            highlighted,
        }
    }

    pub(crate) fn style(self, status: button::Status, radius: f32) -> button::Style {
        let fill = match status {
            _ if self.highlighted => self.hover,
            button::Status::Hovered => self.hover,
            button::Status::Pressed => self.pressed,
            _ => self.rest,
        };
        button::Style {
            background: Some(Background::Color(fill)),
            border: Border {
                radius: radius.into(),
                ..Border::default()
            },
            ..button::Style::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{
        install_button, source_badge, InstallButtonOptions, InstallButtonSize, InstallState,
    };
    use crate::internal::test_support::{renderer, Stops};
    use iced::advanced::layout::{self, Layout};
    use iced::advanced::widget::Tree;
    use iced::Size;

    fn card(
        layout: CardLayout,
        dimmed: bool,
        trailing_tab_stop: bool,
        theme: &HyprnuxTheme,
    ) -> Element<'static, ()> {
        card_with(layout, dimmed, trailing_tab_stop, None, theme)
    }

    fn card_with(
        layout: CardLayout,
        dimmed: bool,
        trailing_tab_stop: bool,
        caption: Option<&str>,
        theme: &HyprnuxTheme,
    ) -> Element<'static, ()> {
        let icon = match layout {
            CardLayout::Tile => theme.sizing().app_card_tile_icon,
            CardLayout::Row => theme.sizing().app_card_row_icon,
        };
        let pill = InstallButtonOptions {
            size: InstallButtonSize::Compact,
            tab_stop: trailing_tab_stop,
            ..Default::default()
        };
        app_card(
            AppCardContent {
                icon: Space::new().width(icon).height(icon).into(),
                title: "Firefox".into(),
                caption: caption.map(str::to_string),
                summary: Some("A fast, private web browser from Mozilla".into()),
                badges: vec![source_badge("Flathub", None, theme)],
                trailing: Some(install_button(
                    "Install",
                    InstallState::Idle,
                    pill,
                    (),
                    theme,
                )),
            },
            AppCardOptions {
                layout,
                dimmed,
                ..Default::default()
            },
            (),
            theme,
        )
    }

    fn laid_out(element: &mut Element<'_, ()>, tree: &mut Tree, width: f32) -> layout::Node {
        crate::fonts::load_vendored_for_tests();
        element.as_widget_mut().layout(
            tree,
            &renderer(),
            &layout::Limits::new(Size::ZERO, Size::new(width, 1000.0)),
        )
    }

    /// Nothing jumps when the data arrives, with a caption or without.
    #[test]
    fn the_skeleton_has_the_card_size() {
        let theme = HyprnuxTheme::new(true);
        for (layout, width) in [
            (CardLayout::Tile, theme.sizing().app_card_tile_width),
            (CardLayout::Row, 600.0),
        ] {
            for caption in [None, Some("gnome-agenda")] {
                let mut real = card_with(layout, false, false, caption, &theme);
                let mut tree = Tree::new(&real);
                let real = laid_out(&mut real, &mut tree, width).size();
                let mut placeholder = if caption.is_some() {
                    app_card_skeleton_captioned::<()>(layout, 0.3, &theme)
                } else {
                    app_card_skeleton::<()>(layout, 0.3, &theme)
                };
                let mut tree = Tree::new(&placeholder);
                let placeholder = laid_out(&mut placeholder, &mut tree, width).size();
                assert_eq!(placeholder, real, "{layout:?}, caption {caption:?}");
            }
        }
    }

    /// A caption adds exactly one caption line under the title; none
    /// leaves the card as it was.
    #[test]
    fn a_caption_adds_one_line() {
        let theme = HyprnuxTheme::new(true);
        let line = Slot::Caption.height(&theme) + theme.spacing().xxs;
        for (layout, width) in [
            (CardLayout::Tile, theme.sizing().app_card_tile_width),
            (CardLayout::Row, 600.0),
        ] {
            let height = |caption| {
                let mut element = card_with(layout, false, false, caption, &theme);
                let mut tree = Tree::new(&element);
                laid_out(&mut element, &mut tree, width).size().height
            };
            assert_eq!(
                height(Some("gnome-agenda")),
                height(None) + line,
                "{layout:?}"
            );
            assert_eq!(height(Some("")), height(Some("gnome-agenda")), "{layout:?}");
        }
    }

    fn tab_stops(mut element: Element<'_, ()>) -> usize {
        let mut tree = Tree::new(&element);
        let node = laid_out(&mut element, &mut tree, 600.0);
        let mut stops = Stops(0);
        element
            .as_widget_mut()
            .operate(&mut tree, Layout::new(&node), &renderer(), &mut stops);
        stops.0
    }

    /// What one frame's layout of a 500-card grid costs, as iced does it
    /// while a spinner runs: the view rebuilt, the tree diffed, every card
    /// laid out. `cargo test --release -- --ignored --nocapture
    /// five_hundred_cards`.
    #[test]
    #[ignore = "measurement"]
    fn five_hundred_cards_layout_cost() {
        let theme = HyprnuxTheme::new(true);
        let grid = |theme: &HyprnuxTheme| -> Element<'static, ()> {
            iced::widget::Column::with_children(
                (0..500).map(|_| card(CardLayout::Row, false, true, theme)),
            )
            .into()
        };
        let mut element = grid(&theme);
        let mut tree = Tree::new(&element);
        laid_out(&mut element, &mut tree, 900.0);
        let passes = 20;
        let start = std::time::Instant::now();
        for _ in 0..passes {
            let mut element = grid(&theme);
            tree.diff(&element);
            laid_out(&mut element, &mut tree, 900.0);
        }
        let per_pass = start.elapsed() / passes;
        eprintln!("500 row cards: {per_pass:?} per frame (build + diff + layout)");
    }

    #[test]
    fn a_tile_is_one_tab_stop_and_a_row_two() {
        let theme = HyprnuxTheme::new(true);
        assert_eq!(tab_stops(card(CardLayout::Tile, false, false, &theme)), 1);
        assert_eq!(tab_stops(card(CardLayout::Row, false, true, &theme)), 2);
        assert_eq!(
            tab_stops(card(CardLayout::Row, true, true, &theme)),
            1,
            "the dimmed card itself is no stop; its trailing control is the caller's"
        );
    }

    /// A feature or poster card with a 64 px icon and an install pill that
    /// is no Tab stop of its own.
    fn shaped(poster: bool, backdrop: Option<Tint>, theme: &HyprnuxTheme) -> Element<'static, ()> {
        let pill = InstallButtonOptions {
            size: InstallButtonSize::Compact,
            tab_stop: false,
            ..Default::default()
        };
        let content = AppCardContent {
            icon: Space::new().width(64.0).height(64.0).into(),
            title: "Kdenlive".into(),
            caption: None,
            summary: Some("Multi-track video editing".into()),
            badges: vec![source_badge("Arch", None, theme)],
            trailing: Some(install_button(
                "Install",
                InstallState::Idle,
                pill,
                (),
                theme,
            )),
        };
        let options = AppCardOptions {
            backdrop,
            ..Default::default()
        };
        if poster {
            app_card_poster(content, options, (), theme)
        } else {
            // font-scan-allow: a test's stand-in meta line, never drawn.
            let meta = vec![iced::widget::text("GPL 2+").into()];
            app_card_feature(content, meta, options, (), theme)
        }
    }

    #[test]
    fn a_feature_or_poster_card_is_one_tab_stop() {
        let theme = HyprnuxTheme::new(true);
        assert_eq!(tab_stops(shaped(false, None, &theme)), 1);
        assert_eq!(tab_stops(shaped(true, None, &theme)), 1);
    }

    /// A feature card is as tall as its plate and padding, whatever its
    /// summary's length; a poster as its token.
    #[test]
    fn the_new_forms_have_fixed_heights() {
        use crate::tokens::app_card::{FEATURE_PLATE, POSTER_HEIGHT};
        let theme = HyprnuxTheme::new(true);
        let mut feature = shaped(false, None, &theme);
        let mut tree = Tree::new(&feature);
        let height = laid_out(&mut feature, &mut tree, 420.0).size().height;
        assert_eq!(height, FEATURE_PLATE + 2.0 * card_padding(&theme));
        // At twice the text size the column outgrows the plate: the card
        // takes the column's height, still the same for every card.
        let mut large = HyprnuxTheme::new(true);
        large.set_fonts(&crate::appearance::FontPrefs {
            scale: 2.0,
            ..crate::appearance::FontPrefs::default()
        });
        let mut tall = shaped(false, None, &large);
        let mut tree = Tree::new(&tall);
        let height = laid_out(&mut tall, &mut tree, 420.0).size().height;
        assert!(
            height > FEATURE_PLATE + 2.0 * card_padding(&large),
            "{height}"
        );
        let mut other = shaped(false, None, &large);
        let mut tree = Tree::new(&other);
        assert_eq!(laid_out(&mut other, &mut tree, 420.0).size().height, height);
        let mut poster = shaped(true, None, &theme);
        let mut tree = Tree::new(&poster);
        assert_eq!(
            laid_out(&mut poster, &mut tree, 200.0).size().height,
            POSTER_HEIGHT
        );
    }

    /// A poster's text reads on its band, with the icon's tint and with the
    /// neutral one, in both modes.
    #[test]
    fn a_poster_reads_on_its_band() {
        use crate::contrast::contrast_ratio;
        for dark in [true, false] {
            let mut theme = HyprnuxTheme::new(true);
            theme.set_dark(dark);
            let red: Vec<u8> = (0..64).flat_map(|_| [210, 40, 40, 255]).collect();
            let tints = [None, Some(crate::tint::tint_from_rgba(&red, 8, 8, &theme))];
            for tint in tints {
                let options = AppCardOptions {
                    backdrop: tint,
                    ..Default::default()
                };
                let shown = backdrop(&options, &theme);
                let ratio = contrast_ratio(shown.ink, shown.end);
                assert!(ratio >= crate::tint::INK_CONTRAST, "{ratio} (dark {dark})");
            }
        }
    }
}
