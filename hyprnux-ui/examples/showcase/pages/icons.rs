use iced::widget::{column, row, text};
use iced::{Element, Length};

use hyprnux_ui::components;
use hyprnux_ui::icons::{IconName, PHOSPHOR_FONT};
use hyprnux_ui::primitives;
use hyprnux_ui::theme::HyprnuxTheme;
use hyprnux_ui::tokens::colors::SemanticColor;

use crate::Message;

/// The "Library Picker" demos: a live picker with a "none" tile, and a
/// disabled one.
#[derive(Debug, Clone, Default)]
pub struct IconLibraryDemo {
    pub picker: components::IconLibraryPickerState,
    pub icon: Option<IconName>,
    pub disabled: components::IconLibraryPickerState,
}

pub fn view<'a>(
    search: &str,
    library: &'a IconLibraryDemo,
    theme: &'a HyprnuxTheme,
) -> Element<'a, Message> {
    column![
        primitives::search_field(
            "Filter icons...",
            search,
            Message::IconSearchChanged,
            Message::ClearIconSearch,
            theme,
        ),
        sizes_section(theme),
        colored_section(theme),
        grid_section(search, theme),
        // Last on the page, so the focus indices above stay.
        library_section(library, theme),
    ]
    .spacing(theme.spacing().lg)
    .into()
}

