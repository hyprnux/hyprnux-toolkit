use iced::widget::{column, row};
use iced::Element;

use hyprnux_ui::appearance::SecondaryButtonStyle;
use hyprnux_ui::components;
use hyprnux_ui::icons::IconName;
use hyprnux_ui::primitives;
use hyprnux_ui::theme::{ButtonSize, ButtonVariant, HyprnuxTheme};

use crate::Message;

/// The id of the `button_with_icon_with_id` demo, which "Focus it" focuses.
pub const ID_BUTTON: &str = "showcase-button-with-id";

/// The Buttons page. `secondary` is the secondary-button style as chosen
/// (the selector above the variants shows it; the theme draws it).
pub fn view<'a>(theme: &HyprnuxTheme, secondary: SecondaryButtonStyle) -> Element<'a, Message> {
    column![
        variants_section(theme, secondary),
        sizes_section(theme),
        states_section(theme),
        with_icon_section(theme),
        with_icon_id_section(theme),
        icon_only_section(theme),
        icon_badge_section(theme),
        link_section(theme),
    ]
    .spacing(theme.spacing().lg)
    .into()
}

fn variants_section<'a>(
    theme: &HyprnuxTheme,
    secondary: SecondaryButtonStyle,
) -> Element<'a, Message> {
    let styles = [
        ("Flat", SecondaryButtonStyle::Flat),
        ("Raised", SecondaryButtonStyle::Raised),
        ("Glass", SecondaryButtonStyle::Glass),
    ];
    let selector = primitives::segmented_control(
        styles
            .into_iter()
            .map(|(label, style)| {
                (
                    None,
                    label,
                    style == secondary,
                    Message::SecondaryButtonStyle(style),
                )
            })
            .collect(),
        theme,
    );

    components::section(
        "Button Variants",
        column![
            row![
                primitives::button("Primary", ButtonVariant::Primary, Message::Noop, theme),
                primitives::button("Secondary", ButtonVariant::Secondary, Message::Noop, theme),
                primitives::button("Ghost", ButtonVariant::Ghost, Message::Noop, theme),
                primitives::button("Danger", ButtonVariant::Danger, Message::Noop, theme),
            ]
            .spacing(theme.spacing().sm)
            .align_y(iced::Alignment::Center),
            primitives::caption("ButtonVariant: Primary | Secondary | Ghost | Danger", theme),
            selector,
            primitives::caption(
                "Secondary style (secondaryButtonStyle, --secondary-button): flat, raised \
                 pill, or a pill of the compositor's glass (raised where that glass isn't \
                 available).",
                theme
            ),
            primitives::caption(
                "Keyboard: Tab/Shift+Tab moves focus between buttons, Enter/Space activates \
                 the focused one — a ring shows only when focus was reached with the \
                 keyboard, not a mouse click.",
                theme
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn sizes_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Sizes",
        column![
            row![
                primitives::button_sized(
                    "Regular",
                    ButtonVariant::Primary,
                    ButtonSize::Regular,
                    Message::Noop,
                    theme
                ),
                primitives::button_sized(
                    "Small",
                    ButtonVariant::Primary,
                    ButtonSize::Small,
                    Message::Noop,
                    theme
                ),
                primitives::icon_button(IconName::Gear, Message::Noop, theme),
                primitives::icon_button_small(IconName::Gear, Message::Noop, theme),
            ]
            .spacing(theme.spacing().sm)
            .align_y(iced::Alignment::Center),
            primitives::caption(
                "ButtonSize::Regular (control_height) vs Small (24px dense rows)",
                theme
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn states_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "States",
        column![
            row![
                primitives::button_disabled("Primary", ButtonVariant::Primary, theme),
                primitives::button_disabled("Secondary", ButtonVariant::Secondary, theme),
                primitives::button_disabled("Ghost", ButtonVariant::Ghost, theme),
                primitives::button_disabled("Danger", ButtonVariant::Danger, theme),
                primitives::icon_button_disabled(IconName::Trash, theme),
            ]
            .spacing(theme.spacing().sm)
            .align_y(iced::Alignment::Center),
            row![
                primitives::button_disabled_with_reason(
                    "Install",
                    ButtonVariant::Primary,
                    "This build can't install apps.",
                    theme,
                ),
                primitives::button_disabled_with_reason(
                    "Cancel",
                    ButtonVariant::Secondary,
                    "Too late to cancel: finishing up.",
                    theme,
                ),
            ]
            .spacing(theme.spacing().lg),
            primitives::caption(
                "button_disabled_with_reason(label, variant, reason, theme) — the reason on a line under the button and as its tooltip.",
                theme
            ),
            primitives::caption(
                "Status::Disabled — button_disabled(label, variant, theme) / icon_button_disabled(icon, theme). Idle/hover/pressed only differ live (can't be captured statically); disabled buttons are skipped by Tab, and the keyboard focus ring comes from components::focus (--focus-index N shows it without input).",
                theme
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn with_icon_id_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Button with Icon and Id",
        column![
            row![
                primitives::button_with_icon_with_id(
                    IconName::Gear,
                    "Settings",
                    primitives::ButtonVariant::Secondary,
                    Message::Noop,
                    ID_BUTTON,
                    theme
                ),
                primitives::button(
                    "Focus it",
                    primitives::ButtonVariant::Ghost,
                    Message::FocusIdButton,
                    theme
                ),
            ]
            .spacing(theme.spacing().sm),
            primitives::caption(
                "button_with_icon_with_id(icon, label, variant, on_press, id, theme) — iced::widget::operation::focus(id) gives it the focus back; it never takes focus by itself.",
                theme
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn with_icon_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Button with Icon",
        column![
            row![
                primitives::button_with_icon(
                    IconName::Plus,
                    "Add Item",
                    primitives::ButtonVariant::Primary,
                    Message::Noop,
                    theme
                ),
                primitives::button_with_icon(
                    IconName::Download,
                    "Download",
                    primitives::ButtonVariant::Secondary,
                    Message::Noop,
                    theme
                ),
                primitives::button_with_icon(
                    IconName::Trash,
                    "Delete",
                    primitives::ButtonVariant::Danger,
                    Message::Noop,
                    theme
                ),
                primitives::button_with_icon(
                    IconName::ArrowsClockwise,
                    "Refresh",
                    primitives::ButtonVariant::Ghost,
                    Message::Noop,
                    theme
                ),
            ]
            .spacing(theme.spacing().sm),
            primitives::caption(
                "button_with_icon(icon, label, variant, on_press, theme)",
                theme
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn icon_only_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Icon Buttons",
        column![
            row![
                primitives::icon_button(IconName::Plus, Message::Noop, theme),
                primitives::icon_button(IconName::Minus, Message::Noop, theme),
                primitives::icon_button(IconName::PencilSimple, Message::Noop, theme),
                primitives::icon_button(IconName::Trash, Message::Noop, theme),
                primitives::icon_button(IconName::Copy, Message::Noop, theme),
                primitives::icon_button(IconName::MagnifyingGlass, Message::Noop, theme),
                primitives::icon_button(IconName::Gear, Message::Noop, theme),
            ]
            .spacing(theme.spacing().xs),
            primitives::caption(
                "icon_button(icon, on_press, theme) — Ghost variant, square control_height",
                theme
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// Every `IconBadge` on a toolbar icon button. The badge sits over
/// the icon's corner without changing the button's size, so the row stays
/// put as badges come and go. The dot has no text, so it has a tooltip.
fn icon_badge_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    use hyprnux_ui::primitives::IconBadge;
    use hyprnux_ui::tokens::SemanticColor;
    let badged =
        |icon, badge| primitives::icon_button_with_badge(icon, badge, Message::Noop, theme);
    let badges = column![
        row![
            badged(IconName::DownloadSimple, IconBadge::None),
            components::tooltip(
                badged(IconName::Bell, IconBadge::Dot),
                "Something new",
                components::TooltipPosition::Bottom,
                theme,
            ),
            badged(IconName::DownloadSimple, IconBadge::Count(3)),
            badged(IconName::DownloadSimple, IconBadge::Count(120)),
            badged(
                IconName::DownloadSimple,
                IconBadge::Glyph(IconName::Warning, SemanticColor::Warning)
            ),
            badged(
                IconName::DownloadSimple,
                IconBadge::Glyph(IconName::Check, SemanticColor::Success)
            ),
            badged(
                IconName::DownloadSimple,
                IconBadge::Glyph(IconName::Lock, SemanticColor::Info)
            ),
        ]
        .spacing(theme.spacing().xs),
        primitives::caption(
            "icon_button_with_badge(icon, IconBadge::{None, Dot, Count(n), Glyph(icon, meaning)}, on_press, theme) — a dot, a count (99+ past 99) or a status glyph on the icon's corner; same size as icon_button; _id sibling for focus return",
            theme
        ),
    ]
    .spacing(theme.spacing().md);
    components::section("Icon Button Badges", badges, theme)
}

fn link_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Link Buttons",
        column![
            row![
                primitives::link_button("Learn more", Message::Noop, theme),
                primitives::link_button("View documentation", Message::Noop, theme),
                primitives::link_button("See all", Message::Noop, theme),
                primitives::link_button_disabled("Reset", theme),
            ]
            .spacing(theme.spacing().md),
            primitives::caption(
                "link_button(label, on_press, theme) — text-only, accent color; \
                 link_button_disabled(label, theme) — dimmed, not a Tab stop",
                theme
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}
