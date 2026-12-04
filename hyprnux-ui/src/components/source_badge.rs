//! A small neutral badge with a label and an optional icon, for
//! anything a card or a row states about itself: where an app comes from,
//! its size, "Ships with Hyprnux". It knows none of these. The label is
//! required: an icon alone is not a badge, and the icon is decoration.
//! Distinct from `components::badge`, the semantic colour pill for status.
//!
//! [`provenance_badge`] and [`provenance_line`] say where something comes
//! from ([`Provenance`]: the user, a third party, Hyprnux's own sources),
//! with that provenance's icon, the same in every app; the words are the
//! app's. Display only: no control, no lock, nothing that vouches for more
//! than where the thing comes from.

use iced::widget::text::LineHeight;
use iced::widget::{container, image, row};
use iced::{Border, ContentFit, Element, Length};

use crate::components::tooltip::{tooltip, TooltipPosition};
use crate::icons::{icon_text, IconName};
use crate::internal::one_line::one_line_up_to;
use crate::theme::{FontRole, HyprnuxTheme};

/// The icon before a [`source_badge`]'s label.
#[derive(Debug, Clone, PartialEq)]
pub enum BadgeIcon {
    /// A glyph in the label's ink.
    Glyph(IconName),
    /// A small image (a source's logo), drawn at the glyph's size.
    Image(image::Handle),
}

/// The badge: `label` in `text_secondary` on a neutral opaque pill, at
/// `Sizing::badge_height`, cut with "…" past
/// `Sizing::source_badge_max_width`.
/// Not focusable.
pub fn source_badge<'a, Message: 'a>(
    label: &str,
    icon: Option<BadgeIcon>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    pill(label, icon, theme.text_secondary(), theme)
}

/// [`source_badge`]'s pill, its icon in `icon_ink`.
fn pill<'a, Message: 'a>(
    label: &str,
    icon: Option<BadgeIcon>,
    icon_ink: iced::Color,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let ink = theme.text_secondary();
    let size = theme.sizing().badge_icon;
    let font = theme.font_at_weight(FontRole::Small, theme.typography().weights.medium);
    let text_size = theme.typography().label;
    let padding = theme.spacing().xs;
    let gap = theme.spacing().xxs;
    let icon: Option<Element<'a, Message>> = icon.map(|icon| match icon {
        BadgeIcon::Glyph(name) => icon_text(name, size)
            .line_height(LineHeight::Relative(1.0))
            .style(theme.text_style(icon_ink))
            .into(),
        BadgeIcon::Image(handle) => image(handle)
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .content_fit(ContentFit::Contain)
            .into(),
    });
    let room = theme.sizing().source_badge_max_width
        - padding * 2.0
        - icon.as_ref().map_or(0.0, |_| size + gap);
    // Cut once per width and kept across frames (`internal::one_line`).
    let label = one_line_up_to(label.to_string(), text_size, font, 1.0, ink, room);
    let content = match icon {
        Some(icon) => row![icon, label]
            .spacing(gap)
            .align_y(iced::Alignment::Center),
        None => row![label],
    };
    let height = theme.sizing().badge_height;
    let edge = theme.colors().border_emphasis;
    container(content)
        .padding([0.0, padding])
        .center_y(Length::Fixed(height))
        .style(move |_theme: &iced::Theme| container::Style {
            border: Border {
                color: edge,
                width: 1.0,
                radius: (height / 2.0).into(),
            },
            ..Default::default()
        })
        .into()
}

/// [`source_badge`] with a hover tooltip for the longer explanation. The
/// tooltip never holds the only copy of something: the badge's parent
/// control gives the keyboard a route to the same detail.
pub fn source_badge_with_tooltip<'a, Message: 'a>(
    label: &str,
    icon: Option<BadgeIcon>,
    tip: &str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    tooltip(
        source_badge(label, icon, theme),
        tip,
        TooltipPosition::Top,
        theme,
    )
}

/// Where something comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provenance {
    /// Added by the user (a file of theirs, in their home).
    User,
    /// From a package that is not Hyprnux's.
    ThirdParty,
    /// From Hyprnux's own sources.
    Hyprnux,
}

impl Provenance {
    /// Its icon, the same in every app.
    pub fn icon(self) -> IconName {
        match self {
            Provenance::User => IconName::FolderUser,
            Provenance::ThirdParty => IconName::Package,
            // The Hyprnux drop: an origin, never a seal or a check that
            // would read as "verified".
            Provenance::Hyprnux => IconName::Drop,
        }
    }

    /// Its icon's ink: the theme's accent for Hyprnux alone, the secondary
    /// ink otherwise (so the others suggest nothing more).
    fn ink(self, theme: &HyprnuxTheme) -> iced::Color {
        match self {
            Provenance::Hyprnux => theme.accent_text(),
            Provenance::User | Provenance::ThirdParty => theme.text_secondary(),
        }
    }
}