/// `components::icon_library_picker`: every icon of the library, searched
/// by name and keyword, an optional icon taken away with the "none" tile.
fn library_section<'a>(
    library: &'a IconLibraryDemo,
    theme: &'a HyprnuxTheme,
) -> Element<'a, Message> {
    let stored = match library.icon {
        Some(icon) => format!("Stored: \"{}\"", icon.name()),
        None => "Stored: none".to_string(),
    };
    components::section(
        "Library Picker",
        column![
            components::icon_library_picker(
                &library.picker,
                components::IconLibraryPickerConfig {
                    selected: library.icon,
                    search_placeholder: "Search icons (name or keyword)",
                    empty_label: "No icon matches",
                    none_label: Some("No icon"),
                    height: None,
                    disabled: false,
                },
                Message::IconLibrary,
                theme,
            ),
            primitives::caption(&stored, theme),
            primitives::caption(
                "icon_library_picker(&state, IconLibraryPickerConfig { selected, search_placeholder, empty_label, none_label, height, disabled }, on_event, theme) + icon_library_picker_update — the app stores IconName::name(), read back with IconName::from_name. Disabled below.",
                theme,
            ),
            components::icon_library_picker(
                &library.disabled,
                components::IconLibraryPickerConfig {
                    selected: Some(IconName::House),
                    search_placeholder: "Search icons (name or keyword)",
                    empty_label: "No icon matches",
                    none_label: None,
                    height: Some(100.0),
                    disabled: true,
                },
                Message::IconLibraryDisabled,
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn sizes_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Icon Sizes",
        column![
            row![
                icon_with_label(
                    IconName::House,
                    theme.sizing().icon_small,
                    "small (16)",
                    theme
                ),
                icon_with_label(
                    IconName::House,
                    theme.sizing().icon_medium,
                    "medium (20)",
                    theme
                ),
                icon_with_label(
                    IconName::House,
                    theme.sizing().icon_large,
                    "large (24)",
                    theme
                ),
                icon_with_label(IconName::House, 32.0, "32px", theme),
                icon_with_label(IconName::House, 48.0, "48px", theme),
            ]
            .spacing(theme.spacing().lg)
            .align_y(iced::Alignment::End),
            primitives::caption("icon(name, size, theme)", theme),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn colored_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Colored Icons",
        column![
            row![
                primitives::icon_colored(
                    IconName::CheckCircle,
                    theme.sizing().icon_large,
                    SemanticColor::Success,
                    theme
                ),
                primitives::icon_colored(
                    IconName::WarningCircle,
                    theme.sizing().icon_large,
                    SemanticColor::Warning,
                    theme
                ),
                primitives::icon_colored(
                    IconName::XCircle,
                    theme.sizing().icon_large,
                    SemanticColor::Danger,
                    theme
                ),
                primitives::icon_colored(
                    IconName::Info,
                    theme.sizing().icon_large,
                    SemanticColor::Info,
                    theme
                ),
                primitives::icon_colored(
                    IconName::Lightning,
                    theme.sizing().icon_large,
                    SemanticColor::Accent,
                    theme
                ),
            ]
            .spacing(theme.spacing().md),
            primitives::caption("icon_colored(name, size, semantic_color, theme)", theme),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn grid_section<'a>(search: &str, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let all_icons = sample_icons();
    let search_lower = search.to_lowercase();

    let filtered: Vec<_> = all_icons
        .into_iter()
        .filter(|(name, _)| search.is_empty() || name.to_lowercase().contains(&search_lower))
        .collect();

    let mut grid_rows = column![].spacing(theme.spacing().xs);
    let icons_per_row = 8;

    for chunk in filtered.chunks(icons_per_row) {
        let mut icon_row = row![].spacing(theme.spacing().sm);
        for (name, icon) in chunk {
            icon_row = icon_row.push(
                column![
                    text(icon.codepoint())
                        .font(PHOSPHOR_FONT)
                        .size(theme.sizing().icon_large),
                    text(*name)
                        .font(theme.fonts().text)
                        .size(8.0)
                        .style(theme.text_style(theme.colors().text_disabled)),
                ]
                .spacing(theme.spacing().xxs)
                .align_x(iced::Alignment::Center)
                .width(Length::Fixed(80.0)),
            );
        }
        grid_rows = grid_rows.push(icon_row);
    }

    let count_label = format!("{} icons shown", filtered.len());
    components::section(
        "Icon Grid",
        column![primitives::caption(&count_label, theme), grid_rows,].spacing(theme.spacing().sm),
        theme,
    )
}

fn icon_with_label<'a>(
    name: IconName,
    size: f32,
    label: &'a str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    column![
        primitives::icon(name, size, theme),
        text(label)
            .font(theme.fonts().small)
            .size(theme.typography().label)
            .style(theme.text_style(theme.colors().text_secondary)),
    ]
    .spacing(theme.spacing().xxs)
    .align_x(iced::Alignment::Center)
    .into()
}

fn sample_icons() -> Vec<(&'static str, IconName)> {
    vec![
        ("House", IconName::House),
        ("Gear", IconName::Gear),
        ("Package", IconName::Package),
        ("HardDrives", IconName::HardDrives),
        ("ArrowsCW", IconName::ArrowsClockwise),
        ("Download", IconName::Download),
        ("Cloud↓", IconName::CloudArrowDown),
        ("Plus", IconName::Plus),
        ("Minus", IconName::Minus),
        ("Trash", IconName::Trash),
        ("Pencil", IconName::PencilSimple),
        ("Check", IconName::Check),
        ("X", IconName::X),
        ("Arrow→", IconName::ArrowRight),
        ("Arrow←", IconName::ArrowLeft),
        ("Copy", IconName::Copy),
        ("Search", IconName::MagnifyingGlass),
        ("Check●", IconName::CheckCircle),
        ("Warn●", IconName::WarningCircle),
        ("X●", IconName::XCircle),
        ("Info", IconName::Info),
        ("Notch", IconName::CircleNotch),
        ("Lightning", IconName::Lightning),
        ("Cpu", IconName::Cpu),
        ("Monitor", IconName::Monitor),
        ("Wifi", IconName::WifiHigh),
        ("Database", IconName::Database),
        ("Terminal", IconName::Terminal),
        ("Folder", IconName::FolderOpen),
        ("File", IconName::File),
        ("GitBranch", IconName::GitBranch),
        ("Caret↓", IconName::CaretDown),
        ("Caret→", IconName::CaretRight),
        ("Dots", IconName::DotsThreeVertical),
        ("List", IconName::List),
        ("Sun", IconName::SunDim),
        ("Moon", IconName::Moon),
        ("Corners↗", IconName::CornersOut),
        ("CornersIn", IconName::CornersIn),
        ("Eye", IconName::Eye),
        ("EyeSlash", IconName::EyeSlash),
    ]
}
