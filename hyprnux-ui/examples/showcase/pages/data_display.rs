use iced::widget::{column, row};
use iced::Element;

use hyprnux_ui::components;
use hyprnux_ui::icons::IconName;
use hyprnux_ui::primitives;
use hyprnux_ui::theme::{Elevation, HyprnuxTheme, SurfaceLevel};
use hyprnux_ui::tokens::colors::SemanticColor;

use crate::Message;

/// State for the "Reorderable List" demo — `components::reorderable_list_with`
/// with the move menu and `on_item_press` both wired up, since
/// exercising the drop/move-menu/press messages needs real state, not a
/// static list.
pub struct ReorderableDemoState {
    pub items: Vec<String>,
    pub drag: components::DragState,
    /// Set by the demo's `on_item_press` — `None` until the first row is
    /// pressed on its own background (not the grip, not the move menu).
    pub last_pressed: Option<String>,
    /// The selected row (`ReorderOptions::selected`): the last
    /// pressed row, starting on "Workspaces" so a still capture shows it.
    pub selected: Option<usize>,
}

impl Default for ReorderableDemoState {
    fn default() -> Self {
        Self {
            items: ["Clock", "Workspaces", "Tray", "Battery", "Network"]
                .into_iter()
                .map(String::from)
                .collect(),
            drag: components::DragState::default(),
            last_pressed: None,
            selected: Some(1),
        }
    }
}

/// The page's demo state, owned by the app.
pub struct DataDisplayState {
    pub reorderable: ReorderableDemoState,
    /// Checklist Rows: one value per [`CHECKLIST_DEMO`] row.
    pub checklist: [bool; CHECKLIST_DEMO.len()],
    /// Built once (real encoding work — see `primitives::QrCodeData`'s own
    /// doc for why it's caller-owned, not rebuilt every `view()`).
    pub qr_data: primitives::QrCodeData,
    pub photo: DemoPhoto,
    /// Image Cropper: the crop of `photo`.
    pub crop: components::ImageCrop,
    /// Tile Grid: the picked tile's index in [`TILE_DEMO`].
    pub picked_tile: usize,
    /// Virtual Grid: the cards (as many as the largest count), how many
    /// show, grid or list, and where the view is.
    pub virtual_items: Vec<u32>,
    pub virtual_count: usize,
    pub virtual_list: bool,
    pub virtual_scroll: components::VirtualScroll,
    /// Log View: the log, and how many lines "Add line" has added.
    pub log: components::LogViewState,
    pub log_added: usize,
}

impl DataDisplayState {
    pub fn new() -> Self {
        let photo = DemoPhoto::new();
        // Zoomed in on the sun, so a still capture shows the dimmed photo
        // around the circle and the slider mid-way.
        let mut crop = components::ImageCrop::new(photo.width, photo.height);
        crop.update(components::CropEvent::Zoom(2.0));
        crop.update(components::CropEvent::Center(iced::Point::new(
            photo.width as f32 / 2.0,
            photo.height as f32 * 0.55,
        )));
        Self {
            reorderable: ReorderableDemoState::default(),
            checklist: CHECKLIST_DEMO.map(|row| row.checked),
            qr_data: primitives::QrCodeData::new("https://hyprnux.org")
                .expect("static showcase payload always encodes"),
            photo,
            crop,
            picked_tile: 1,
            virtual_items: (1..=VIRTUAL_COUNTS[2] as u32).collect(),
            virtual_count: VIRTUAL_COUNTS[2],
            virtual_list: false,
            virtual_scroll: components::VirtualScroll::new(),
            log: demo_log(),
            log_added: 0,
        }
    }

    /// The Log View demo's "Add line": one more line of output.
    pub fn add_log_line(&mut self) {
        self.log_added += 1;
        self.log
            .push_line(format!("added line {}: installing package", self.log_added));
    }
}

/// The Log View demo's first lines: enough to scroll.
fn demo_log() -> components::LogViewState {
    let mut log = components::LogViewState::new(2_000);
    log.push_lines((1..=40).map(|n| match n {
        1 => ":: Synchronizing package databases...".to_string(),
        2 => "resolving dependencies...".to_string(),
        3 => "looking for conflicting packages...".to_string(),
        n if n % 5 == 0 => format!("({n}/40) installing package-{n}"),
        n => format!("({n}/40) downloading package-{n}-1.0.0-1-x86_64.pkg.tar.zst"),
    }));
    log
}

pub fn view<'a>(
    spinner_angle: f32,
    variant: u8,
    action_bar_scrolled: bool,
    state: &'a DataDisplayState,
    theme: &'a HyprnuxTheme,
) -> Element<'a, Message> {
    column![
        stat_cards_section(theme),
        device_cards_section(theme),
        list_card_section(theme),
        key_value_section(theme),
        grouped_list_section(spinner_angle, theme),
        flush_row_section(theme),
        caption_actions_bar_section(theme),
        checklist_section(&state.checklist, theme),
        reorderable_list_section(&state.reorderable, theme),
        disclosure_headers_section(theme),
        sub_page_header_section(variant, theme),
        action_bar_section(variant, action_bar_scrolled, theme),
        badges_section(theme),
        status_section(theme),
        avatar_section(&state.photo, theme),
        app_icon_section(theme),
        image_cropper_section(&state.photo, &state.crop, theme),
        tile_grid_section(&state.photo, state.picked_tile, theme),
        virtual_grid_section(state, theme),
        qr_code_section(&state.qr_data, theme),
        log_view_section(state, theme),
        empty_state_section(theme),
        row_summary_section(theme),
    ]
    .spacing(theme.spacing().lg)
    .into()
}

/// The Virtual Grid's item counts.
pub const VIRTUAL_COUNTS: [usize; 3] = [200, 1000, 5000];

