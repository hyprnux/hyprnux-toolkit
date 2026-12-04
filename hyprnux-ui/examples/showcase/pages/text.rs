use iced::widget::{column, container, row, text};
use iced::{Element, Length};

use hyprnux_ui::components;
use hyprnux_ui::icons::IconName;
use hyprnux_ui::primitives;
use hyprnux_ui::theme::{
    Elevation, FontRole, HeadingLevel, HyprnuxTheme, LabelWeight, SurfaceLevel,
};
use hyprnux_ui::tokens::colors::SemanticColor;

use super::variant_styles::label_weight_for_variant;
use crate::Message;

pub fn view<'a>(
    code_block: &'a components::CodeBlock,
    theme: &HyprnuxTheme,
    variant: u8,
) -> Element<'a, Message> {
    column![
        setting_text_section(theme),
        label_weight_section(theme, variant),
        headings_section(theme),
        body_section(theme),
        ellipsis_section(theme),
        share_row_section(theme),
        utility_section(theme),
        code_block_section(code_block, theme),
        colored_section(theme),
        backplate_section(theme),
    ]
    .spacing(theme.spacing().lg)
    .into()
}

/// A setting's label and description: the label dominates, the
/// description is clearly quieter, and "more info" is an `info_tooltip`
/// after the label instead of permanent text. First on this page so its
/// first "i" is `--focus-index 28` (the sidebar's 28 stops come first):
/// Tab focus opens a tip, the way a bench captures it.
fn setting_text_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let gap = theme.setting_description_gap();
    let labelled =
        |label: &str, tip: &str, description: &str, inactive: bool| -> Element<'a, Message> {
            let (label, description) = if inactive {
                (
                    primitives::setting_label_disabled(label, theme),
                    primitives::setting_description_disabled(description, theme),
                )
            } else {
                (
                    primitives::setting_label(label, theme),
                    primitives::setting_description(description, theme),
                )
            };
            column![
                row![label, components::info_tooltip(tip, theme)]
                    .spacing(theme.spacing().xs)
                    .align_y(iced::Alignment::Center),
                description,
            ]
            .spacing(gap)
            .into()
        };
    components::section(
        "Setting Label and Description",
        column![
            labelled(
                "Night light",
                "Warms the screen after sunset to ease eye strain. The schedule and the warmth are set under Displays.",
                "Warmer colours in the evening",
                false,
            ),
            labelled(
                "Fingerprint unlock",
                "Needs a fingerprint reader. None was found on this computer.",
                "No reader on this computer",
                true,
            ),
            row![
                iced::widget::Space::new().width(Length::Fill),
                labelled(
                    "Near the right edge",
                    "A tip near a window edge moves back inside it, and goes above the icon when there is no room below.",
                    "The tip stays in the window",
                    false,
                ),
            ],
            primitives::caption(
                "setting_label / setting_description (+ _disabled; theme.setting_label(inactive) / setting_description(inactive) for your own text) and components::info_tooltip(tip, theme): hover (350 ms) or Tab focus shows the tip; --focus-index 28 opens the first",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// `LabelWeight` is theme-level (see `HyprnuxTheme::label_font`) and applied
/// globally at startup from `--variant` (`main.rs::ShowcaseApp::new`) — the
/// nav labels in the showcase's own sidebar right now are already rendering
/// at the active weight, as is `primitives::label_text` everywhere else on
/// this page. Since one `&HyprnuxTheme` can only resolve one weight at a
/// time, this section's side-by-side comparison can't call the real
/// `nav_item`/`label_text` for *both* columns — the inactive one is a
/// showcase-only lookalike built with a manual font override, purely so
/// both weights can be seen at once (same A/B pattern as the Buttons page's
/// `--variant 2` secondary style).
fn label_weight_section<'a>(theme: &HyprnuxTheme, variant: u8) -> Element<'a, Message> {
    let active = label_weight_for_variant(variant);
    let active_label = match active {
        LabelWeight::Medium => "Active --variant: 1 (LabelWeight::Medium — shipped default)",
        LabelWeight::Regular => "Active --variant: 2 (LabelWeight::Regular)",
    };

    let nav_label_lookalike = |weight: iced::font::Weight| {
        row![
            primitives::icon(
                hyprnux_ui::icons::IconName::House,
                theme.sizing().nav_icon,
                theme,
            ),
            text("Dashboard")
                .font(theme.font_at_weight(FontRole::Small, weight))
                .size(theme.typography().body)
                .style(theme.text_style(theme.colors().text_primary)),
        ]
        .spacing(theme.spacing().xs)
        .align_y(iced::Alignment::Center)
    };

    let sample = |title: &'static str, weight: iced::font::Weight| {
        column![
            text(title)
                .font(theme.font_at_weight(FontRole::Small, theme.typography().weights.medium))
                .size(theme.typography().label)
                .style(theme.text_style(theme.colors().text_tertiary)),
            nav_label_lookalike(weight),
        ]
        .spacing(theme.spacing().xs)
    };

    let comparison = row![
        sample("1 — Medium", theme.typography().weights.medium),
        sample("2 — Regular", theme.typography().weights.regular),
    ]
    .spacing(theme.spacing().xl);

    components::section(
        "Label Weight",
        column![
            primitives::caption(active_label, theme),
            container(comparison).width(Length::Fixed(360.0)),
            primitives::caption(
                "theme.label_font() (used by nav_item/label_text) resolves theme.label_weight() — set once for the session from --variant on this page (1 = Medium, 2 = Regular); the real nav_item in the showcase's own sidebar is already at the active weight — the rows above are a manual-font-override lookalike so both weights render side by side.",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn headings_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Headings",
        column![
            primitives::heading("Display Heading (32px)", HeadingLevel::Display, theme),
            primitives::heading("Large Heading (20px)", HeadingLevel::Large, theme),
            primitives::heading("Small Heading (16px)", HeadingLevel::Small, theme),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn body_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Body Text",
        column![
            primitives::body("Primary body text — used for main content (14px)", theme),
            primitives::body_secondary(
                "Secondary body text — de-emphasized content (14px)",
                theme,
            ),
            primitives::body_tertiary(
                "Tertiary body text — metadata-weight but full-size (14px)",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

/// One line cut with "…" to the width it gets, measured with the
/// real font; each line sits on a panel as wide as its room.
/// A toolbar's title and search field in three widths. Wide, both
/// are whole; narrower, the field gives way so the title stays whole;
/// narrower still, the title is cut and the field gets its room back.
fn share_row_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let toolbar = |title: &str, width: f32| -> Element<'a, Message> {
        let bar = primitives::share_row()
            .lead(
                primitives::text_ellipsis(title, theme)
                    .size(theme.typography().heading_small)
                    .width(Length::Shrink),
                120.0,
            )
            .fill(iced::widget::Space::new().width(Length::Fill))
            .give_way(
                primitives::text_field_disabled("Search", "", theme),
                180.0,
                300.0,
            )
            .spacing(theme.spacing().md);
        container(bar)
            .width(width)
            .padding([theme.spacing().xs, theme.spacing().sm])
            .style(theme.surface_style(SurfaceLevel::Regular, Elevation::Flat))
            .into()
    };
    let title = "Photo and RAW image viewers";
    let setting = |label: &str| -> Element<'a, Message> {
        let line = |wrapping| -> Element<'a, Message> {
            text(label.to_string())
                .font(theme.fonts().text)
                .size(theme.typography().body)
                .style(theme.text_style(theme.colors().text_primary))
                .wrapping(wrapping)
                .into()
        };
        let row = primitives::share_row()
            .lead_wrapping(
                line(iced::widget::text::Wrapping::Word),
                line(iced::widget::text::Wrapping::None),
                0.4,
                0.55,
            )
            .give_way(
                primitives::text_field_disabled("Choose…", "", theme),
                160.0,
                f32::INFINITY,
            )
            .spacing(theme.spacing().md);
        container(row)
            .width(640.0)
            .padding([theme.spacing().xs, theme.spacing().sm])
            .style(theme.surface_style(SurfaceLevel::Regular, Elevation::Flat))
            .into()
    };
    // The menu as wide as its widest option, the label wrapping
    // beside it, as in a Settings sheet.
    let actions = ["Suspend", "Hibernate", "Commande personnalisée"];
    let menu_width = primitives::pick_list_natural_width(actions, theme);
    let with_menu = |width: f32| -> Element<'a, Message> {
        let row = primitives::share_row()
            .give_way(
                text("When the lid is closed on battery power")
                    .font(theme.fonts().text)
                    .size(theme.typography().body)
                    .style(theme.text_style(theme.colors().text_primary))
                    .width(Length::Fill),
                96.0,
                f32::INFINITY,
            )
            .lead(
                container(primitives::pick_list(
                    actions,
                    Some(&actions[2]),
                    |_| Message::Noop,
                    theme,
                ))
                .width(menu_width),
                menu_width,
            )
            .spacing(theme.spacing().md);
        container(row)
            .width(width)
            .padding([theme.spacing().xs, theme.spacing().sm])
            .style(theme.surface_style(SurfaceLevel::Regular, Elevation::Flat))
            .into()
    };
    components::section(
        "Share Row",
        column![
            toolbar(title, 760.0),
            toolbar(title, 560.0),
            toolbar(title, 400.0),
            primitives::caption(
                "share_row().lead(title, min).fill(..).give_way(field, min, max) — the field gives way first, then the title is cut and the field gets its room back",
                theme,
            ),
            setting("Theme"),
            setting("Accent color for selected text"),
            setting("Show a preview of the window under the cursor while switching between applications"),
            primitives::caption(
                ".lead_wrapping(label, its_one_line, 0.4, 0.55) — a label is never cut: in its column, on one longer line up to 55 % of the row, else wrapped in its column",
                theme,
            ),
            with_menu(640.0),
            with_menu(380.0),
            primitives::caption(
                ".give_way(label, 96, ∞).lead(menu at pick_list_natural_width(options), that width) — the menu shows its widest option whole, the label wraps",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn ellipsis_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let query = "Résultats pour \"visionneuse de photos et d'images RAW\"";
    let room = |line: Element<'a, Message>, width: Length| -> Element<'a, Message> {
        container(line)
            .width(width)
            .padding([theme.spacing().xs, theme.spacing().sm])
            .style(theme.surface_style(SurfaceLevel::Regular, Elevation::Flat))
            .into()
    };
    components::section(
        "Ellipsis",
        column![
            room(
                primitives::text_ellipsis(query, theme)
                    .tooltip_when_cut()
                    .into(),
                Length::Fixed(320.0),
            ),
            room(
                primitives::text_ellipsis(query, theme)
                    .tooltip_when_cut()
                    .into(),
                Length::Fill,
            ),
            primitives::caption(
                "text_ellipsis(text, theme).tooltip_when_cut() — 320 px, then the full width; the tooltip only when cut",
                theme,
            ),
            room(
                primitives::text_ellipsis("~/Documents/Projects/hyprnux/exports/report-final.pdf", theme)
                    .cut(primitives::Cut::Middle)
                    .font(theme.fonts().mono)
                    .into(),
                Length::Fixed(260.0),
            ),
            primitives::caption(".cut(Cut::Middle) — both ends of a path stay", theme),
            row![
                room(
                    primitives::text_ellipsis("Photos", theme)
                        .width(Length::Shrink)
                        .into(),
                    Length::Shrink,
                ),
                room(
                    primitives::text_ellipsis("A web browser that respects your privacy", theme)
                        .width(Length::Shrink)
                        .into(),
                    Length::Fixed(200.0),
                ),
            ]
            .spacing(theme.spacing().sm),
            primitives::caption(
                ".width(Length::Shrink) — as wide as the text, cut only past its room",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn utility_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Utility Text",
        column![
            primitives::caption("Caption — descriptions, help text (12px)", theme),
            primitives::caption_secondary(
                "Caption secondary — a more prominent caption-size line (12px)",
                theme,
            ),
            primitives::label_text("Label — metadata, subtle details (11px)", theme),
            primitives::mono("/etc/pacman.conf — monospace for code, paths (13px)", theme),
            primitives::caption_with_icon(IconName::Lock, "Asks for your password", theme),
            primitives::caption(
                "caption_with_icon(icon, text, theme) — icon.size_small, text_tertiary, both",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn code_block_section<'a>(
    block: &'a components::CodeBlock,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    components::section(
        "Code Block",
        column![
            components::code_block(block, Message::CodeBlock, Message::CodeCopied, theme),
            primitives::caption(
                "code_block(&CodeBlock, on_action, on_copy, theme) — select and Ctrl+C, never edit (CodeBlock::perform drops edits); the button sends the whole code to on_copy",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn backplate_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    // A `Thin` surface stands in for chrome/a dialog scrim here so the
    // backplate's contrast boost against thin glass is visible — the same
    // pairing `text_backplate`'s doc comment describes.
    let thin_demo = container(
        container(primitives::text_backplate(
            primitives::body("Copy that must sit on Thin glass", theme),
            theme,
        ))
        .padding(theme.spacing().lg)
        .center_x(Length::Fill)
        .center_y(Length::Fill),
    )
    .width(Length::Fill)
    .height(100.0)
    .style(theme.surface_style(SurfaceLevel::Thin, Elevation::Flat));

    components::section(
        "Text Backplate",
        column![
            thin_demo,
            primitives::caption(
                "text_backplate(content, theme) — Thick-tier backdrop over Thin glass",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn colored_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Colored Text",
        column![
            primitives::colored_text(
                "Success — operation completed",
                SemanticColor::Success,
                theme
            ),
            primitives::colored_text("Warning — attention needed", SemanticColor::Warning, theme),
            primitives::colored_text("Danger — critical error", SemanticColor::Danger, theme),
            primitives::colored_text("Info — helpful information", SemanticColor::Info, theme),
            primitives::colored_text("Accent — emphasized content", SemanticColor::Accent, theme),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}