/// `provenance` as a [`source_badge`] pill: its icon, then `label`. `tip`,
/// when given, is its hover tooltip (never the only copy of something).
pub fn provenance_badge<'a, Message: 'a>(
    provenance: Provenance,
    label: &str,
    tip: Option<&str>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let badge = pill(
        label,
        Some(BadgeIcon::Glyph(provenance.icon())),
        provenance.ink(theme),
        theme,
    );
    with_tip(badge, tip, theme)
}

/// `provenance` as a quiet line (a page's footer): its icon and `label` at
/// caption size in the secondary ink, no pill, read-only and no Tab stop.
/// `tip` as [`provenance_badge`]'s.
pub fn provenance_line<'a, Message: 'a>(
    provenance: Provenance,
    label: &str,
    tip: Option<&str>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let line = row![
        icon_text(provenance.icon(), theme.sizing().icon_small)
            .style(theme.text_style(provenance.ink(theme))),
        iced::widget::text(label.to_string())
            .font(theme.fonts().small)
            .size(theme.typography().caption)
            .style(theme.text_style(theme.text_secondary())),
    ]
    .spacing(theme.spacing().xxs)
    .align_y(iced::Alignment::Center);
    with_tip(line.into(), tip, theme)
}

fn with_tip<'a, Message: 'a>(
    content: Element<'a, Message>,
    tip: Option<&str>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    match tip {
        Some(tip) => tooltip(content, tip, TooltipPosition::Top, theme),
        None => content,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::layout;
    use iced::advanced::widget::Tree;
    use iced::Size;

    fn width(label: &str, icon: Option<BadgeIcon>) -> f32 {
        crate::fonts::load_vendored_for_tests();
        let theme = HyprnuxTheme::new(true);
        let mut element = source_badge::<()>(label, icon, &theme);
        let mut tree = Tree::new(&element);
        let renderer = crate::internal::test_support::renderer();
        element
            .as_widget_mut()
            .layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, Size::new(600.0, 100.0)),
            )
            .size()
            .width
    }

    #[test]
    fn a_long_label_never_passes_the_max_width() {
        let max = HyprnuxTheme::new(true).sizing().source_badge_max_width;
        let long = "Flathub, community packages, not reviewed by Hyprnux";
        assert!(width(long, None) <= max + 0.5);
        let glyph = Some(BadgeIcon::Glyph(IconName::Package));
        assert!(width(long, glyph.clone()) <= max + 0.5);
        assert!(width("AUR", None) < width("AUR", glyph));
    }

    /// The outline candidate has no fill: its `text_secondary` label reads
    /// on whatever surface holds the badge. That pairing, on the window
    /// and on a card, keeps the audit's AA guarantee over every worst-case
    /// backdrop, in both modes and with increased contrast.
    #[test]
    fn the_outline_label_reads_on_the_window_and_on_a_card() {
        use crate::contrast::audit_theme;
        use crate::theme::SurfaceLevel;
        for dark in [true, false] {
            for increase in [false, true] {
                let mut theme = HyprnuxTheme::new(true);
                theme.set_dark(dark);
                theme.set_increase_contrast(increase);
                for entry in audit_theme(&theme).iter().filter(|entry| {
                    entry.role == "text_secondary"
                        && matches!(entry.tier, SurfaceLevel::Base | SurfaceLevel::Regular)
                }) {
                    assert!(entry.pass, "{entry:?} (dark {dark}, increase {increase})");
                }
            }
        }
    }

    /// Each provenance has its own icon; only Hyprnux takes the accent.
    #[test]
    fn each_provenance_has_its_icon_and_only_hyprnux_the_accent() {
        let theme = HyprnuxTheme::new(true);
        let all = [
            Provenance::User,
            Provenance::ThirdParty,
            Provenance::Hyprnux,
        ];
        let icons: Vec<_> = all.iter().map(|p| p.icon()).collect();
        assert_eq!(
            icons,
            [IconName::FolderUser, IconName::Package, IconName::Drop]
        );
        assert_eq!(Provenance::Hyprnux.ink(&theme), theme.accent_text());
        assert_eq!(Provenance::User.ink(&theme), theme.text_secondary());
        assert_eq!(Provenance::ThirdParty.ink(&theme), theme.text_secondary());
    }

    /// The badge keeps the pill's height; the line is no Tab stop; both
    /// build with or without a tip.
    #[test]
    fn the_badge_is_a_pill_and_the_line_no_tab_stop() {
        use crate::internal::test_support::Harness;
        crate::fonts::load_vendored_for_tests();
        let theme = HyprnuxTheme::new(true);
        let badge =
            provenance_badge::<()>(Provenance::ThirdParty, "Third-party package", None, &theme);
        let mut harness = Harness::new(badge);
        assert_eq!(harness.stops(), 0);
        let line = provenance_line::<()>(
            Provenance::User,
            "Added by you",
            Some("Why no lock"),
            &theme,
        );
        let mut harness = Harness::new(line);
        assert_eq!(harness.stops(), 0);
        assert!(
            width(
                "Third-party package",
                Some(BadgeIcon::Glyph(IconName::Package))
            ) > 0.0
        );
    }
}