/// A grid (or list) of thousands of cards that builds only the rows near
/// the view; the caption counts what the last layout built.
fn virtual_grid_section<'a>(
    state: &'a DataDisplayState,
    theme: &'a HyprnuxTheme,
) -> Element<'a, Message> {
    let counts = primitives::segmented_control(
        VIRTUAL_COUNTS
            .iter()
            .map(|&n| {
                (
                    None,
                    n.to_string(),
                    n == state.virtual_count,
                    Message::VirtualCount(n),
                )
            })
            .collect(),
        theme,
    );
    let shape = primitives::segmented_control(
        vec![
            (
                None,
                "Grid".to_string(),
                !state.virtual_list,
                Message::VirtualList(false),
            ),
            (
                None,
                "List".to_string(),
                state.virtual_list,
                Message::VirtualList(true),
            ),
        ],
        theme,
    );
    let items = &state.virtual_items[..state.virtual_count];
    let card = move |n: &'a u32, _: usize| -> Element<'a, Message> {
        iced::widget::container(primitives::caption(&format!("Card {n}"), theme))
            .padding(theme.spacing().sm)
            .width(iced::Length::Fill)
            .height(iced::Length::Fill)
            .style(theme.surface_style(SurfaceLevel::Regular, Elevation::Flat))
            .into()
    };
    let count = state.virtual_count;
    let header = move || -> Element<'a, Message> {
        primitives::caption(
            &format!("{count} cards: this line scrolls with them"),
            theme,
        )
    };
    let grid: Element<'a, Message> = if state.virtual_list {
        components::virtual_list(
            items,
            &state.virtual_scroll,
            components::VirtualListOptions {
                spacing: theme.spacing().xs,
                row_height: 40.0,
                overscan_rows: 2,
            },
            card,
            Message::VirtualScrolled,
            theme,
        )
        .header(header)
        .into()
    } else {
        components::virtual_grid(
            items,
            &state.virtual_scroll,
            components::VirtualGridOptions {
                min_item_width: 140.0,
                max_columns: 6,
                spacing: theme.spacing().sm,
                row_height: 72.0,
                overscan_rows: 2,
            },
            card,
            Message::VirtualScrolled,
            theme,
        )
        .header(header)
        .into()
    };
    components::section(
        "Virtual Grid",
        column![
            row![counts, shape].spacing(theme.spacing().md),
            iced::widget::container(grid).height(iced::Length::Fixed(420.0)),
            primitives::caption(
                &format!(
                    "virtual_grid / virtual_list(items, &VirtualScroll, options, view, on_scroll, theme).header(|| …): {} of {} cards built by the last layout",
                    state.virtual_scroll.built(),
                    state.virtual_count
                ),
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn row_summary_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let chevron = || -> Option<Element<'a, Message>> {
        Some(
            hyprnux_ui::icons::icon_text(IconName::CaretRight, theme.sizing().icon_small)
                .style(theme.text_style(theme.colors().text_tertiary))
                .into(),
        )
    };
    let check = || -> Option<Element<'a, Message>> {
        Some(
            hyprnux_ui::icons::icon_text(IconName::Check, theme.sizing().icon_small)
                .style(theme.text_style(theme.colors().accent))
                .into(),
        )
    };
    let long = "Custom (/usr/share/hyprnux/logos/hyprnux-wordmark-light.png)";
    let rows = |width: iced::Length| -> Element<'a, Message> {
        iced::widget::container(components::grouped_list(
            vec![
                components::list_row_pressable(
                    None,
                    "Logo image",
                    None,
                    components::row_summary(long, None, chevron(), theme),
                    Some(Message::Noop),
                    theme,
                ),
                components::list_row_pressable(
                    None,
                    "Wallpaper",
                    Some("Shown behind the login form"),
                    components::row_summary("Lagoon.jpg", check(), chevron(), theme),
                    Some(Message::Noop),
                    theme,
                ),
                components::list_row_pressable(
                    None,
                    "Proxy",
                    None,
                    components::row_summary("Désactivé", None, chevron(), theme),
                    Some(Message::Noop),
                    theme,
                ),
                components::list_row_pressable(
                    None,
                    "Address",
                    None,
                    components::row_summary("Automatique", None, chevron(), theme),
                    Some(Message::Noop),
                    theme,
                ),
            ],
            theme,
        ))
        .width(width)
        .into()
    };
    components::section(
        "Row Summary",
        column![
            rows(iced::Length::Fill),
            rows(iced::Length::Fixed(360.0)),
            primitives::caption(
                "row_summary(summary, before, after, theme) as a list row's trailing — the title keeps its natural width, the summary takes what's left on one line and fades out before the chevron",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn qr_code_section<'a>(
    qr_data: &'a primitives::QrCodeData,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    components::section(
        "QR Code",
        column![
            primitives::qr_code(qr_data, 160.0, theme),
            primitives::caption(
                "qr_code(data, size, theme) — data is a caller-owned QrCodeData (built \
                 once, real encoding work with its own draw cache); always renders on a \
                 solid white plate with pure black modules, ignoring MaterialMode, so it \
                 stays scannable over glass",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn log_view_section<'a>(state: &'a DataDisplayState, theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Log View",
        column![
            components::log_view(
                &state.log,
                components::LogViewLabels::new("Jump to the end", "Copy all"),
                Message::LogViewEvent,
                theme,
            ),
            primitives::button(
                "Add line",
                primitives::ButtonVariant::Secondary,
                Message::LogAddLine,
                theme,
            ),
            primitives::caption(
                "log_view(&LogViewState, LogViewLabels, on_event, theme) — a read-only \
                 monospace text, selectable and copyable, bounded by LogViewState::new(max_lines); \
                 push_line appends and the view follows the end until you scroll up, when the \
                 jump button appears",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

/// `--variant`: `1` (default) = `SubPageHeaderStyle::Stacked` (a small back
/// row above a large title line, the shipped default); `2` =
/// `SubPageHeaderStyle::Inline` ("‹ Wi-Fi   Home-5G" on one row).
fn sub_page_header_section<'a>(variant: u8, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let style = if variant == 2 {
        components::SubPageHeaderStyle::Inline
    } else {
        components::SubPageHeaderStyle::Stacked
    };

    components::section(
        "Sub-Page Header (drill-in)",
        column![
            iced::widget::container(components::sub_page_header_styled(
                "Wi-Fi",
                "Home-5G",
                Message::Noop,
                style,
                theme,
            ))
            .padding(theme.spacing().md)
            .width(iced::Length::Fill)
            .style(theme.surface_style(SurfaceLevel::Regular, Elevation::Flat)),
            primitives::caption(
                "sub_page_header(back_label, title, on_back, theme) — content, placed at the \
                 top of a drill-in page's own body, below the shell's window-controls cluster \
                 (--variant 1 = Stacked, 2 = Inline)",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

/// One demo row for [`action_bar_section`]'s scrollable — same
/// `list_row`/`badge`/`status_indicator` primitives `grouped_list_section`
/// demos, just enough variety (icon, subtitle, a colored trailing element)
/// to look like a real settings list rather than filler.
fn action_bar_demo_row<'a>(
    icon: IconName,
    title: &'static str,
    subtitle: &'static str,
    trailing: Element<'a, Message>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    components::list_row(Some(icon), title, Some(subtitle), trailing, theme)
}

/// `--variant`: `1` (default) = `ActionBarStyle::default()`, the floating
/// capsule (a centered pill floating clear of the edge); `2` =
/// `ActionBarStyle::FullWidth` (one glass bar spanning the frame's width,
/// flush with its bottom edge).
///
/// Demonstrates [`components::with_action_bar`]: a ~320px-tall frame holds a
/// `themed_scrollable` list tall enough that its last rows already sit
/// behind the bar's own footprint at scroll offset zero — scroll it and
/// those rows pass fully underneath the bar, whose glass panel genuinely
/// refracts/blurs them (compositor glass, or the in-app shader fallback),
/// rather than just showing the desktop/window background behind an
/// otherwise-empty bar the way `column![page, action_bar(..)]` would.
/// `components::action_bar_clearance` is appended to the scrollable's own
/// content so its very last row can still scroll clear above the bar
/// instead of settling permanently hidden underneath it.
///
/// `scrolled_to_end` (`--action-bar-scrolled`) anchors the list to its
/// bottom, so a capture shows the last row resting right above the bar —
/// the check that the clearance keeps it reachable, with no live scroll.
fn action_bar_section<'a>(
    variant: u8,
    scrolled_to_end: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let style = if variant == 2 {
        components::ActionBarStyle::FullWidth
    } else {
        components::ActionBarStyle::default()
    };

    let footer_content = row![
        iced::widget::Space::new().width(iced::Length::Fill),
        primitives::button(
            "Cancel",
            primitives::ButtonVariant::Ghost,
            Message::Noop,
            theme
        ),
        primitives::button(
            "Save Changes",
            primitives::ButtonVariant::Primary,
            Message::Noop,
            theme,
        ),
    ]
    .spacing(theme.spacing().sm)
    .align_y(iced::Alignment::Center);

    let bar =
        components::action_bar_styled(footer_content, style, "data-display-action-bar", theme);

    let rows = vec![
        action_bar_demo_row(
            IconName::WifiHigh,
            "Wi-Fi",
            "Connected — Home Network",
            primitives::caption("On", theme),
            theme,
        ),
        action_bar_demo_row(
            IconName::Bluetooth,
            "Bluetooth",
            "2 devices paired",
            components::badge("active", SemanticColor::Success, theme),
            theme,
        ),
        action_bar_demo_row(
            IconName::HardDrives,
            "Storage",
            "412 GB of 512 GB used",
            components::status_indicator("Healthy", SemanticColor::Success, theme),
            theme,
        ),
        action_bar_demo_row(
            IconName::ShieldCheck,
            "Firewall",
            "Blocking unsolicited inbound traffic",
            components::badge("active", SemanticColor::Success, theme),
            theme,
        ),
        action_bar_demo_row(
            IconName::Printer,
            "Printers",
            "HP-LaserJet-5G",
            primitives::caption("Idle", theme),
            theme,
        ),
        action_bar_demo_row(
            IconName::SpeakerHigh,
            "Sound Output",
            "Studio Monitors — 44.1 kHz",
            components::badge("default", SemanticColor::Info, theme),
            theme,
        ),
        action_bar_demo_row(
            IconName::MonitorPlay,
            "Displays",
            "3840x2400 @ 120Hz, HDR",
            primitives::caption("Primary", theme),
            theme,
        ),
        action_bar_demo_row(
            IconName::Globe,
            "VPN",
            "Not connected",
            components::status_indicator("Off", SemanticColor::Warning, theme),
            theme,
        ),
    ];

    let scroll_content = column![
        components::group_header("Settings", theme),
        components::grouped_list(rows, theme),
        // See this function's doc: reserves the exact space `bar` occupies
        // (plus `FloatingCapsule`'s clearance) so the VPN row can scroll
        // clear above it instead of staying pinned underneath it forever.
        components::action_bar_clearance(style, theme),
    ]
    .spacing(theme.spacing().sm);

    let base: Element<'a, Message> = if scrolled_to_end {
        // QA-only path: iced's default scrollbar look (the themed style is
        // crate-private), since only the rows' resting place matters here.
        iced::widget::scrollable(scroll_content)
            .anchor_bottom()
            .width(iced::Length::Fill)
            .height(iced::Length::Fill)
            .into()
    } else {
        components::themed_scrollable(scroll_content, theme)
    };

    let frame = iced::widget::container(components::with_action_bar(base, bar, style, theme))
        .width(iced::Length::Fixed(420.0))
        .height(iced::Length::Fixed(320.0))
        .style(theme.surface_style(SurfaceLevel::Base, Elevation::Flat));

    components::section(
        "Action Bar (pinned footer)",
        column![
            frame,
            primitives::caption(
                "with_action_bar(base, bar, style, theme) floats action_bar_styled(...) over \
                 base's bottom edge — base keeps scrolling underneath (scroll to see rows pass \
                 behind the glass), action_bar_clearance appended to base's own content so its \
                 last row can still clear the bar (--variant 1 = floating capsule, 2 = FullWidth)",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn stat_cards_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Stat Cards",
        column![
            row![
                components::stat_card("ACTIVE", "12", "Droplets running", theme),
                components::stat_card("MATCHING", "8", "Hardware matches", theme),
                components::stat_card("PENDING", "3", "Updates available", theme),
            ]
            .spacing(theme.spacing().md),
            primitives::caption("stat_card(label, value, subtitle, theme)", theme),
            row![
                components::stat_card_with_icon(
                    IconName::Cpu,
                    "CPU",
                    "3.8 GHz",
                    "AMD Ryzen 9",
                    theme
                ),
                components::stat_card_with_icon(
                    IconName::HardDrives,
                    "STORAGE",
                    "512 GB",
                    "NVMe SSD",
                    theme
                ),
                components::stat_card_with_icon(
                    IconName::WifiHigh,
                    "NETWORK",
                    "1 Gbps",
                    "Ethernet",
                    theme
                ),
            ]
            .spacing(theme.spacing().md),
            primitives::caption(
                "stat_card_with_icon(icon, label, value, subtitle, theme)",
                theme
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn device_cards_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Device Cards",
        column![
            row![
                components::device_card(
                    IconName::Lightning,
                    "Smart Light",
                    components::status_indicator("Active", SemanticColor::Success, theme),
                    None,
                    theme,
                ),
                components::device_card(
                    IconName::Shield,
                    "Door Lock",
                    components::status_indicator("Locked", SemanticColor::Info, theme),
                    Some(primitives::icon_button(
                        IconName::Gear,
                        Message::Noop,
                        theme
                    )),
                    theme,
                ),
            ]
            .spacing(theme.spacing().md),
            primitives::caption("device_card(icon, title, status, action?, theme)", theme),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn list_card_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "List Card",
        column![
            components::list_card(
                column![
                    primitives::body("hyprnux-gpu-nvidia", theme),
                    primitives::caption("GPU optimization for NVIDIA cards", theme),
                ]
                .spacing(theme.spacing().xxs),
                row![
                    components::badge("active", SemanticColor::Success, theme),
                    primitives::icon_button(IconName::Gear, Message::Noop, theme),
                ]
                .spacing(theme.spacing().xs)
                .align_y(iced::Alignment::Center),
                theme,
            ),
            components::list_card(
                column![
                    primitives::body("hyprnux-audio-pipewire", theme),
                    primitives::caption("PipeWire audio configuration", theme),
                ]
                .spacing(theme.spacing().xxs),
                row![
                    components::badge("inactive", SemanticColor::Warning, theme),
                    primitives::icon_button(IconName::Gear, Message::Noop, theme),
                ]
                .spacing(theme.spacing().xs)
                .align_y(iced::Alignment::Center),
                theme,
            ),
            primitives::caption("list_card(left, right, theme)", theme),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn key_value_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Key-Value Display",
        column![
            primitives::caption("Horizontal (160 px key column at the default text size; a long key wraps):", theme),
            components::key_value("CPU", "AMD Ryzen 9 7950X", theme),
            components::key_value("Memory", "32 GB DDR5-5600", theme),
            components::key_value("GPU", "NVIDIA RTX 4090", theme),
            components::key_value(
                "Persistent keepalive (seconds)",
                "25 — a long key wraps at word boundaries, never truncated",
                theme,
            ),
            components::key_value(
                "Maintien de connexion persistant (secondes)",
                "25 — the French label, longer still",
                theme,
            ),
            primitives::divider(theme),
            primitives::caption("Wrapping variant — a sentence-length value:", theme),
            components::key_value_wrap(
                "Tip",
                "SUPER+C closes the focused window, SUPER+V toggles it floating, SUPER+SHIFT+P pins it, and SUPER+F toggles fullscreen — these keybinds work regardless of the window-controls setting above.",
                theme,
            ),
            components::key_value_wrap_with(
                row![
                    primitives::icon(IconName::Info, theme.sizing().icon_small, theme),
                    primitives::body_secondary("Note", theme),
                ]
                .spacing(theme.spacing().xs)
                .align_y(iced::Alignment::Center),
                "key_value_wrap_with: any key element in the same column, so this value lines up with the Tip's above.",
                theme,
            ),
            primitives::divider(theme),
            primitives::caption("Mono variant — paths, hex, versions:", theme),
            components::key_value_mono("Config path", "/etc/hyprnux-shell/config.json", theme),
            components::key_value_mono("Accent hex", "#4D8FEB", theme),
            primitives::divider(theme),
            primitives::caption("Vertical:", theme),
            row![
                components::key_value_vertical("Architecture", "x86_64", theme),
                components::key_value_vertical("Kernel", "6.12.1-arch1-1", theme),
                components::key_value_vertical("Edition", "Pro", theme),
            ]
            .spacing(theme.spacing().lg),
            primitives::caption(
                "key_value(k, v, theme) | key_value_wrap(k, v, theme) | key_value_wrap_with(key, v, theme) | key_value_mono(k, v, theme) | key_value_vertical(k, v, theme) — key column: key_value_key_width(theme)",
                theme
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn grouped_list_section<'a>(spinner_angle: f32, theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Grouped List",
        column![
            components::group_header("Network", theme),
            components::grouped_list(
                vec![
                    components::list_row(
                        Some(IconName::WifiHigh),
                        "Wi-Fi",
                        Some("Connected — Home Network"),
                        primitives::caption("On", theme),
                        theme,
                    ),
                    components::list_row_pressable(
                        Some(IconName::Globe),
                        "VPN",
                        Some("Not connected"),
                        primitives::icon(IconName::CaretRight, theme.sizing().icon_small, theme),
                        Some(Message::Noop),
                        theme,
                    ),
                    components::list_row_disabled(
                        Some(IconName::WifiHigh),
                        "Home-5G",
                        Some("Connecting…"),
                        primitives::spinner_animated(spinner_angle, theme.sizing().icon_small, theme),
                        true,
                        theme,
                    ),
                    components::list_row(
                        Some(IconName::ShieldCheck),
                        "Firewall",
                        None,
                        components::badge("active", SemanticColor::Success, theme),
                        theme,
                    ),
                ],
                theme,
            ),
            primitives::caption(
                "group_header(label, theme) + grouped_list(rows, theme) of list_row/list_row_pressable/list_row_disabled \
                 — press the VPN row; the Home-5G row is a disabled \"Connecting…\" status row with spinner_animated in trailing",
                theme,
            ),
            components::grouped_list(
                vec![
                    components::list_row_pressable_selected(
                        Some(IconName::Clock),
                        "Clock",
                        Some("Open beside this page"),
                        primitives::icon(IconName::CaretRight, theme.sizing().icon_small, theme),
                        Some(Message::Noop),
                        true,
                        theme,
                    ),
                    components::list_row_pressable_selected(
                        Some(IconName::Calendar),
                        "Calendar",
                        None,
                        primitives::icon(IconName::CaretRight, theme.sizing().icon_small, theme),
                        Some(Message::Noop),
                        false,
                        theme,
                    ),
                ],
                theme,
            ),
            primitives::caption(
                "list_row_pressable_selected(leading, title, description, trailing, on_press, selected, theme) — the master-detail row whose sub-page is open: the sidebar's selected fill, inset and concentric inside the group's corners",
                theme,
            ),
            components::grouped_list(
                vec![
                    components::list_row_selected(
                        Some(IconName::WifiHigh),
                        "Wi-Fi",
                        Some("Home Network — details open beside"),
                        primitives::caption("On", theme),
                        false,
                        true,
                        theme,
                    ),
                    components::list_row_selected(
                        Some(IconName::Globe),
                        "VPN",
                        Some("Not connected"),
                        primitives::caption("Off", theme),
                        false,
                        false,
                        theme,
                    ),
                ],
                theme,
            ),
            components::grouped_list(
                vec![
                    components::list_row_selected(
                        Some(IconName::Bell),
                        "Notifications",
                        Some("Turned off — nothing will be shown"),
                        primitives::caption("Off", theme),
                        components::RowTone::Muted,
                        false,
                        theme,
                    ),
                    components::list_row_selected(
                        Some(IconName::Keyboard),
                        "Screenshot shortcut",
                        Some("Turned off"),
                        primitives::caption("Super+Shift+S", theme),
                        true,
                        true,
                        theme,
                    ),
                ],
                theme,
            ),
            primitives::caption(
                "list_row_selected(leading, title, description, trailing, disabled, selected, theme) — a static row marked as the one whose sheet is open, no button: same tree as list_row_disabled whatever the flags; a disabled row can show selected; RowTone::Muted dims the description too, for something turned off",
                theme,
            ),
            components::group_header("Users", theme),
            components::grouped_list_leading(
                vec![
                    components::list_row_pressable_selected(
                        components::RowLeading::element(
                            components::avatar("DU", theme.sizing().control_height, theme),
                            theme.sizing().control_height,
                        ),
                        "Demo User",
                        Some("Administrator"),
                        primitives::icon(IconName::CaretRight, theme.sizing().icon_small, theme),
                        Some(Message::Noop),
                        true,
                        theme,
                    ),
                    components::list_row_pressable(
                        components::RowLeading::element(
                            components::avatar("AM", theme.sizing().control_height, theme),
                            theme.sizing().control_height,
                        ),
                        "Alex Martin",
                        Some("Standard account"),
                        primitives::icon(IconName::CaretRight, theme.sizing().icon_small, theme),
                        Some(Message::Noop),
                        theme,
                    ),
                    components::list_row_pressable(
                        components::RowLeading::element(
                            components::avatar("G", theme.sizing().control_height, theme),
                            theme.sizing().control_height,
                        ),
                        "Guest",
                        None,
                        primitives::icon(IconName::CaretRight, theme.sizing().icon_small, theme),
                        Some(Message::Noop),
                        theme,
                    ),
                ],
                theme.sizing().control_height,
                theme,
            ),
            primitives::caption(
                "RowLeading::element(avatar, width) in any list_row*, inside grouped_list_leading(rows, leading_width, theme) — the dividers start under the title, as after an icon",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

/// One row of the Checklist Rows demo.
pub struct ChecklistDemoRow {
    group: &'static str,
    title: &'static str,
    description: &'static str,
    /// The value the demo starts on.
    pub checked: bool,
    /// `false` = a disabled row, its `description` saying why.
    enabled: bool,
    /// A warning badge in the trailing slot.
    warning: Option<&'static str>,
}

/// An account's groups, as the Users page edits them: every state a
/// checklist row has (checked or not, enabled or not, a trailing badge),
/// in two groups under their own headers.
pub const CHECKLIST_DEMO: [ChecklistDemoRow; 5] = [
    ChecklistDemoRow {
        group: "System",
        title: "Administrator",
        description: "Can install apps and change system settings.",
        checked: true,
        enabled: true,
        warning: None,
    },
    ChecklistDemoRow {
        group: "System",
        title: "Users",
        description: "Every account belongs to this group.",
        checked: true,
        enabled: false,
        warning: None,
    },
    ChecklistDemoRow {
        group: "System",
        title: "Remote login",
        description: "Turn on Remote Access in Sharing first.",
        checked: false,
        enabled: false,
        warning: None,
    },
    ChecklistDemoRow {
        group: "Devices",
        title: "Printers",
        description: "Can add and manage printers.",
        checked: false,
        enabled: true,
        warning: None,
    },
    ChecklistDemoRow {
        group: "Devices",
        title: "Virtual machines",
        description: "Can run virtual machines.",
        checked: true,
        enabled: true,
        warning: Some("Sign out to apply"),
    },
];

/// `components::checklist_row`: the rows of [`CHECKLIST_DEMO`],
/// toggled for real, one `grouped_list` per group.
/// A flush row drawn hovered, `rounded` or square.
fn flush_demo_row<'a>(title: &str, rounded: bool, theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::list_row_pressable_with(
        None,
        title,
        Some("highlighted: true"),
        primitives::icon(IconName::CaretRight, theme.sizing().icon_small, theme),
        Some(Message::Noop),
        components::PressableRowOptions {
            flush: true,
            rounded,
            highlighted: true,
            ..components::PressableRowOptions::default()
        },
        theme,
    )
}

fn flush_row_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Link Row in a Section",
        column![
            primitives::toggle(
                "Show the user list",
                Some("Accounts appear on the login screen"),
                true,
                |_| Message::Noop,
                theme,
            ),
            components::list_row_pressable_flush(
                None,
                "Login screen",
                Some("Wallpaper, clock and greeting"),
                primitives::icon(IconName::CaretRight, theme.sizing().icon_small, theme),
                Some(Message::Noop),
                theme,
            ),
            primitives::caption(
                "list_row_pressable_flush(leading, title, description, trailing, on_press, theme) — a pressable row among a section's own rows, outside a grouped_list: its title and trailing line up with the rows around it, its hover fill spreads into the section's padding",
                theme,
            ),
            components::list_row_with(
                None,
                "Fingerprint",
                Some("No reader on this computer"),
                primitives::caption("Unavailable", theme),
                components::RowOptions {
                    tone: components::RowTone::Disabled,
                    flush: true,
                    ..components::RowOptions::default()
                },
                theme,
            ),
            primitives::caption(
                "list_row_with(.., RowOptions { tone, selected, flush: true }, theme) — a static row (a page that can't open) aligned like the flush link row above, no hover",
                theme,
            ),
            components::list_row_with(
                None,
                components::RowTitle::new("Network proxy").prefix(
                    hyprnux_ui::icons::icon_text(IconName::Circle, 8.0)
                        .style(theme.text_style(theme.colors().accent)),
                    8.0,
                    theme.spacing().xs,
                ),
                Some("Changed from the default. The description keeps the column's left edge, under the dot, which stays on the title's line."),
                primitives::caption("Manual", theme),
                components::RowOptions {
                    flush: true,
                    ..components::RowOptions::default()
                },
                theme,
            ),
            primitives::caption(
                "RowTitle::new(title).prefix(element, width, gap) — an element on the title's line before its text; every list_row* takes it (a &str still works)",
                theme,
            ),
            row![
                iced::widget::container(primitives::heading(
                    "Administration",
                    primitives::HeadingLevel::Small,
                    theme
                ))
                .width(primitives::heading_width(
                    "Administration",
                    primitives::HeadingLevel::Small,
                    theme
                )),
                primitives::icon(IconName::Lock, theme.sizing().icon_small, theme),
            ]
            .spacing(theme.spacing().xs)
            .align_y(iced::Alignment::Center),
            primitives::caption(
                "heading_width(content, level, theme) — a heading sized to its text, so a padlock sits right after it",
                theme,
            ),
            flush_demo_row("Hovered, square", false, theme),
            flush_demo_row("Hovered, rounded", true, theme),
            primitives::caption(
                "list_row_pressable_with(.., PressableRowOptions { flush: true, rounded, highlighted: true, .. }, theme) — the hover fill drawn without a pointer (bench captures), square or concentric with the card's corners",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn caption_actions_bar_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let bar = |width: iced::Length| -> Element<'a, Message> {
        iced::widget::container(components::caption_actions_bar(
            primitives::caption("Applies to every account on this computer.", theme),
            vec![
                primitives::button(
                    "Undo changes",
                    primitives::ButtonVariant::Secondary,
                    Message::Noop,
                    theme,
                ),
                primitives::button(
                    "Save…",
                    primitives::ButtonVariant::Primary,
                    Message::Noop,
                    theme,
                ),
            ],
            theme,
        ))
        .width(width)
        .into()
    };
    components::section(
        "Caption and Actions Bar",
        column![
            bar(iced::Length::Fill),
            primitives::caption("Wide: one line, the actions flush right", theme),
            bar(iced::Length::Fixed(300.0)),
            primitives::caption("300 px: the caption above, the actions under it", theme),
            bar(iced::Length::Fixed(200.0)),
            primitives::caption("200 px: the actions stacked, Save last", theme),
            primitives::caption(
                "caption_actions_bar(caption, actions, theme) — folds instead of pushing its actions out of a narrow section",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn checklist_section<'a>(checklist: &[bool], theme: &HyprnuxTheme) -> Element<'a, Message> {
    let mut content = column![].spacing(theme.spacing().sm);
    let mut index = 0;
    while index < CHECKLIST_DEMO.len() {
        let group = CHECKLIST_DEMO[index].group;
        let mut rows = Vec::new();
        while index < CHECKLIST_DEMO.len() && CHECKLIST_DEMO[index].group == group {
            let row = &CHECKLIST_DEMO[index];
            let checked = checklist.get(index).copied().unwrap_or(row.checked);
            rows.push(components::checklist_row(
                row.title,
                Some(row.description),
                checked,
                row.enabled
                    .then_some(Message::ChecklistToggled(index, !checked)),
                row.warning
                    .map(|label| components::badge(label, SemanticColor::Warning, theme)),
                theme,
            ));
            index += 1;
        }
        content = content
            .push(components::group_header(group, theme))
            .push(components::grouped_list(rows, theme));
    }

    components::section(
        "Checklist Rows",
        content.push(primitives::caption(
            "checklist_row(title, description, checked, on_toggle, trailing, theme) in a grouped_list — \
             the whole row toggles (click, Enter, Space); on_toggle None disables it, the description \
             saying why; trailing is free for a badge",
            theme,
        )),
        theme,
    )
}

/// Maps a demo label to its icon — the 5 fixed labels
/// `ReorderableDemoState::default` seeds; falls back to a plain dot for a
/// label that isn't one of them (never happens today, but a match arm is
/// simpler than an `Option` nobody needs).
fn reorderable_demo_icon(label: &str) -> IconName {
    match label {
        "Clock" => IconName::Clock,
        "Workspaces" => IconName::SquaresFour,
        "Tray" => IconName::Tray,
        "Battery" => IconName::BatteryFull,
        "Network" => IconName::Network,
        _ => IconName::Circle,
    }
}

/// One row's content for [`reorderable_list_section`] — a plain icon +
/// label row, built fresh each call since `components::reorderable_list_with`
/// needs two independent copies (the in-place list and the floating drag
/// overlay — see that function's own doc for why).
fn reorderable_demo_row<'a>(label: &str, theme: &HyprnuxTheme) -> Element<'a, Message> {
    row![
        primitives::icon(
            reorderable_demo_icon(label),
            theme.sizing().icon_small,
            theme
        ),
        primitives::body(label, theme),
    ]
    .spacing(theme.spacing().xs)
    .align_y(iced::Alignment::Center)
    .into()
}

/// `components::reorderable_list_with`: drag-and-drop plus the
/// keyboard-accessible per-row move menu (`ReorderOptions::move_menu`) and
/// `on_item_press`.
fn reorderable_list_section<'a>(
    state: &ReorderableDemoState,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let items = state
        .items
        .iter()
        .map(|label| reorderable_demo_row(label, theme))
        .collect();
    let floating_items = state
        .items
        .iter()
        .map(|label| reorderable_demo_row(label, theme))
        .collect();

    let options = components::ReorderOptions {
        move_menu: Some(components::ReorderLabels {
            menu: "Move".into(),
            move_up: "Move up".into(),
            move_down: "Move down".into(),
            move_to_top: "Move to top".into(),
            move_to_bottom: "Move to bottom".into(),
        }),
        on_item_press: Some(Box::new(Message::ReorderItemPressed)),
        selected: state.selected,
    };

    let list = components::reorderable_list_with(
        items,
        floating_items,
        &state.drag,
        Message::ReorderDragStart,
        Message::ReorderDragMove,
        Message::ReorderDragOver,
        Message::ReorderDrop,
        Message::ReorderDragCancel,
        options,
        theme,
    );

    let pressed_label = state.last_pressed.as_deref().unwrap_or("(none yet)");

    components::section(
        "Reorderable List",
        column![
            list,
            primitives::caption(&format!("Pressed: {pressed_label}"), theme),
            primitives::caption(
                "reorderable_list_with(items, floating_items, drag_state, on_drag_start, \
                 on_drag_move, on_drag_over, on_drop, on_drag_cancel, options, theme) — drag \
                 the grip, or Tab to a row's move-menu trigger and press Enter/Space/ArrowDown \
                 for Move Up/Down/To Top/To Bottom; pressing a row's own background fires \
                 on_item_press",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

/// `group_header_disclosure`/`group_header_trailing`: a collapsible
/// group header vs. the static header shown while a group is filtered.
/// Real toggle state isn't wired here (this page's `view` takes no state of
/// its own for it) — "Apps" and "Windows" click through to `Message::Noop`,
/// same as the VPN row above; the point is the header/chevron treatment and
/// the equal-height guarantee between the two functions, not a live toggle.
fn disclosure_headers_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let windows_trailing = row![
        primitives::icon_colored(
            IconName::WarningCircle,
            theme.sizing().icon_small,
            SemanticColor::Warning,
            theme,
        ),
        primitives::caption_secondary("Some keys are used twice", theme),
    ]
    .spacing(theme.spacing().xxs)
    .align_y(iced::Alignment::Center);

    components::section(
        "Group Header (Disclosure)",
        column![
            components::group_header_disclosure("Apps", true, Message::Noop, None, theme),
            components::grouped_list(
                vec![
                    components::list_row(
                        Some(IconName::AppWindow),
                        "Terminal",
                        Some("SUPER+Return"),
                        primitives::caption("Bound", theme),
                        theme,
                    ),
                    components::list_row(
                        Some(IconName::Browser),
                        "Browser",
                        Some("SUPER+B"),
                        primitives::caption("Bound", theme),
                        theme,
                    ),
                ],
                theme,
            ),
            components::group_header_disclosure(
                "Windows",
                false,
                Message::Noop,
                Some(windows_trailing.into()),
                theme,
            ),
            components::group_header_trailing(
                "Search results",
                Some(primitives::caption_secondary("3 results", theme)),
                theme,
            ),
            primitives::caption(
                "group_header_disclosure(label, expanded, on_toggle, trailing, theme): Tab-focusable, \
                 Enter/Space toggles (not wired here). group_header_trailing(label, trailing, theme): the \
                 static header for a search state, same height and inset so swapping never jumps",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn badges_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Badges",
        column![
            row![
                components::badge("success", SemanticColor::Success, theme),
                components::badge("warning", SemanticColor::Warning, theme),
                components::badge("danger", SemanticColor::Danger, theme),
                components::badge("info", SemanticColor::Info, theme),
                components::badge("accent", SemanticColor::Accent, theme),
            ]
            .spacing(theme.spacing().sm)
            .align_y(iced::Alignment::Center),
            primitives::caption("badge(label, semantic_color, theme)", theme),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn status_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Status Indicators",
        column![
            row![
                components::status_indicator("Running", SemanticColor::Success, theme),
                components::status_indicator("Pending", SemanticColor::Warning, theme),
                components::status_indicator("Failed", SemanticColor::Danger, theme),
                components::status_indicator("Syncing", SemanticColor::Info, theme),
            ]
            .spacing(theme.spacing().lg),
            primitives::caption("status_indicator(label, semantic_color, theme)", theme),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// A stand-in profile photo for the avatar demos: a 3:2 (deliberately not
/// square, to show the Cover crop) sunset gradient with a sun disc,
/// generated so the showcase needs no image file. Built once at startup
/// and cloned into each view: a handle made in `view()` would get a new id
/// every frame, and iced would upload a new texture each time.
/// The Tile Grid demo's pictures: a file name and how the photo fills the
/// tile's well.
const TILE_DEMO: [(&str, iced::ContentFit); 5] = [
    ("sunrise.png", iced::ContentFit::Cover),
    ("sunrise-contain.png", iced::ContentFit::Contain),
    ("dunes.jpg", iced::ContentFit::Cover),
    ("harbour.webp", iced::ContentFit::Cover),
    (
        "a-very-long-file-name-that-gets-clipped.png",
        iced::ContentFit::Cover,
    ),
];

/// A picture tile's well, the way Settings' picture grid draws one.
fn picture_well<'a>(
    handle: Option<iced::widget::image::Handle>,
    fit: iced::ContentFit,
    dimmed: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    const HEIGHT: f32 = 96.0;
    let radius = theme.radii().small;
    let well = theme.colors().hover_overlay;
    let content: Element<'a, Message> = match handle {
        Some(handle) => iced::widget::image(handle)
            .width(iced::Length::Fill)
            .height(iced::Length::Fixed(HEIGHT))
            .content_fit(fit)
            .border_radius(radius)
            .opacity(if dimmed { 0.45_f32 } else { 1.0_f32 })
            .into(),
        None => iced::widget::Space::new().into(),
    };
    iced::widget::container(content)
        .width(iced::Length::Fill)
        .height(iced::Length::Fixed(HEIGHT))
        .center_x(iced::Length::Fill)
        .center_y(iced::Length::Fixed(HEIGHT))
        .style(move |_: &iced::Theme| iced::widget::container::Style {
            background: Some(well.into()),
            border: iced::Border {
                radius: radius.into(),
                ..iced::Border::default()
            },
            ..Default::default()
        })
        .into()
}

fn tile_grid_section<'a>(
    photo: &DemoPhoto,
    picked: usize,
    theme: &'a HyprnuxTheme,
) -> Element<'a, Message> {
    let options = components::TileGridOptions {
        min_tile_width: 150.0,
        max_columns: 4,
    };
    let tiles = |picked: Option<usize>| {
        TILE_DEMO
            .iter()
            .enumerate()
            .map(|(index, (name, fit))| {
                components::GridTile::new(
                    (index, Some(photo.handle.clone()), *fit),
                    *name,
                    picked == Some(index),
                )
            })
            .collect::<Vec<_>>()
    };
    let loading = (0..3)
        .map(|index| components::GridTile::new((index, None, iced::ContentFit::Cover), "", false))
        .collect();
    let preview =
        move |(_, handle, fit): &(usize, Option<iced::widget::image::Handle>, iced::ContentFit),
              dimmed: bool| picture_well(handle.clone(), *fit, dimmed, theme);
    components::section(
        "Tile Grid",
        column![
            components::tile_grid_with_focus(
                tiles(Some(picked)),
                options,
                preview,
                |(index, _, _)| Message::TilePicked(*index),
                Message::PageFocusMoved,
                theme,
            ),
            primitives::caption(
                "tile_grid(_with_focus)(tiles, TileGridOptions { min_tile_width, max_columns }, preview, on_select, [on_focus_moved,] theme) — arrows move between tiles and the page follows; the caller draws each tile's preview, the grid owns the columns, frame, caption, selection ring, hover and focus; palette_variant_grid is a mapping onto it",
                theme,
            ),
            components::tile_grid_disabled(tiles(Some(picked)), options, preview, theme),
            primitives::caption(
                "tile_grid_disabled — the preview is told to dim itself; no Tab stop",
                theme,
            ),
            components::tile_grid_placeholder(loading, options, preview, theme),
            primitives::caption(
                "tile_grid_placeholder — the grid's geometry while its items load",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

pub struct DemoPhoto {
    pub handle: iced::widget::image::Handle,
    pub width: u32,
    pub height: u32,
}

impl DemoPhoto {
    pub fn new() -> Self {
        let (width, height) = (960u32, 640u32);
        let unit = width as f32 / 192.0;
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let t = y as f32 / height as f32;
                let (dx, dy) = (x as f32 / unit - 96.0, y as f32 / unit - 70.0);
                let sun = (1.0 - ((dx * dx + dy * dy).sqrt() / 26.0)).clamp(0.0, 1.0);
                let r = 40.0 + 200.0 * t + 15.0 * sun;
                let g = 60.0 + 90.0 * t + 150.0 * sun;
                let b = 140.0 - 60.0 * t + 40.0 * sun;
                pixels.extend([
                    r.min(255.0) as u8,
                    g.min(255.0) as u8,
                    b.min(255.0) as u8,
                    255,
                ]);
            }
        }
        Self {
            handle: iced::widget::image::Handle::from_rgba(width, height, pixels),
            width,
            height,
        }
    }
}

fn avatar_section<'a>(photo: &DemoPhoto, theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Avatars",
        column![
            row![
                components::avatar("DU", 32.0, theme),
                components::avatar("HX", 40.0, theme),
                components::avatar("UI", 48.0, theme),
                components::avatar("★", 56.0, theme),
            ]
            .spacing(theme.spacing().md)
            .align_y(iced::Alignment::Center),
            primitives::caption("avatar(initials_or_icon, size, theme)", theme),
            row![
                components::avatar_image(Some(photo.handle.clone()), "DU", 32.0, theme),
                components::avatar_image(Some(photo.handle.clone()), "DU", 48.0, theme),
                components::avatar_image(Some(photo.handle.clone()), "DU", 64.0, theme),
                components::avatar_image(None, "DU", 64.0, theme),
            ]
            .spacing(theme.spacing().md)
            .align_y(iced::Alignment::Center),
            primitives::caption(
                "avatar_image(photo: Option<image::Handle>, initials, size, theme) — a round photo (Cover: a wide photo is cropped, not squashed); None falls back to the initials avatar",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// `components::app_icon_fallback`/`app_icon_loading`: the tile
/// that holds an app icon's place, one color per name.
fn app_icon_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let names = [
        "Firefox",
        "GIMP",
        "Inkscape",
        "Krita",
        "Thunderbird",
        "éditeur",
        "ωδή",
        "🎮 Games",
    ];
    let tiles = names.iter().fold(row![], |tiles, name| {
        tiles.push(components::app_icon_fallback(name, 48.0, theme))
    });
    components::section(
        "App Icon Tiles",
        column![
            tiles
                .spacing(theme.spacing().md)
                .align_y(iced::Alignment::Center)
                .wrap(),
            primitives::caption(
                "app_icon_fallback(name, size, theme) — the name's first letter (one grapheme, upper case) on a color picked by a hash of the name, darkened until the letter reaches the contrast target; corner = app_icon_radius(size)",
                theme,
            ),
            row![
                components::app_icon_fallback("Blender", 32.0, theme),
                components::app_icon_fallback("Blender", 48.0, theme),
                components::app_icon_fallback("Blender", 64.0, theme),
                components::app_icon_loading(64.0, theme),
                components::app_icon_fallback("", 64.0, theme),
            ]
            .spacing(theme.spacing().md)
            .align_y(iced::Alignment::Center),
            primitives::caption(
                "32 / 48 / 64 px, then app_icon_loading(size, theme) while an icon loads, and a name with no letter",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// `components::image_cropper`, cropping the demo photo for real,
/// with the avatar its region gives beside it.
fn image_cropper_section<'a>(
    photo: &DemoPhoto,
    crop: &components::ImageCrop,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let region = crop.region();
    let preview = |size: f32| {
        iced::widget::image(photo.handle.clone())
            .crop(region)
            .width(size)
            .height(size)
            .border_radius(size / 2.0)
    };
    components::section(
        "Image Cropper",
        column![
            row![
                components::image_cropper(
                    &photo.handle,
                    crop,
                    240.0,
                    Message::CropperEvent,
                    theme,
                ),
                column![
                    row![preview(64.0), preview(32.0)]
                        .spacing(theme.spacing().md)
                        .align_y(iced::Alignment::Center),
                    primitives::caption(
                        &format!(
                            "region: {}×{} at ({}, {}) of {}×{}",
                            region.width,
                            region.height,
                            region.x,
                            region.y,
                            photo.width,
                            photo.height
                        ),
                        theme,
                    ),
                ]
                .spacing(theme.spacing().sm),
            ]
            .spacing(theme.spacing().lg),
            primitives::caption(
                "image_cropper(photo, &crop, side, on_event, theme) + ImageCrop::update(event) — \
                 drag to move, wheel or slider to zoom, arrows and +/- once focused; \
                 ImageCrop::region() is the square to save, in source pixels",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn empty_state_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Empty State",
        column![
            components::empty_state(
                IconName::Package,
                "No droplets found",
                "Add a repository to discover available droplets for your hardware.",
                Some(primitives::button(
                    "Add Repository",
                    primitives::ButtonVariant::Primary,
                    Message::Noop,
                    theme,
                )),
                theme,
            ),
            primitives::caption(
                "empty_state(icon, message, description, action?, theme): no panel, \
                 every line centered",
                theme
            ),
            components::empty_state_framed(
                IconName::Monitor,
                "No display to arrange",
                "Connect a second screen to place the two side by side.",
                None,
                theme,
            ),
            primitives::caption(
                "empty_state_framed(…): the same on a Base panel, for an area whose bounds \
                 must show",
                theme
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}
