mod cli;
mod pages;

use iced::{Element, Subscription, Task, Theme};

use hyprnux_ui::appearance::{self, resolve_override, Appearance, ColorScheme};
use hyprnux_ui::chrome;
use hyprnux_ui::components::{self, NavStyle, ShellComposition};
use hyprnux_ui::icons::{self, IconName};
use hyprnux_ui::primitives;
use hyprnux_ui::theme::{GlassIntensity, HyprnuxTheme, TextLegibility, TitleScaling};

use cli::CliArgs;

/// QA-only stderr sink for `log::info!`/`log::warn!` (see the vendored
/// `iced_wgpu`'s `PATCH.md`, "Surface format modes"). Nothing else in this
/// crate installs a `log` backend, so without it `iced_wgpu`'s vendored
/// `window::compositor::Compositor::request` logs (available/selected
/// surface formats, alpha modes, which `HYPRNUX_SURFACE_FORMAT` mode
/// picked) would go nowhere whatever `RUST_LOG` says. Always installed, at `Info`
/// level: this is example/QA code, never shipped, and the showcase is
/// exactly where someone runs an `HYPRNUX_SURFACE_FORMAT` A/B and wants to
/// see the negotiation result.
struct StderrLogger;

impl log::Log for StderrLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= log::Level::Info
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            eprintln!(
                "[{level}] {target}: {args}",
                level = record.level(),
                target = record.target(),
                args = record.args()
            );
        }
    }

    fn flush(&self) {}
}

fn main() -> iced::Result {
    hyprnux_ui::allow_compositor();
    // See `StderrLogger`'s doc. `set_boxed_logger` only fails if a logger
    // is already installed (never true here, since nothing else in this
    // binary installs one) — ignored rather than unwrapped so a future
    // caller that *does* install its own logger first doesn't crash this
    // one just for losing the race.
    let _ = log::set_boxed_logger(Box::new(StderrLogger))
        .map(|()| log::set_max_level(log::LevelFilter::Info));

    // Parsed before iced runs — an unknown flag or bad value exits(2) with
    // usage on stderr, per the showcase's QA-flags contract.
    let args = match CliArgs::parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}");
            eprintln!("{}", CliArgs::usage());
            std::process::exit(2);
        }
    };

    // Safety: called before any threads are spawned
    unsafe { std::env::set_var("WAYLAND_APP_ID", "hyprnux-ui-showcase") };

    // `--surface-format fp16|8bit|10bit` — see
    // `CliArgs::surface_format`'s doc and
    // `vendor/iced_wgpu-0.14.0/PATCH.md`'s "Surface format modes". Must be
    // set before `iced::daemon` below creates the `Compositor` that reads
    // it (`window::compositor::surface_format_mode`, read once at
    // negotiation time), same ordering constraint as `WAYLAND_APP_ID` above.
    if let Some(surface_format) = args.surface_format {
        // Safety: called before any threads are spawned
        unsafe { std::env::set_var("HYPRNUX_SURFACE_FORMAT", surface_format.env_value()) };
    }

    // `--daynight-now <ISO-8601 UTC>` (QA only — see
    // `CliArgs::daynight_now`'s doc): read by
    // `appearance::system_theme::{one_shot,system_color_scheme_subscription}`
    // in place of the real clock, so a bench can screenshot both the
    // dark-window and light-window resolution deterministically. Same
    // ordering constraint as `WAYLAND_APP_ID`/`HYPRNUX_SURFACE_FORMAT`
    // above (set before anything reads it).
    if let Some(daynight_now) = &args.daynight_now {
        // Safety: called before any threads are spawned
        unsafe { std::env::set_var("HYPRNUX_DAYNIGHT_NOW", daynight_now) };
    }

    // `--palette-file <PATH>` (QA only — see `CliArgs::palette_file`'s
    // doc): read by `appearance::palette::load_palette` in place of the real
    // `$XDG_STATE_HOME/hyprnux/palette.json`. Same ordering constraint as
    // the env vars above; `resolve_and_apply` is what forces
    // `colorScheme.source` to `Wallpaper` for the run, since that's a
    // regular `Appearance` field, not an env var.
    if let Some(palette_file) = &args.palette_file {
        // Safety: called before any threads are spawned
        unsafe { std::env::set_var("HYPRNUX_PALETTE_FILE", palette_file) };
    }

    // `appearance::palette::load_previews`' own `HYPRNUX_PALETTE_BIN`
    // override (see that function's doc) — a dev-convenience default only,
    // never overriding an already-set value (a real install, or a caller
    // that wants a specific binary, wins outright). Points at a sibling
    // `hyprnux-palette` release build relative to this crate's own package
    // dir, so `cargo run --example showcase` finds it without the user
    // having installed anything on `$PATH` — only when that file actually
    // exists (a fresh checkout that hasn't built `hyprnux-palette` yet
    // falls through to plain `$PATH` resolution, which then degrades to
    // "previews unavailable" exactly like a real machine without the
    // binary installed).
    if std::env::var_os("HYPRNUX_PALETTE_BIN").is_none() {
        let sibling_release_binary = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../hyprnux-palette/target/release/hyprnux-palette");
        if sibling_release_binary.exists() {
            // Safety: called before any threads are spawned
            unsafe { std::env::set_var("HYPRNUX_PALETTE_BIN", &sibling_release_binary) };
        }
    }

    let mut app = iced::daemon(
        move || ShowcaseApp::new(args.clone()),
        ShowcaseApp::update,
        ShowcaseApp::view,
    )
    .title(ShowcaseApp::title)
    .theme(ShowcaseApp::theme)
    .subscription(ShowcaseApp::subscription)
    // Loaded before the first frame, like hyprnux-settings: a `font::load`
    // task lands a few frames in, and a Phosphor glyph a checkbox drew
    // before it stays wrong for as long as it's on screen (iced's text
    // cache never re-shapes a live entry), so the page shown at startup
    // showed a stray icon in place of its check marks.
    .font(icons::PHOSPHOR_FONT_BYTES)
    // MUST stay `false`: `iced_wgpu` 0.14.0's MSAA resolve path
    // (`triangle::msaa`) drops all but a trailing subset of the
    // `canvas`-produced mesh geometry whenever more than one canvas-backed
    // widget paints in the same frame — shown by toggling this flag
    // alone: every `ChromeGlyphCanvas` glyph in the Window Chrome
    // page's "Chrome styles" board (and every `circular_progress` ring
    // beyond the last two on the Indicators page) vanished with `true`
    // and came back with `false`, bounds/positions unchanged either way.
    // Root cause is upstream in iced_wgpu's MSAA triangle pipeline, not in
    // this crate's canvas usage. Re-enable only after confirming upstream
    // has fixed multi-mesh MSAA compositing. Same drop hits `Shader`
    // primitives too: the backdrop-glass demo (Liquid Glass page) paints
    // several per frame, another reason this stays off crate-wide rather
    // than per-page.
    .antialiasing(false);
    // Every embedded face (the whole DM Sans family, JetBrains Mono), same reason.
    for face in hyprnux_ui::fonts::EMBEDDED {
        app = app.font(face);
    }
    app.run()
}

#[derive(Debug, Clone)]
pub enum Message {
    NavigateTo(Page),
    ToggleTheme,
    ToggleBlur,
    ToggleGlass,
    ToggleIncreaseContrast,
    CycleGlassIntensity,
    CycleTextLegibility,

    // Window controls (legacy 4-message wrapper demo, §see title_bar())
    DragWindow,
    CloseWindow,
    MinimizeWindow,
    MaximizeWindow,

    // The window's own controls, wired through `chrome::Controller`.
    Chrome(chrome::Msg),
    /// An edge/corner of `resize_frame` was pressed — forwarded straight
    /// to `iced::window::drag_resize`, only while floating.
    ResizeWindow(iced::window::Direction),

    ThemeSignaled,

    /// Tab/Shift+Tab, from `components::focus::navigation()` — see its
    /// wiring in `subscription()`/`update()`.
    FocusNav(components::FocusDirection),
    /// The Buttons page's "Focus it" button: focuses the `button_with_icon_with_id` demo.
    FocusIdButton,

    /// The `designSystem` cascade reloaded (initial load, or a live edit
    /// picked up by the inotify watcher). CLI flags still win over
    /// whatever this carries — see `ShowcaseApp::apply_appearance`.
    // Boxed: `Appearance` is past clippy's `large_enum_variant` threshold
    // (its glass looks alone hold four `HashMap`s).
    AppearanceChanged(Box<Appearance>),
    /// The day/night resolution changed (a real sunrise/sunset or
    /// custom-time transition, or a `themeSchedule`/timezone change) —
    /// resolves `Appearance::theme: ThemeMode::System`, unless overridden
    /// by `--theme`.
    SystemColorSchemeChanged(ColorScheme),

    // Interactive state for demos
    TextFieldChanged(String),
    /// The Inputs page's `text_field_cut` demo.
    PathFieldChanged(String),
    /// The Inputs page's `text_editor_field` demos: the normal
    /// one and the invalid one.
    EditorAction(iced::widget::text_editor::Action),
    EditorInvalidAction(iced::widget::text_editor::Action),
    SearchFieldChanged(String),
    ClearSearch,
    /// The inputs page's "focus the search field" button.
    FocusSearchField,
    /// The catalog page's grid moved the focus to a card.
    CatalogFocusMoved(iced::Rectangle),
    /// The Media page's gallery: open, step, close.
    GalleryOpen(usize),
    GalleryStep(components::GalleryStep),
    GalleryClose,
    /// The Media page's heroes: hero `.0` shows slide `.1`.
    HeroShow(usize, usize),
    /// A grid on the current page moved the focus.
    PageFocusMoved(iced::Rectangle),
    /// The catalog page's "remember" button: read the page's scroll,
    /// answered by `CatalogScrollRead`.
    CatalogRememberScroll,
    CatalogScrollRead(Option<iced::widget::scrollable::AbsoluteOffset>),
    /// Scroll the catalog page back to the remembered offset.
    CatalogRestoreScroll,
    /// Scroll the page and the Shelf to the Shelf's last card, without
    /// moving the focus.
    CatalogShowShelfEnd,
    SearchFieldKey(hyprnux_ui::primitives::SearchFieldKey),
    IconSearchChanged(String),
    ClearIconSearch,
    /// The Icons page's live "Library Picker".
    IconLibrary(components::IconLibraryPickerEvent),
    /// The Icons page's disabled "Library Picker" (it only scrolls).
    IconLibraryDisabled(components::IconLibraryPickerEvent),
    PasswordFieldChanged(String),
    PasswordRevealToggled,
    /// `pages::inputs::scroll_anchor_section`'s demo button — scrolls the
    /// Inputs page's `page_with` frame down to its
    /// Password Field section, via `pages::inputs::scroll_id()`.
    ScrollToInputsPasswordSection,
    ChipSelected(usize),
    /// A filter chip of `pages::selection::FILTERS` taken away.
    FilterChipRemoved(usize),
    /// The add chip: puts back the first filter not shown.
    FilterChipAdded,
    SegmentSelected(usize),
    /// The Buttons page's secondary-button style selector.
    SecondaryButtonStyle(hyprnux_ui::appearance::SecondaryButtonStyle),
    CheckboxToggled(bool),
    RadioSelected(usize),
    RadioSelectedHorizontal(usize),
    ProgressValue(f32),
    /// A row was chosen in the `components::menu_button` demo — see the
    /// Selection page's "Menu Button" section.
    MenuButtonSelected(&'static str),
    /// The Selection page's sort menu: an index into `pages::selection::SORTS`.
    SortChosen(usize),

    // Reorderable List demo — Data Display page's "Reorderable
    // List" section, `pages::data_display::ReorderableDemoState`.
    ReorderDragStart(usize),
    ReorderDragMove(iced::Point),
    ReorderDragOver(usize),
    ReorderDrop(usize, usize),
    ReorderDragCancel,
    /// `ReorderOptions::on_item_press` — a row's own background was
    /// pressed (not the grip, not the move menu).
    ReorderItemPressed(usize),
    /// A checklist row (Data Display page) was toggled: its index in
    /// `pages::data_display::CHECKLIST_DEMO` and its new value.
    ChecklistToggled(usize, bool),
    /// A tile of the Tile Grid demo (Data Display page) was picked.
    TilePicked(usize),
    /// The Library page's collection picker chose collection N.
    LibraryCollection(usize),
    /// A picture of the Library page's grid was picked.
    LibraryPicked(usize),
    /// The Data Display page's Virtual Grid scrolled.
    VirtualScrolled(iced::widget::scrollable::Viewport),
    /// The Virtual Grid's item count (back to the top).
    VirtualCount(usize),
    /// The Virtual Grid as a list (`true`) or a grid.
    VirtualList(bool),
    /// A Secret Field changed (it carries nothing: the input holds it).
    SecretEdited,
    /// The Secret Field's eye.
    SecretRevealToggled,
    /// The Secret Field refused a keystroke: full.
    SecretFull,
    /// The Image Cropper demo (Data Display page).
    CropperEvent(components::CropEvent),
    /// What the Log View demo reported (Data Display page).
    LogViewEvent(components::LogViewEvent),
    /// The Log View demo's "Add line" button.
    LogAddLine,

    DismissAlert,
    ShowDialog,
    CloseDialog,
    ConfirmDialog,
    /// Opens the Feedback page's `components::modal_overlay` demo — see
    /// `--open-modal`.
    ShowModalDemo,
    /// Fired by clicking outside the modal's dialog, pressing `Escape`, or
    /// the dialog's own Cancel button.
    CloseModalDemo,
    /// Opens the Feedback page's Rename… dialog, whose field takes the
    /// focus on open.
    ShowFieldModal,
    FieldModalEdited(String),
    /// Cancel, Rename, Enter, Escape or a click on the scrim.
    CloseFieldModal,
    /// The Feedback page's `components::popover_panel` demo opening or
    /// closing — see `--open-panel`.
    PanelOpen(bool),
    /// The demo panel's two switches.
    PanelFree(bool),
    PanelHideInstalled(bool),
    /// The demo panel's Reset: both switches off.
    PanelReset,
    /// The Feedback page's `components::results_panel` demo: the query
    /// typed, a key its field reported, a click beside the panel or
    /// Escape, a result opened.
    ResultsQuery(String),
    ResultsKey(hyprnux_ui::primitives::SearchFieldKey),
    ResultsDismiss,
    ResultsOpened(usize),
    /// Opens the Feedback page's `components::side_sheet` demo — see
    /// `--open-side-sheet`.
    ShowSideSheet,
    /// Escape, a backdrop click or the sheet's own × / Cancel / Save.
    CloseSideSheet,
    /// The demo sheet's "Show seconds" switch.
    SideSheetSeconds(bool),
    /// The demo sheet's "24-hour clock" switch.
    SideSheetTwentyFour(bool),
    /// The demo sheet's date-format pick list.
    SideSheetFormat(String),
    /// The demo sheet's "Show date" switch.
    SideSheetDate(bool),
    /// The demo sheet's bare "Audio devices" / "Printers" toggles.
    SideSheetAudio(bool),
    SideSheetPrinters(bool),
    /// The demo sheet's font-size slider.
    SideSheetFontSize(f64),
    Noop,

    // Form controls demo
    ToggleChanged(bool),
    SliderChanged(f64),
    /// `primitives::slider_with_release`'s `on_release` — the Form
    /// Controls page's "Slider" section demo.
    /// Carries no value (mirrors `iced_widget::slider`'s own
    /// `on_release: Message`): `update()` copies the already-current
    /// `slider_value` into `slider_released_value`.
    SliderReleased,
    /// A "Slider and Field" demo row (Form Controls page): its index and event.
    SliderField(usize, components::SliderFieldEvent),
    DropdownSelected(String),
    /// Form Controls page's "Pick List / Dropdown" section's long-label
    /// overflow demo.
    LongLabelSelected(String),
    /// Form Controls page's "Select" section — see `pages::form_controls::
    /// view`'s doc.
    SelectShortChosen(String),
    SelectLongChosen(String),
    SelectPlaceholderChosen(String),
    SelectBusyChosen(String),
    NumberChanged(f64),
    /// Form Controls page's "Time Field" section — see
    /// `pages::form_controls::FormControlsState`'s own field docs for what
    /// each of the three demos shows.
    TimeField24hChanged((u8, u8)),
    TimeField12hChanged((u8, u8)),
    TimeFieldNoneChanged((u8, u8)),
    /// `--time-field-select`'s own `primitives::time_field_select` `Task`
    /// resolved — `true` iff it actually found and selected its target
    /// instance this attempt (see that function's own doc). Only observed
    /// for diagnostics: `update()` does not stop the retry on `true` (see
    /// `TIME_FIELD_SELECT_RETRY_TICKS`'s own doc for why), only on the tick
    /// cap.
    TimeFieldSelectResult(bool),
    ColorChanged(String),
    ListItemChanged(usize, String),
    ListItemAdded,
    ListItemRemoved(usize),
    StatusListItemChanged(usize, String),
    StatusListItemAdded,
    StatusListItemRemoved(usize),
    AccordionToggle(usize),
    DisclosureToggled,
    DisclosureGroupToggle(usize),
    NoOp,

    // Kitchen Sink demo
    KitchenSinkToggle(bool),
    KitchenSinkFontSelected(String),
    KitchenSinkRoundness(f32),
    KitchenSinkCycleColor,

    /// Fonts page's "Taille du texte" row —
    /// fired by both `--text-size-control` variants
    /// (`stepped_slider`'s `on_change` and `segmented_control`'s
    /// `on_press`). Updates only `pages::fonts::FontsState` — see that
    /// page's own doc for why it never touches this showcase's real
    /// `textScale`.
    FontsTextSizeChanged(f64),

    /// Fonts page's "Police du texte" `components::option_picker` demo —
    /// forwarded to `pages::fonts::
    /// update_text_font_picker`, the pure `option_picker::update` reducer.
    /// Never touches this showcase's real `fontFamily` — same "page-local
    /// demo state" convention as `FontsTextSizeChanged`.
    FontsTextFontPicker(hyprnux_ui::components::OptionPickerEvent),
    /// The Selection page's option picker with icons.
    IconPicker(hyprnux_ui::components::OptionPickerEvent),
    /// Same as [`Self::FontsTextFontPicker`], for the "Police à largeur
    /// fixe" picker.
    FontsMonoFontPicker(hyprnux_ui::components::OptionPickerEvent),

    /// See `ShowcaseApp::pending_scroll_offset`'s doc.
    ScrollTick,

    /// A `primitives::spinner_ticks()` frame — advances `spinner_angle` by
    /// a fixed step. Only subscribed while a page showing
    /// `spinner_animated` is active (see `subscription()`).
    SpinnerTick,

    /// A click, drag or selection in the Text page's `code_block`.
    CodeBlock(components::CodeBlockAction),
    /// The Text page's `code_block` copy button: the whole code.
    CodeCopied(String),

    /// `hyprnux_ui::subsurface::capability_changed()` fired — the
    /// compositor-glass path just became available (or stopped being),
    /// most commonly once, the first frame a `glass_item` anywhere in this
    /// window successfully connects. Drives the Glass Items page's status
    /// line (see `pages::glass_items::status_line`), replacing a stale
    /// `view()`-time read of `is_compositor_active()` that could only ever
    /// see whatever was true *before* that same frame's own `glass_item`s
    /// had a chance to connect.
    GlassCapabilityChanged(bool),
    /// `hyprnux_ui::hyprland::compositor_glass()`: whether hyprglass draws
    /// glass behind this window, again on map and after a config reload.
    CompositorGlass(bool),

    /// Shortcuts page's `components::shortcut_field` demo —
    /// forwarded to `pages::shortcuts::update_shortcut_field`, the pure
    /// reducer for row `usize`'s `ShortcutFieldEvent`. Same "page owns its
    /// own pure reducer" shape as `Message::FontsTextFontPicker`.
    ShortcutField(usize, pages::shortcuts::ShortcutFieldEvent),

    /// The menu service's reports, for `AppMenus::update`.
    AppMenu(hyprnux_ui::app_menu::Event),
    /// A row of the App Menus page's sample menus.
    AppMenusDemo(pages::app_menus::Action),

    /// `iced::window::close_events()` fired for `id` — some window closed,
    /// either via its chrome close button or externally (`hyprctl dispatch
    /// closewindow`, `Super+Q`). `iced::daemon` mode has no window of its
    /// own and no implicit "last window closed" exit, unlike the classic
    /// `Application` builder's `exit_on_close_request` (see
    /// `iced-0.14.0/src/application.rs`) — without this, closing this
    /// showcase's only window would leave the process running forever with
    /// no window to show for it. `update()` only acts when `id` is
    /// `self.window_id` — this app only ever opens the one window, but the
    /// check documents the intent rather than assuming it.
    WindowClosed(iced::window::Id),

    /// `--qa-close-after N` elapsed — see that flag's doc (`cli.rs`).
    QaClose,

    /// The Color Scheme page's startup `appearance::palette::load_previews`
    /// `Task` resolved — `None` when the `hyprnux-palette` binary
    /// couldn't be found/run or its output didn't parse (see that
    /// function's own doc); `pages::color_scheme::ColorSchemeState` shows a
    /// caption either way, distinguishing "still loading" (nothing
    /// received yet) from this.
    PalettePreviewsLoaded(Option<hyprnux_ui::appearance::PalettePreviews>),
    /// A tile was clicked (or activated via Enter/Space while focused) in
    /// the Color Scheme page's `components::palette_variant_grid` demo —
    /// page-local state only, per that component's own doc: it never
    /// writes `colorScheme.variant`.
    PaletteVariantSelected(hyprnux_ui::appearance::ColorSchemeVariant),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Tokens,
    Text,
    Buttons,
    Icons,
    Inputs,
    Selection,
    Indicators,
    Dividers,
    Surfaces,
    DataDisplay,
    Layout,
    Feedback,
    Focus,
    Fonts,
    WindowChrome,
    LiquidGlass,
    GlassItems,
    GlassPresets,
    Aspects,
    FormControls,
    Navigation,
    KitchenSink,
    Shortcuts,
    AppMenus,
    ColorScheme,
    Catalog,
    Media,
    Library,
    Fingerprint,
    SettingsDomains,
    SettingsDomainsInside,
}

impl Page {
    fn all() -> Vec<(IconName, &'static str, Page)> {
        vec![
            (IconName::Palette, "Tokens", Page::Tokens),
            (IconName::TextAa, "Text", Page::Text),
            (IconName::CursorClick, "Buttons", Page::Buttons),
            (IconName::Star, "Icons", Page::Icons),
            (IconName::TextT, "Inputs", Page::Inputs),
            (IconName::CheckSquare, "Selection", Page::Selection),
            (IconName::CircleNotch, "Indicators", Page::Indicators),
            (IconName::Minus, "Dividers", Page::Dividers),
            (IconName::Square, "Surfaces", Page::Surfaces),
            (IconName::Table, "Data Display", Page::DataDisplay),
            (IconName::Layout, "Layout", Page::Layout),
            (IconName::Bell, "Feedback", Page::Feedback),
            (IconName::Keyboard, "Focus", Page::Focus),
            (IconName::TextAUnderline, "Fonts", Page::Fonts),
            (IconName::AppWindow, "Window Chrome", Page::WindowChrome),
            (IconName::Drop, "Liquid Glass", Page::LiquidGlass),
            (IconName::Sparkle, "Glass Items", Page::GlassItems),
            (IconName::Drop, "Glass Presets", Page::GlassPresets),
            (IconName::Cards, "Aspects", Page::Aspects),
            (IconName::Sliders, "Form Controls", Page::FormControls),
            (IconName::CaretRight, "Navigation", Page::Navigation),
            (IconName::Cookie, "Kitchen Sink", Page::KitchenSink),
            (IconName::Command, "Shortcuts", Page::Shortcuts),
            (IconName::ListBullets, "App Menus", Page::AppMenus),
            (IconName::Swatches, "Color Scheme", Page::ColorScheme),
            (IconName::Storefront, "Catalog", Page::Catalog),
            (IconName::Image, "Media", Page::Media),
            (IconName::Images, "Library", Page::Library),
            (IconName::Fingerprint, "Fingerprint", Page::Fingerprint),
            (
                IconName::SquaresFour,
                "Settings Domains",
                Page::SettingsDomains,
            ),
            (
                IconName::Sidebar,
                "Settings Domains Inside",
                Page::SettingsDomainsInside,
            ),
        ]
    }

    fn title(&self) -> &'static str {
        match self {
            Page::Tokens => "Design Tokens",
            Page::Text => "Text Primitives",
            Page::Buttons => "Button Primitives",
            Page::Icons => "Icon System",
            Page::Inputs => "Input Primitives",
            Page::Selection => "Selection Primitives",
            Page::Indicators => "Indicators",
            Page::Dividers => "Dividers",
            Page::Surfaces => "Surfaces",
            Page::DataDisplay => "Data Display",
            Page::Layout => "Layout Components",
            Page::Feedback => "Feedback",
            Page::Focus => "Focus & Keyboard",
            Page::Fonts => "Fonts",
            Page::WindowChrome => "Window Chrome",
            Page::LiquidGlass => "Liquid Glass",
            Page::GlassItems => "Glass Items",
            Page::GlassPresets => "Glass Presets",
            Page::Aspects => "Aspects",
            Page::FormControls => "Form Controls",
            Page::Navigation => "Navigation",
            Page::KitchenSink => "Kitchen Sink",
            Page::Shortcuts => "Shortcuts",
            Page::AppMenus => "App Menus",
            Page::ColorScheme => "Color Scheme",
            Page::Catalog => "Catalog",
            Page::Media => "Media",
            Page::Library => "Wallpaper Library",
            Page::Fingerprint => "Fingerprint Enrollment",
            Page::SettingsDomains => "Settings Domains",
            Page::SettingsDomainsInside => "Settings Domains Inside",
        }
    }

    /// Lowercase, hyphenated slug used by `--page` (e.g. `window-chrome`).
    fn slug(&self) -> &'static str {
        match self {
            Page::Tokens => "tokens",
            Page::Text => "text",
            Page::Buttons => "buttons",
            Page::Icons => "icons",
            Page::Inputs => "inputs",
            Page::Selection => "selection",
            Page::Indicators => "indicators",
            Page::Dividers => "dividers",
            Page::Surfaces => "surfaces",
            Page::DataDisplay => "data-display",
            Page::Layout => "layout",
            Page::Feedback => "feedback",
            Page::Focus => "focus",
            Page::Fonts => "fonts",
            Page::WindowChrome => "window-chrome",
            Page::LiquidGlass => "liquid-glass",
            Page::GlassItems => "glass-items",
            Page::GlassPresets => "glass-presets",
            Page::Aspects => "aspects",
            Page::FormControls => "form-controls",
            Page::Navigation => "navigation",
            Page::KitchenSink => "kitchen-sink",
            Page::Shortcuts => "shortcuts",
            Page::AppMenus => "app-menus",
            Page::ColorScheme => "color-scheme",
            Page::Catalog => "catalog",
            Page::Media => "media",
            Page::Library => "library",
            Page::Fingerprint => "fingerprint",
            Page::SettingsDomains => "settings-domains",
            Page::SettingsDomainsInside => "settings-domains-inside",
        }
    }

    /// Pages dense enough (wide mockups, tables, grids) to want the full
    /// column width instead of the `Reading` (960px) clamp — demonstrates
    /// `PageOptions::wide`.
    fn is_wide(&self) -> bool {
        matches!(self, Page::Layout)
    }

    fn from_slug(slug: &str) -> Option<Page> {
        Page::all()
            .into_iter()
            .map(|(_, _, page)| page)
            .find(|page| page.slug() == slug)
    }
}

/// Sidebar-toggle/demo-control overrides layered on top of the config
/// cascade — set only by this app's own interactive controls
/// (`ToggleTheme`/`ToggleBlur`/`ToggleGlass`/`ToggleIncreaseContrast`/
/// `CycleGlassIntensity`/`CycleTextLegibility` in the sidebar, `KitchenSinkRoundness` on the
/// Kitchen Sink page), never by `resolve_and_apply`'s cascade application
/// itself. See [`appearance::resolve_override`]'s doc: without this layer,
/// every `AppearanceChanged`/`SystemColorSchemeChanged` reload would
/// rebuild the theme from the cascade + CLI flags alone, silently
/// discarding whatever the user had just clicked or dragged. `None` in any
/// field means "the user hasn't touched
/// this axis this session" — `resolve_and_apply` then falls through to the
/// CLI flag (if any) or the cascade. Session-only by design (never
/// persisted) — this is a QA tool, not a settings app; contrast
/// `hyprnux-settings`' own `ToggleTheme`, which writes `designSystem.theme`
/// through its `ConfigStore` instead, so it persists like every other
/// Design System control.
#[derive(Debug, Clone, Default)]
struct SessionOverrides {
    dark: Option<bool>,
    blur: Option<bool>,
    glass: Option<bool>,
    glass_intensity: Option<GlassIntensity>,
    increase_contrast: Option<bool>,
    roundness: Option<f32>,
    text_legibility: Option<TextLegibility>,
    /// The Buttons page's secondary-button style selector.
    secondary_button: Option<hyprnux_ui::appearance::SecondaryButtonStyle>,
    /// `HyprnuxTheme::set_accent` override (`"#rrggbb"`) — no sidebar
    /// swatch-picker sets this yet (this QA tool has none), but it keeps
    /// the same CLI > session > cascade precedence as every other axis
    /// here, ready for one. The one field that isn't `Copy`, so this struct
    /// isn't `Copy` (nothing reads/writes it as a whole value — every call
    /// site only touches one field at a time).
    accent: Option<String>,
    /// `Appearance::fonts.scale`/`.family`/`.mono`/`.small`/`.menu`/
    /// `.window_title` overrides — same "no sidebar
    /// control yet, ready for one" rationale as `accent` above.
    text_scale: Option<f32>,
    font: Option<String>,
    font_mono: Option<String>,
    font_small: Option<String>,
    font_menu: Option<String>,
    font_window_title: Option<String>,
    /// `HyprnuxTheme::set_title_scaling` override — see [`CliArgs::
    /// title_scaling`]'s doc for why this has no cascade layer below it.
    title_scaling: Option<TitleScaling>,
}

pub struct ShowcaseApp {
    window_id: iced::window::Id,
    current_page: Page,
    hyprnux_theme: HyprnuxTheme,
    /// `fonts::installed_families()`'s boot-time
    /// snapshot for the Tokens page's "Fonts" section — see
    /// [`pages::tokens::FontCatalogSummary`]'s doc for why this is computed
    /// once here rather than in that page's own `view()`.
    font_catalog: pages::tokens::FontCatalogSummary,
    /// `fonts::installed_families()`/`fonts::
    /// family()`'s boot-time snapshot for the Fonts page's two
    /// `option_picker` demos — see `pages::fonts::FontPickerCatalog`'s doc
    /// for why this is computed once here rather than in that page's own
    /// `view()`.
    font_picker_catalog: pages::fonts::FontPickerCatalog,
    show_dialog: bool,
    /// Feedback page's `components::modal_overlay` demo — see
    /// `Message::ShowModalDemo`/`--open-modal`.
    show_modal_demo: bool,
    /// The Rename… dialog's field, while it is open.
    field_modal: Option<String>,
    /// Latest value from `hyprnux_ui::subsurface::capability_changed()` —
    /// see `Message::GlassCapabilityChanged`'s doc. Seeded from
    /// `is_compositor_active()`'s own (possibly-stale) read at startup;
    /// the subscription corrects it the moment a real connection succeeds.
    glass_compositor_active: bool,
    /// Whether hyprglass draws glass behind this window — the cascade
    /// layer of the blur axis in `resolve_and_apply`. Seeded from
    /// `hyprland::has_compositor_blur()` at startup, then kept by
    /// `Message::CompositorGlass`.
    compositor_glass: bool,
    /// Real window-chrome state controller (floating/pinned/fullscreen,
    /// backend detection, dispatch) — shared mechanism with
    /// `hyprnux-droplet-gui`/`hyprnux-settings`.
    controller: chrome::Controller,

    /// QA-flag overrides, re-applied on top of `appearance`/`system_scheme`
    /// after every cascade reload and every system-theme change — see
    /// `resolve_and_apply` and its precedence doc (CLI > session override >
    /// user config > `/etc` > default).
    cli_args: CliArgs,
    /// The last cascade-loaded (or live-reloaded) appearance.
    appearance: Appearance,
    /// The last-known day/night resolution; `None` until the first
    /// `SystemColorSchemeChanged`/one-shot answer arrives.
    system_scheme: Option<ColorScheme>,
    /// Sidebar-toggle overrides — see [`SessionOverrides`].
    session: SessionOverrides,

    /// A/B variant switch for pages/components that demo more than one
    /// visual alternative. `--variant N` on the command line, default 1.
    pub variant: u8,

    // Interactive demo state
    text_field_value: String,
    /// `text_field_cut` demo value (Inputs page).
    path_field_value: String,
    /// `text_editor_field` demo contents (Inputs page).
    editor: iced::widget::text_editor::Content,
    editor_invalid: iced::widget::text_editor::Content,
    /// Its own content: iced caches an editor's text per `Content`, so
    /// drawing one `Content` twice gives the second the first's colors.
    editor_disabled: iced::widget::text_editor::Content,
    search_field_value: String,
    /// The last key `search_field_with_keys` reported on the inputs page.
    search_field_key: Option<hyprnux_ui::primitives::SearchFieldKey>,
    icon_search_value: String,
    /// The Icons page's "Library Picker" demos.
    icon_library: pages::icons::IconLibraryDemo,
    password_field_value: String,
    password_revealed: bool,
    selected_chip: usize,
    /// The filter chips shown, as indices into `pages::selection::FILTERS`.
    filter_chips: Vec<usize>,
    selected_segment: usize,
    checkbox_checked: bool,
    radio_selected: usize,
    radio_selected_h: usize,
    progress_value: f32,
    /// Last row chosen from the `components::menu_button` demo (Selection
    /// page) — `None` until the first selection.
    menu_button_last: Option<&'static str>,
    /// The Selection page's sort menu choice (`pages::selection::SORTS`).
    sort_choice: usize,
    /// The Data Display page's demo state: the reorderable list, the
    /// checklist, and what's built once (the QR code, the photo).
    data_display: pages::data_display::DataDisplayState,
    library: pages::library::LibraryState,
    /// The Inputs page's Secret Field demo: its zeroed inputs.
    secret_demo: pages::inputs::SecretDemo,
    /// Degrees, advanced by a fixed step on every `Message::SpinnerTick` —
    /// see `primitives::spinner_animated`'s doc and `subscription()`'s
    /// `spinner_ticks` arm (only included while a page showing one is
    /// active, `iced::window::frames()`-driven, no timer).
    spinner_angle: f32,
    /// When the Indicators page's indeterminate bar started: its phase is
    /// `primitives::indeterminate_phase` of the time since, redrawn by the
    /// spinner ticks.
    indeterminate_started: std::time::Instant,
    /// The Text page's `code_block` demo.
    code_block: components::CodeBlock,
    /// When the catalog page's skeletons started "loading": their phase is
    /// `skeleton_phase` of the time since, redrawn by the spinner ticks.
    skeleton_started: std::time::Instant,
    /// The catalog page's remembered scroll, as a history entry keeps it.
    catalog_scroll: Option<iced::widget::scrollable::AbsoluteOffset>,
    /// The Media page's gallery viewer.
    gallery: components::GalleryState,
    /// The slide each of the Media page's heroes shows.
    hero_slides: [usize; pages::media::HERO_COUNT],

    // Form controls demo state
    form_controls: pages::form_controls::FormControlsState,

    // Fonts demo state
    fonts: pages::fonts::FontsState,

    // Navigation demo state
    navigation: pages::navigation::NavigationState,

    // Feedback demo state (Disclosure & Tooltip section)
    feedback: pages::feedback::FeedbackState,

    // Kitchen Sink demo state
    kitchen_sink: pages::kitchen_sink::KitchenSinkState,
    // Layout demo state

    // Shortcuts demo state
    shortcuts: pages::shortcuts::ShortcutsState,
    // App Menus page: the window's menus and the sample app's state.
    app_menus: hyprnux_ui::app_menu::AppMenus<Message>,
    app_menus_demo: pages::app_menus::AppMenusState,
    icon_picker: pages::icon_picker::IconPickerState,

    // Color Scheme demo state
    color_scheme: pages::color_scheme::ColorSchemeState,

    /// `--scroll-offset N`, re-applied on every `ScrollTick` (up to
    /// `SCROLL_RETRY_TICKS`) rather than issued once as a plain startup
    /// `Task` batched alongside `open_window`. Empirically confirmed flaky
    /// as a single batched Task, and *still* flaky as a single delayed
    /// one-shot (a `tokio::time::sleep`-based 80ms delay, and later an
    /// `iced::time::every` single-fire tick, both still landed unscrolled
    /// on some runs with zero code difference from a run that worked) — a
    /// `scroll_to` widget `Operation` only takes effect once the target
    /// `Scrollable`'s layout has settled, and exactly when that happens
    /// relative to startup was not reliably predictable in testing. Cheaply
    /// re-issuing the (idempotent) operation on every tick for ~1s is a
    /// pragmatic fix, not a root-cause one: it works (confirmed both
    /// themes), but *why* the timing varies run-to-run is still open. Ruled
    /// out empirically: nesting inside `Stack` (an identical, non-nested,
    /// sibling test scrollable was exactly as flaky).
    pending_scroll_offset: Option<f32>,
    /// `--page-scroll N`, retried exactly like `pending_scroll_offset`, on
    /// [`page_scroll_id`].
    pending_page_scroll: Option<f32>,
    /// Counts `ScrollTick`s since a `pending_scroll_offset`/
    /// `pending_page_scroll` was set; stops retrying past
    /// `SCROLL_RETRY_TICKS`.
    scroll_tick_count: u32,

    /// `--focus-index N`, re-applied on every `ScrollTick` (up to
    /// `FOCUS_RETRY_TICKS`) for the same reason as `pending_scroll_offset`:
    /// a one-shot `focus_index` Task issued at boot ran before the page's widgets existed
    /// and focused nothing, so the QA capture showed no ring.
    pending_focus_index: Option<usize>,
    /// Counts `ScrollTick`s while `pending_focus_index` is set.
    focus_tick_count: u32,

    /// `--time-field-select`, re-applied on every `ScrollTick` (up to
    /// `FOCUS_RETRY_TICKS`) for the exact same reason as
    /// `pending_focus_index` — a one-shot `time_field_select` `Task` issued
    /// at boot would run before the Form Controls page's `time_field`
    /// instances exist and select nothing.
    pending_time_field_select: Option<hyprnux_ui::primitives::TimeFieldSegmentArg>,
    /// Counts `ScrollTick`s while `pending_time_field_select` is set.
    time_field_select_tick_count: u32,
}

/// See `ShowcaseApp::pending_focus_index`'s doc: ~0.5 s of retrying.
const FOCUS_RETRY_TICKS: u32 = 30;

/// See `ShowcaseApp::pending_time_field_select`'s doc — a much longer cap
/// than `FOCUS_RETRY_TICKS`: the Form Controls page's first real layout
/// can come well after ~0.5 s. At 16ms/tick this is ~5s. The retry does not
/// stop when `Message::TimeFieldSelectResult` first reports `true`:
/// something between "the operation ran" and "the frame was captured" can
/// still leave the selection unobserved (the operation applies to the live, cached
/// `UserInterface` per `iced_winit`'s own `Action::Widget` handling, and a
/// `Widget::diff` provably does not reset this widget's state — see
/// `time_field::tests::selection_persists_across_a_re_diff_widget_tree` —
/// but a bench capture's own timing relative to the async round trip a
/// `Task`/channel/`Message` takes is not something this app controls).
/// `ScrollTick`'s own handling re-applies the selection on **every**
/// tick for the whole window regardless of any reported success, stopping
/// only on this cap — so the selection is never more than one 16ms tick
/// stale relative to whenever a capture actually happens.
const TIME_FIELD_SELECT_RETRY_TICKS: u32 = 300;

/// See `ShowcaseApp::pending_scroll_offset`'s doc. At 16ms/tick this is
/// ~1 second of retrying, comfortably past every delay observed in testing.
const SCROLL_RETRY_TICKS: u32 = 60;

/// The scrollable id of `page`'s own frame (`view`): the Inputs page keeps
/// `pages::inputs::scroll_id()`, which its demo button scrolls; every other
/// page shares one id, only ever mounted one page at a time.
fn page_scroll_id(page: Page) -> iced::widget::Id {
    if page == Page::Inputs {
        pages::inputs::scroll_id()
    } else {
        iced::widget::Id::new("showcase-page-scroll")
    }
}

impl ShowcaseApp {
    fn new(args: CliArgs) -> (Self, Task<Message>) {
        let size = args
            .size
            .map(|(w, h)| iced::Size::new(w, h))
            .unwrap_or(iced::Size::new(1280.0, 860.0));

        let (window_id, open_window) = iced::window::open(iced::window::Settings {
            size,
            min_size: Some(iced::Size::new(1000.0, 600.0)),
            decorations: false,
            transparent: true,
            ..Default::default()
        });

        // A placeholder theme — `resolve_and_apply()` below immediately
        // resolves the real blur capability (CLI > session > cascade, see
        // its doc) and rebuilds this if it disagrees, exactly like every
        // other axis. No capability probe needed here.
        let hyprnux_theme = HyprnuxTheme::new(true);
        let appearance = appearance::cascade::load();
        // Read before `args` moves into `cli_args` below.
        let text_size_value = args.text_size_value.unwrap_or(1.0);
        let picker_query = args.picker_query.clone();
        let picker_expanded = args.picker_expanded;
        let picker_open = args.picker_open;
        let window_theme = args.window_theme;
        let picker_sample = args.picker_sample.clone();
        let shortcut_recording = args.shortcut_recording;
        let palette_variant = args.palette_variant;
        let palette_file = args.palette_file.clone();

        let search_field_value = args.search_text.clone().unwrap_or_default();
        let open_viewer = args.open_viewer;
        let hero_slide = args.hero_slide.unwrap_or(0);
        let sort_choice = args
            .sort_choice
            .unwrap_or(0)
            .min(pages::selection::SORTS.len() - 1);
        let feedback_state = pages::feedback::FeedbackState {
            panel_open: args.open_panel,
            panel_free: args.panel_on,
            panel_hide_installed: args.panel_on,
            side_sheet_open: args.open_side_sheet,
            side_sheet_glass: args.side_sheet_glass,
            side_sheet_scrim: args.side_sheet_scrim,
            side_sheet_style: args.side_sheet_style,
            ..Default::default()
        };
        let mut app = Self {
            window_id,
            current_page: args.page.unwrap_or(Page::Tokens),
            hyprnux_theme,
            font_catalog: pages::tokens::FontCatalogSummary::compute(),
            font_picker_catalog: pages::fonts::FontPickerCatalog::compute(),
            show_dialog: args.open_dialog,
            show_modal_demo: args.open_modal,
            field_modal: None,
            glass_compositor_active: hyprnux_ui::subsurface::is_compositor_active(),
            compositor_glass: hyprnux_ui::hyprland::has_compositor_blur(),
            controller: chrome::Controller::new(window_id),
            cli_args: args,
            appearance,
            system_scheme: None,
            session: SessionOverrides {
                dark: window_theme,
                ..SessionOverrides::default()
            },
            variant: 1,
            text_field_value: String::new(),
            path_field_value: "/home/someone/Documents/Projects/hyprnux/exports/2026/october/report-final.pdf".to_string(),
            editor: iced::widget::text_editor::Content::with_text(
                "Welcome to this computer.\nBy signing in you agree to the acceptable use policy.\n\nContact the IT desk for help.",
            ),
            editor_invalid: iced::widget::text_editor::Content::with_text("This text is over the limit."),
            editor_disabled: iced::widget::text_editor::Content::with_text(
                "Managed by your organization.\nAsk the IT desk to change it.",
            ),
            search_field_value,
            search_field_key: None,
            icon_search_value: String::new(),
            icon_library: pages::icons::IconLibraryDemo {
                // In the first rows, so a capture shows the picked look.
                icon: Some(IconName::Alarm),
                ..Default::default()
            },
            password_field_value: String::new(),
            password_revealed: false,
            selected_chip: 0,
            // One filter left out, so the add chip shows from the start.
            filter_chips: vec![0, 1],
            selected_segment: 0,
            checkbox_checked: true,
            radio_selected: 0,
            radio_selected_h: 0,
            progress_value: 0.65,
            menu_button_last: None,
            sort_choice,
            data_display: pages::data_display::DataDisplayState::new(),
            library: pages::library::LibraryState::new(),
            secret_demo: pages::inputs::SecretDemo::new(),
            spinner_angle: 0.0,
            indeterminate_started: std::time::Instant::now(),
            code_block: components::CodeBlock::new(
                "pacman -S --needed firefox firefox-i18n-fr hunspell-fr \\\n    && xdg-settings set default-web-browser firefox.desktop",
            ),
            skeleton_started: std::time::Instant::now(),
            catalog_scroll: None,
            gallery: components::GalleryState { open: open_viewer },
            hero_slides: [hero_slide, 0, 0],
            form_controls: pages::form_controls::FormControlsState::default(),
            fonts: pages::fonts::FontsState::new(
                text_size_value,
                picker_query.as_deref(),
                picker_expanded,
                picker_open,
                picker_sample.as_deref(),
            ),
            navigation: pages::navigation::NavigationState::default(),
            feedback: feedback_state,
            kitchen_sink: pages::kitchen_sink::KitchenSinkState::default(),
            shortcuts: pages::shortcuts::ShortcutsState::new(shortcut_recording),
            app_menus: hyprnux_ui::app_menu::AppMenus::new(),
            app_menus_demo: pages::app_menus::AppMenusState::default(),
            icon_picker: pages::icon_picker::IconPickerState::new(picker_open),
            color_scheme: pages::color_scheme::ColorSchemeState::new(
                palette_variant.unwrap_or_default(),
            ),
            pending_scroll_offset: None,
            pending_page_scroll: None,
            scroll_tick_count: 0,
            pending_focus_index: None,
            focus_tick_count: 0,
            pending_time_field_select: None,
            time_field_select_tick_count: 0,
        };
        app.variant = app.cli_args.variant;
        app.resolve_and_apply();
        // Captured now, not re-read inside the `tasks` closure below: that
        // closure never touches `app` (it's returned separately at the end
        // of this function), and `resolve_and_apply()` just above is what
        // actually applies `--theme`/session/system-scheme resolution, so
        // this is the resolved initial theme, not a hardcoded guess.
        let initial_dark = app.hyprnux_theme.is_dark();

        // Which source the Color Scheme page's preview grid derives
        // its nine variants from. `--palette-file` (see that flag's
        // own doc) already points a *loaded* palette at a fixture; here it
        // means "preview every variant from that same fixture's seed"
        // rather than re-reading the fixture's own wallpaper path (a QA
        // fixture never carries one worth re-decoding — see
        // `appearance::palette::Palette::image`'s doc). Otherwise, this
        // `--palette-wallpaper <PATH>` if given, else a fixed seed — see
        // `pages::color_scheme::default_preview_source`.
        let preview_source = palette_file
            .as_deref()
            .and_then(|path| {
                hyprnux_ui::appearance::palette::load_palette_from(std::path::Path::new(path))
            })
            .map(|palette| hyprnux_ui::appearance::PreviewSource::Seed(palette.seed))
            .unwrap_or_else(|| {
                pages::color_scheme::default_preview_source(
                    app.cli_args.palette_wallpaper.as_deref(),
                )
            });

        // Every startup task below is chained on `open_window`'s own
        // completion, *not* batched alongside it: in `iced::daemon` mode
        // there is no implicit window, and a handful of these tasks need one
        // to exist before iced's runtime will actually act on them —
        // `subsurface::attach` (below) calls
        // `iced::window::run(window_id, ...)`, silently dropped by
        // `iced_winit` if `window_id` isn't in its `WindowManager` yet (the
        // same reason the fonts come from the builder's `.font(..)`
        // instead of a task here). `Task::then` guarantees
        // `open_window` has fully resolved (the window exists) before any
        // of these run.
        let tasks = open_window.then(move |_id| {
            Task::batch(vec![
                hyprnux_ui::hyprland::signal_theme(initial_dark, |_| Message::ThemeSignaled),
                appearance::system_theme::one_shot(Message::SystemColorSchemeChanged),
                // Color Scheme page: computes all nine variants'
                // previews once at startup — see `preview_source`'s own
                // doc for where it comes from.
                hyprnux_ui::appearance::palette::load_previews(preview_source.clone())
                    .map(Message::PalettePreviewsLoaded),
                // "glass-items" page (see `pages::glass_items`): makes
                // `hyprnux_ui::components::glass_item` capable of real
                // compositor glass in this window. Harmless to always run,
                // even on pages that never mount a `glass_item` — see
                // `hyprnux_ui::subsurface::attach`'s doc.
                hyprnux_ui::subsurface::attach(window_id, move |is_wayland| {
                    if !is_wayland {
                        // Expected on X11/other non-Wayland backends — not a
                        // bug, but worth one line so "every glass_item took
                        // the fallback path" is never silently unexplained.
                        eprintln!(
                            "showcase: window {window_id:?} is not a Wayland window — every \
                             glass_item in it will use the in-app fallback glass."
                        );
                    }
                    Message::Noop
                }),
                // "Shortcuts" page's `components::shortcut_field` demo:
                // makes the recording-time keyboard-
                // shortcuts inhibitor capable in this window. Harmless to
                // always run, same reasoning as `subsurface::attach` above
                // — see `hyprnux_ui::shortcuts_inhibit::attach`'s doc.
                hyprnux_ui::shortcuts_inhibit::attach(window_id, |_is_wayland| Message::Noop),
                // App Menus page: the menu service, which keeps the
                // menus in the window unless the compositor takes them.
                hyprnux_ui::app_menu::attach(window_id).map(Message::AppMenu),
            ])
        });

        // `--scroll-offset N`: see
        // `pending_scroll_offset`'s doc for why this isn't a plain startup
        // Task. Re-applied on every `ScrollTick` instead (subscription(),
        // update()) until it takes effect or `SCROLL_RETRY_TICKS` elapses.
        if app.cli_args.scroll_offset > 0.0 {
            app.pending_scroll_offset = Some(app.cli_args.scroll_offset);
        }
        if app.cli_args.page_scroll > 0.0 {
            app.pending_page_scroll = Some(app.cli_args.page_scroll);
        }
        app.pending_focus_index = app.cli_args.focus_index;
        app.pending_time_field_select = app.cli_args.time_field_select;

        // The window's hyprglass preset (it waits for the window to
        // map on its own, so it needn't chain after `open_window`).
        let glass_preset =
            hyprnux_ui::hyprland::signal_app_glass_preset(&app.hyprnux_theme, |_| {
                Message::ThemeSignaled
            });
        (app, Task::batch([tasks, glass_preset]))
    }

    /// Where the skeletons are in their cycle: `--skeleton-phase` when
    /// given, else the time since the app started.
    fn skeleton_phase(&self) -> f32 {
        self.cli_args
            .skeleton_phase
            .unwrap_or_else(|| primitives::skeleton_phase(self.skeleton_started.elapsed()))
    }

    fn subscription(&self) -> Subscription<Message> {
        let dialog_escape = if self.show_dialog {
            components::escape_pressed().map(|()| Message::CloseDialog)
        } else {
            Subscription::none()
        };
        // `dialog_actions`' Enter=primary half — see its doc: only while
        // the dialog is open, mirroring `dialog_escape` above exactly.
        // `confirmation_dialog`'s primary is always `Some` here (no
        // precondition disables it), so it's included whenever the dialog
        // is.
        let dialog_confirm = if self.show_dialog {
            components::dialog_confirm_pressed().map(|()| Message::ConfirmDialog)
        } else {
            Subscription::none()
        };

        // `modal_overlay` doesn't wire `Escape` itself (a plain `Element`
        // has no `Subscription` of its own) — see its doc. Same "only while
        // open" scoping as `dialog_escape` above.
        let modal_escape = if self.show_modal_demo {
            components::escape_pressed().map(|()| Message::CloseModalDemo)
        } else if self.field_modal.is_some() {
            components::escape_pressed().map(|()| Message::CloseFieldModal)
        } else {
            Subscription::none()
        };

        // See `pending_scroll_offset`'s doc. Stops on its own: `update()`
        // clears the field after `SCROLL_RETRY_TICKS`, and a `None` field
        // means this subscription isn't in the batch on the next
        // `subscription()` call.
        // `--qa-close-after N`: one tick, then `update` stops it by
        // clearing `self.cli_args.qa_close_after`.
        let qa_close = match self.cli_args.qa_close_after {
            Some(secs) => iced::time::every(std::time::Duration::from_secs(secs.max(1)))
                .map(|_| Message::QaClose),
            None => Subscription::none(),
        };
        let scroll_tick = if self.pending_scroll_offset.is_some()
            || self.pending_page_scroll.is_some()
            || self.pending_focus_index.is_some()
            || self.pending_time_field_select.is_some()
        {
            iced::time::every(std::time::Duration::from_millis(16)).map(|_| Message::ScrollTick)
        } else {
            Subscription::none()
        };

        // `primitives::spinner_ticks()` (`iced::window::frames()`), only
        // while a page that actually renders a `spinner_animated` is
        // showing — the "only while needed" scoping every other
        // event-driven subscription in this crate follows (see
        // `spinner_ticks`'s own doc).
        let spinner_tick = if self.cli_args.qa_redraw_every_frame
            || matches!(
                self.current_page,
                Page::Indicators
                    | Page::DataDisplay
                    | Page::KitchenSink
                    | Page::Catalog
                    | Page::Media
                    | Page::Library
                    | Page::Fingerprint
            ) {
            primitives::spinner_ticks().map(|_at| Message::SpinnerTick)
        } else {
            Subscription::none()
        };

        Subscription::batch([
            appearance::subscription().map(|a| Message::AppearanceChanged(Box::new(a))),
            appearance::system_color_scheme_subscription().map(Message::SystemColorSchemeChanged),
            self.controller.subscription().map(Message::Chrome),
            dialog_escape,
            dialog_confirm,
            modal_escape,
            scroll_tick,
            spinner_tick,
            hyprnux_ui::subsurface::capability_changed().map(Message::GlassCapabilityChanged),
            hyprnux_ui::hyprland::compositor_glass().map(Message::CompositorGlass),
            // Tab/Shift+Tab focus traversal, always on — every page's
            // buttons/toggles/list rows share this one wiring (see
            // `components::focus::navigation`'s doc for why it never steals
            // `Tab` from a focused `text_editor`, not that this showcase has
            // one today).
            components::navigation().map(Message::FocusNav),
            hyprnux_ui::app_menu::subscription().map(Message::AppMenu),
            // Always-on — see `Message::WindowClosed`'s doc. The closure
            // itself captures nothing (`self.window_id` is compared in
            // `update()` instead), so it stays the non-capturing,
            // zero-sized shape `Subscription::map` requires (same
            // `escape_pressed().map(|()| ...)` convention this file's other
            // raw-event subscriptions already follow).
            iced::window::close_events().map(Message::WindowClosed),
            qa_close,
        ])
    }

    /// The secondary-button style as chosen (CLI > the Buttons page's
    /// selector > cascade), `Glass` included: the theme draws it as it can.
    fn secondary_button_choice(&self) -> hyprnux_ui::appearance::SecondaryButtonStyle {
        resolve_override(
            self.cli_args.secondary_button,
            self.session.secondary_button,
            self.appearance.secondary_button_style,
        )
    }

    /// The **single** place that ever builds/mutates `self.hyprnux_theme` —
    /// every `Message` handler only updates `self.session` (or
    /// `self.appearance`/`self.system_scheme`)
    /// and calls this. Applies `self.appearance`/`self.system_scheme` (the
    /// cascade) first, then resolves every overridable axis through
    /// [`resolve_override`] — **precedence: CLI flag (only when actually
    /// passed) > session override (a sidebar toggle the user clicked) >
    /// cascade**. Called once at startup and again on every
    /// `AppearanceChanged`/`SystemColorSchemeChanged` message, so neither a
    /// live-reloaded appearance nor a spurious reload (the watcher is
    /// directory-scoped — see `appearance::watch`'s doc — so *any* sibling
    /// file write in `~/.config/hyprnux-shell/` re-triggers one, and the
    /// day/night subscription can legitimately re-announce its current
    /// value too) can ever clobber a QA flag or a sidebar toggle
    /// silently.
    fn resolve_and_apply(&mut self) {
        // Blur capability swaps the theme's whole material-tier table
        // (`HyprnuxTheme::new` builds it from scratch) rather than being a
        // simple field set, so it must be resolved and rebuilt-if-needed
        // before anything else touches `self.hyprnux_theme` below — every
        // other call in this function then re-applies unconditionally on
        // top, so nothing needs to be manually carried across the rebuild
        // (a hand copy would have to carry the theme's ~10 independent
        // fields — chrome style, roundness, label weight, nav style, shell
        // composition, increase-contrast… — and silently drop any it
        // missed).
        let resolved_blur =
            resolve_override(self.cli_args.blur, self.session.blur, self.compositor_glass);
        if self.hyprnux_theme.has_blur() != resolved_blur {
            self.hyprnux_theme = HyprnuxTheme::new(resolved_blur);
        }

        self.hyprnux_theme
            .apply_appearance(&self.appearance, self.system_scheme);

        // `--theme` is a QA override of the scheme itself; the session's
        // is the window's own theme, which its switch shows.
        match self.cli_args.theme_dark {
            Some(dark) => self.hyprnux_theme.set_dark(dark),
            None => self.hyprnux_theme.set_window_theme(self.session.dark),
        }

        let glass = resolve_override(
            self.cli_args.glass,
            self.session.glass,
            self.hyprnux_theme.has_glass(),
        );
        self.hyprnux_theme.set_glass(glass);

        let roundness = resolve_override(
            self.cli_args.roundness,
            self.session.roundness,
            self.hyprnux_theme.roundness(),
        );
        self.hyprnux_theme.set_roundness(roundness);

        let increase_contrast = resolve_override(
            self.cli_args.contrast,
            self.session.increase_contrast,
            self.hyprnux_theme.increase_contrast(),
        );
        self.hyprnux_theme.set_increase_contrast(increase_contrast);

        let glass_intensity = resolve_override(
            self.cli_args.glass_tint,
            self.session.glass_intensity,
            self.hyprnux_theme.glass_intensity(),
        );
        self.hyprnux_theme.set_glass_intensity(glass_intensity);

        let text_legibility = resolve_override(
            self.cli_args.text_legibility,
            self.session.text_legibility,
            self.hyprnux_theme.text_legibility(),
        );
        self.hyprnux_theme.set_text_legibility(text_legibility);

        // `resolve_override` itself takes `Option<T>, Option<T>, T`; here
        // the axis's own value is already an `Option<String>` (no accent
        // set is a real, resolved state, not an unset layer), so wiring it
        // through that generic would mean double-wrapping every layer in
        // `Some(..)` for no clarity gain — this `.or_else` chain is the same
        // CLI > session > cascade precedence, spelled out directly.
        let accent = self
            .cli_args
            .accent
            .clone()
            .or_else(|| self.session.accent.clone())
            .or_else(|| self.appearance.accent_color.clone());
        self.hyprnux_theme.set_accent(accent.as_deref());

        // `--palette-file` (QA only — see `CliArgs::palette_file`'s
        // doc): forces the wallpaper-sourced accent path for this run,
        // reading the same fixture `HYPRNUX_PALETTE_FILE` already points
        // `appearance::palette::load_palette` at (set in `main` before iced
        // started). `apply_appearance` just above already called
        // `set_color_scheme` from the cascade's own `colorScheme`/`palette`
        // — this simply overrides it on top, same "CLI wins, re-applied
        // every reload" precedence as `accent`/`glass_preset` here.
        if self.cli_args.palette_file.is_some() {
            self.hyprnux_theme.set_color_scheme(
                hyprnux_ui::appearance::ColorSchemeSource::Wallpaper,
                hyprnux_ui::appearance::palette::load_palette(),
            );
        }

        // This app's identity (`--app-id`, else the showcase's
        // own fixed id, matching `WAYLAND_APP_ID` set in `main`) and the
        // `--glass-preset` override — same "CLI > cascade, re-applied every
        // reload" precedence as `accent` above; `set_app_id` recomputes
        // `glass_cache` on its own (see that method's doc), so this is the
        // one place that needs to run.
        let app_id = self
            .cli_args
            .app_id
            .clone()
            .unwrap_or_else(|| "hyprnux-ui-showcase".to_string());
        self.hyprnux_theme.set_app_id(&app_id);
        if let Some(preset) = &self.cli_args.glass_preset {
            self.hyprnux_theme.set_glass_look(preset);
        }

        // CLI/session font overrides layered on top of
        // `self.appearance.fonts` (which `apply_appearance` above already
        // handed to `set_fonts` once) — each sub-field overrides
        // independently, same shape as the `accent` `.or_else` chain just
        // above (a whole `FontPrefs` has no single "is this layer set?"
        // question the way a scalar axis does). Re-deriving from
        // `self.appearance.fonts` fresh each call (rather than mutating
        // `self.hyprnux_theme.font_prefs()` in place) means an override
        // never "sticks" past whatever the cascade resolves to underneath
        // it — the same guarantee `roundness`/`glass_intensity` already
        // give.
        let mut font_prefs = self.appearance.fonts.clone();
        if let Some(scale) = self.cli_args.text_scale.or(self.session.text_scale) {
            font_prefs.scale = scale;
        }
        if let Some(family) = self
            .cli_args
            .font
            .clone()
            .or_else(|| self.session.font.clone())
        {
            font_prefs.family = family;
        }
        if let Some(family) = self
            .cli_args
            .font_mono
            .clone()
            .or_else(|| self.session.font_mono.clone())
        {
            font_prefs.mono = family;
        }
        if let Some(family) = self
            .cli_args
            .font_small
            .clone()
            .or_else(|| self.session.font_small.clone())
        {
            font_prefs.small = family;
        }
        if let Some(family) = self
            .cli_args
            .font_menu
            .clone()
            .or_else(|| self.session.font_menu.clone())
        {
            font_prefs.menu = family;
        }
        if let Some(family) = self
            .cli_args
            .font_window_title
            .clone()
            .or_else(|| self.session.font_window_title.clone())
        {
            font_prefs.window_title = family;
        }
        self.hyprnux_theme.set_fonts(&font_prefs);

        let title_scaling = resolve_override(
            self.cli_args.title_scaling,
            self.session.title_scaling,
            self.hyprnux_theme.title_scaling(),
        );
        self.hyprnux_theme.set_title_scaling(title_scaling);

        // `--opaque` overrides the cascade's `reduceTransparency` (already
        // applied by `apply_appearance` above); no session override exists
        // for it (no sidebar toggle drives it).
        if let Some(opaque) = self.cli_args.opaque {
            self.hyprnux_theme.set_reduce_transparency(opaque);
        }
        // `--reduce-motion` overrides the cascade's `reduceMotion` (already
        // applied by `apply_appearance` above); no session override exists
        // for it either, same shape as `--opaque`.
        if let Some(reduce_motion) = self.cli_args.reduce_motion {
            self.hyprnux_theme.set_reduce_motion(reduce_motion);
        }
        self.hyprnux_theme
            .set_window_glass_only(self.cli_args.window_glass_only);
        if let Some(style) = self.cli_args.chrome_style {
            self.hyprnux_theme.set_chrome_style(style);
        }
        if let Some(side) = self.cli_args.chrome_side {
            self.hyprnux_theme.set_chrome_side(side);
        }
        if let Some(show) = self.cli_args.show_title {
            self.hyprnux_theme.set_show_window_title(show);
        }
        if let Some(show) = self.cli_args.app_menus {
            self.hyprnux_theme.set_show_app_menus(show);
        }
        if let Some(style) = self.cli_args.super_key {
            self.hyprnux_theme.set_super_key_style(style);
        }
        let secondary_button = self.secondary_button_choice();
        self.hyprnux_theme
            .set_secondary_button_style(secondary_button);
        if let Some(nav) = self.cli_args.nav {
            self.hyprnux_theme.set_nav_style(nav);
        }
        if let Some(composition) = self.cli_args.composition {
            self.hyprnux_theme.set_shell_composition(composition);
        }
        if let Some(material) = self.cli_args.menu_material {
            self.hyprnux_theme.set_menu_material(material);
        }
        // `--menu-glass` — experimental (see
        // `OverlayGlass`'s doc); no session/cascade counterpart, same shape
        // as `--menu-material` above.
        if let Some(overlay_glass) = self.cli_args.menu_glass {
            self.hyprnux_theme.set_overlay_glass(overlay_glass);
        }
        // `--variant etch=N` — see `HeadingEtch`'s doc.
        if let Some(etch) = self.cli_args.heading_etch {
            self.hyprnux_theme.set_heading_etch(etch);
        }
        // `--variant dot=N` — the dot-size board.
        if let Some(dot) = self.cli_args.chrome_dot {
            self.hyprnux_theme.set_chrome_dot(dot);
        }
        // `--variant floor=N` — the light-mode legibility board.
        self.hyprnux_theme
            .set_light_glass_floor(self.cli_args.light_glass_floor);
        // Theme-level (applies everywhere, including this app's own
        // sidebar) — see `pages::variant_styles::label_weight_for_variant`.
        self.hyprnux_theme
            .set_label_weight(pages::variant_styles::label_weight_for_variant(
                self.variant,
            ));
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::NavigateTo(page) => {
                self.current_page = page;
                Task::none()
            }
            // Every sidebar toggle below only ever writes to `self.session`
            // (never touches `self.hyprnux_theme` directly) and then calls
            // the single `resolve_and_apply` resolve path — see
            // `SessionOverrides`'s doc for why: a change made to the theme in
            // place would be silently wiped by the next
            // `AppearanceChanged`/`SystemColorSchemeChanged` reload.
            Message::ToggleTheme => {
                self.hyprnux_theme.toggle_window_theme();
                self.session.dark = self.hyprnux_theme.window_theme();
                self.resolve_and_apply();
                hyprnux_ui::hyprland::signal_theme(self.hyprnux_theme.is_dark(), |_| {
                    Message::ThemeSignaled
                })
            }
            Message::ToggleBlur => {
                self.session.blur = Some(!self.hyprnux_theme.has_blur());
                self.resolve_and_apply();
                Task::none()
            }
            Message::ToggleGlass => {
                self.session.glass = Some(!self.hyprnux_theme.has_glass());
                self.resolve_and_apply();
                Task::none()
            }
            Message::ToggleIncreaseContrast => {
                self.session.increase_contrast = Some(!self.hyprnux_theme.increase_contrast());
                self.resolve_and_apply();
                Task::none()
            }
            Message::CycleGlassIntensity => {
                let next = match self.hyprnux_theme.glass_intensity() {
                    GlassIntensity::Clear => GlassIntensity::Regular,
                    GlassIntensity::Regular => GlassIntensity::Frosted,
                    GlassIntensity::Frosted => GlassIntensity::Transparent,
                    GlassIntensity::Transparent => GlassIntensity::Clear,
                };
                self.session.glass_intensity = Some(next);
                self.resolve_and_apply();
                Task::none()
            }
            Message::CycleTextLegibility => {
                let next = match self.hyprnux_theme.text_legibility() {
                    TextLegibility::Standard => TextLegibility::Enhanced,
                    TextLegibility::Enhanced => TextLegibility::Maximum,
                    TextLegibility::Maximum => TextLegibility::Standard,
                };
                self.session.text_legibility = Some(next);
                self.resolve_and_apply();
                Task::none()
            }
            Message::DragWindow => iced::window::drag(self.window_id),
            Message::CloseWindow => iced::window::close(self.window_id),
            Message::MinimizeWindow => iced::window::minimize(self.window_id, true),
            Message::MaximizeWindow => iced::window::toggle_maximize(self.window_id),
            Message::Chrome(msg) => {
                let task = self.controller.update(msg).map(Message::Chrome);
                self.controller.sync_theme(&mut self.hyprnux_theme);
                task
            }
            Message::ResizeWindow(direction) => {
                if self.controller.state().floating {
                    iced::window::drag_resize(self.window_id, direction)
                } else {
                    Task::none()
                }
            }
            Message::TextFieldChanged(v) => {
                self.text_field_value = v;
                Task::none()
            }
            Message::PathFieldChanged(v) => {
                self.path_field_value = v;
                Task::none()
            }
            Message::EditorAction(action) => {
                self.editor.perform(action);
                Task::none()
            }
            Message::EditorInvalidAction(action) => {
                self.editor_invalid.perform(action);
                Task::none()
            }
            Message::SearchFieldChanged(v) => {
                self.search_field_value = v;
                Task::none()
            }
            Message::ClearSearch => {
                self.search_field_value.clear();
                Task::none()
            }
            Message::HeroShow(hero, slide) => {
                if let Some(shown) = self.hero_slides.get_mut(hero) {
                    *shown = slide;
                }
                Task::none()
            }
            Message::GalleryOpen(index) => {
                self.gallery.open = Some(index);
                Task::none()
            }
            Message::GalleryStep(step) => {
                self.gallery = self
                    .gallery
                    .stepped(step, pages::media::gallery_items().len());
                Task::none()
            }
            Message::GalleryClose => {
                // Focus goes back to the thumbnail the viewer was on, and
                // the strip scrolls to it.
                let opened = self.gallery.open.take();
                match opened {
                    Some(index) => components::focus_into_view(
                        components::gallery_thumbnail_id(pages::media::GALLERY_ID, index),
                        &self.hyprnux_theme,
                    ),
                    None => Task::none(),
                }
            }
            Message::PageFocusMoved(bounds) => components::scroll_into_view(
                page_scroll_id(self.current_page),
                bounds,
                &self.hyprnux_theme,
            ),
            Message::CatalogRememberScroll => {
                components::scroll_offset(page_scroll_id(Page::Catalog), Message::CatalogScrollRead)
            }
            Message::CatalogScrollRead(offset) => {
                self.catalog_scroll = offset;
                Task::none()
            }
            Message::CatalogRestoreScroll => match self.catalog_scroll {
                Some(offset) => {
                    iced::widget::operation::scroll_to(page_scroll_id(Page::Catalog), offset)
                }
                None => Task::none(),
            },
            Message::CatalogShowShelfEnd => {
                components::scroll_to_show(pages::catalog::shelf_end_id(), &self.hyprnux_theme)
            }
            Message::CatalogFocusMoved(bounds) => components::scroll_into_view(
                page_scroll_id(Page::Catalog),
                bounds,
                &self.hyprnux_theme,
            ),
            Message::FocusSearchField => {
                hyprnux_ui::primitives::focus_search_field(pages::inputs::search_field_id())
            }
            Message::SearchFieldKey(key) => {
                self.search_field_key = Some(key);
                Task::none()
            }
            Message::IconSearchChanged(v) => {
                self.icon_search_value = v;
                Task::none()
            }
            Message::ClearIconSearch => {
                self.icon_search_value.clear();
                Task::none()
            }
            Message::IconLibrary(event) => {
                let library = &mut self.icon_library;
                let (outcome, task) =
                    components::icon_library_picker_update(&mut library.picker, event);
                match outcome {
                    components::IconLibraryPickerOutcome::Picked(icon) => library.icon = Some(icon),
                    components::IconLibraryPickerOutcome::Cleared => library.icon = None,
                    components::IconLibraryPickerOutcome::None => {}
                }
                task
            }
            Message::IconLibraryDisabled(event) => {
                components::icon_library_picker_update(&mut self.icon_library.disabled, event).1
            }
            Message::PasswordFieldChanged(v) => {
                self.password_field_value = v;
                Task::none()
            }
            Message::PasswordRevealToggled => {
                self.password_revealed = !self.password_revealed;
                Task::none()
            }
            Message::ScrollToInputsPasswordSection => {
                // Approximate — this page has no per-section anchor id, only
                // the one page-level `scroll_id()`; good enough to
                // demonstrate `PageOptions::id`'s actual purpose (scrolling an
                // inline control below the fold into view) without a live
                // drag.
                iced::widget::operation::scroll_to(
                    pages::inputs::scroll_id(),
                    iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: 900.0 },
                )
            }
            Message::ChipSelected(i) => {
                self.selected_chip = i;
                Task::none()
            }
            Message::FilterChipRemoved(filter) => {
                self.filter_chips.retain(|&shown| shown != filter);
                Task::none()
            }
            Message::FilterChipAdded => {
                if let Some(missing) = (0..pages::selection::FILTERS.len())
                    .find(|filter| !self.filter_chips.contains(filter))
                {
                    self.filter_chips.push(missing);
                }
                Task::none()
            }
            Message::CheckboxToggled(checked) => {
                self.checkbox_checked = checked;
                Task::none()
            }
            Message::RadioSelected(idx) => {
                self.radio_selected = idx;
                Task::none()
            }
            Message::RadioSelectedHorizontal(idx) => {
                self.radio_selected_h = idx;
                Task::none()
            }
            Message::SecondaryButtonStyle(style) => {
                self.session.secondary_button = Some(style);
                self.resolve_and_apply();
                Task::none()
            }
            Message::SegmentSelected(i) => {
                self.selected_segment = i;
                Task::none()
            }
            Message::ProgressValue(v) => {
                self.progress_value = v;
                Task::none()
            }
            Message::SortChosen(sort) => {
                self.sort_choice = sort;
                Task::none()
            }
            Message::MenuButtonSelected(label) => {
                self.menu_button_last = Some(label);
                Task::none()
            }
            Message::ReorderDragStart(index) => {
                self.data_display.reorderable.drag.dragging = Some(index);
                self.data_display.reorderable.drag.over = Some(index);
                Task::none()
            }
            Message::ReorderDragMove(point) => {
                self.data_display.reorderable.drag.cursor_y = point.y;
                Task::none()
            }
            Message::ReorderDragOver(index) => {
                self.data_display.reorderable.drag.over = Some(index);
                Task::none()
            }
            Message::ReorderDrop(from, to) => {
                // Same remove/insert shuffle `reorderable::preview_order`
                // previews live during the drag.
                let demo = &mut self.data_display.reorderable;
                if from < demo.items.len() && to < demo.items.len() && from != to {
                    let item = demo.items.remove(from);
                    demo.items.insert(to, item);
                    // The selection is an index: keep it on the same item.
                    demo.selected = demo.selected.map(|s| match s {
                        s if s == from => to,
                        s if from < s && s <= to => s - 1,
                        s if to <= s && s < from => s + 1,
                        s => s,
                    });
                }
                self.data_display.reorderable.drag = components::DragState::default();
                Task::none()
            }
            Message::ReorderDragCancel => {
                self.data_display.reorderable.drag = components::DragState::default();
                Task::none()
            }
            Message::ReorderItemPressed(index) => {
                if let Some(label) = self.data_display.reorderable.items.get(index) {
                    self.data_display.reorderable.last_pressed = Some(label.clone());
                    self.data_display.reorderable.selected = Some(index);
                }
                Task::none()
            }
            Message::ChecklistToggled(index, checked) => {
                if let Some(value) = self.data_display.checklist.get_mut(index) {
                    *value = checked;
                }
                Task::none()
            }
            Message::SecretEdited => {
                self.secret_demo.full = false;
                Task::none()
            }
            Message::SecretRevealToggled => {
                self.secret_demo.revealed = !self.secret_demo.revealed;
                Task::none()
            }
            Message::SecretFull => {
                self.secret_demo.full = true;
                Task::none()
            }
            Message::VirtualScrolled(viewport) => {
                self.data_display.virtual_scroll.on_scroll(viewport);
                Task::none()
            }
            Message::VirtualCount(count) => {
                self.data_display.virtual_count = count;
                self.data_display.virtual_scroll.reset()
            }
            Message::VirtualList(list) => {
                self.data_display.virtual_list = list;
                self.data_display.virtual_scroll.reset()
            }
            Message::TilePicked(index) => {
                self.data_display.picked_tile = index;
                Task::none()
            }
            Message::LibraryCollection(index) => {
                self.library.collection = index;
                self.library.picked = 0;
                Task::none()
            }
            Message::LibraryPicked(index) => {
                self.library.picked = index;
                Task::none()
            }
            Message::CropperEvent(event) => {
                self.data_display.crop.update(event);
                Task::none()
            }
            Message::LogViewEvent(event) => {
                components::log_view_update(&mut self.data_display.log, event).1
            }
            Message::LogAddLine => {
                self.data_display.add_log_line();
                Task::none()
            }
            Message::DismissAlert => Task::none(),
            Message::ShowDialog => {
                self.show_dialog = true;
                Task::none()
            }
            Message::CloseDialog | Message::ConfirmDialog => {
                self.show_dialog = false;
                Task::none()
            }
            Message::ShowModalDemo => {
                self.show_modal_demo = true;
                Task::none()
            }
            Message::CloseModalDemo => {
                self.show_modal_demo = false;
                Task::none()
            }
            Message::ShowFieldModal => {
                self.field_modal = Some("Documents".to_string());
                Task::none()
            }
            Message::FieldModalEdited(name) => {
                self.field_modal = Some(name);
                Task::none()
            }
            Message::CloseFieldModal => {
                self.field_modal = None;
                Task::none()
            }
            Message::PanelOpen(open) => {
                self.feedback.panel_open = open;
                Task::none()
            }
            Message::PanelFree(on) => {
                self.feedback.panel_free = on;
                Task::none()
            }
            Message::PanelHideInstalled(on) => {
                self.feedback.panel_hide_installed = on;
                Task::none()
            }
            Message::PanelReset => {
                self.feedback.panel_free = false;
                self.feedback.panel_hide_installed = false;
                Task::none()
            }
            Message::ResultsQuery(query) => {
                self.feedback.results_query = query;
                self.feedback.results_highlight = None;
                Task::none()
            }
            Message::ResultsDismiss => {
                self.feedback.results_query.clear();
                self.feedback.results_highlight = None;
                Task::none()
            }
            Message::ResultsKey(key) => {
                use hyprnux_ui::primitives::SearchFieldKey;
                let matching = pages::feedback::results_matching(&self.feedback.results_query);
                let highlight = self.feedback.results_highlight;
                match key {
                    SearchFieldKey::Up | SearchFieldKey::Down => {
                        self.feedback.results_highlight = components::next_result(
                            highlight,
                            matching.len(),
                            key == SearchFieldKey::Down,
                        );
                        Task::none()
                    }
                    SearchFieldKey::Enter => match matching.get(highlight.unwrap_or(0)) {
                        Some(&item) => self.update(Message::ResultsOpened(item)),
                        None => Task::none(),
                    },
                    SearchFieldKey::Escape => self.update(Message::ResultsDismiss),
                }
            }
            Message::ResultsOpened(item) => {
                self.feedback.results_opened = Some(item);
                self.update(Message::ResultsDismiss)
            }
            Message::ShowSideSheet => {
                self.feedback.side_sheet_open = true;
                Task::none()
            }
            Message::CloseSideSheet => {
                self.feedback.side_sheet_open = false;
                Task::none()
            }
            Message::SideSheetSeconds(on) => {
                self.feedback.sheet_seconds = on;
                Task::none()
            }
            Message::SideSheetTwentyFour(on) => {
                self.feedback.sheet_twenty_four = on;
                Task::none()
            }
            Message::SideSheetFormat(format) => {
                self.feedback.sheet_format = Some(format);
                Task::none()
            }
            Message::SideSheetDate(on) => {
                self.feedback.sheet_show_date = on;
                Task::none()
            }
            Message::SideSheetAudio(on) => {
                self.feedback.sheet_audio = on;
                Task::none()
            }
            Message::SideSheetPrinters(on) => {
                self.feedback.sheet_printers = on;
                Task::none()
            }
            Message::SideSheetFontSize(size) => {
                self.feedback.sheet_font_size = Some(size);
                Task::none()
            }
            Message::GlassCapabilityChanged(active) => {
                self.glass_compositor_active = active;
                Task::none()
            }
            Message::CompositorGlass(glass) => {
                if self.compositor_glass != glass {
                    self.compositor_glass = glass;
                    self.resolve_and_apply();
                }
                Task::none()
            }
            Message::PalettePreviewsLoaded(previews) => {
                self.color_scheme.previews = previews;
                self.color_scheme.loading = false;
                Task::none()
            }
            Message::PaletteVariantSelected(variant) => {
                self.color_scheme.selected = variant;
                Task::none()
            }
            Message::QaClose => {
                self.cli_args.qa_close_after = None;
                self.controller
                    .update(chrome::Msg::Action(components::ChromeAction::Close))
                    .map(Message::Chrome)
            }
            Message::WindowClosed(id) => {
                if id == self.window_id {
                    // See this variant's doc: `iced::daemon` has no
                    // implicit exit-on-close of its own, so this is the
                    // only thing that ever ends the process once the
                    // window is gone. `internal::subsurface::item::Item`'s
                    // `Drop` impl only ever sends buffered Wayland destroy
                    // requests and a non-blocking `flush()` — nothing
                    // there can stall this (`ItemSurfaceHost`, the other
                    // half of that module, has no `Drop` impl of its own
                    // at all; it relies on its fields' own ordinary drops).
                    iced::exit()
                } else {
                    Task::none()
                }
            }
            Message::ThemeSignaled | Message::Noop => Task::none(),
            Message::FocusNav(direction) => direction.task(&self.hyprnux_theme),
            Message::FocusIdButton => iced::widget::operation::focus(pages::buttons::ID_BUTTON),
            Message::AppearanceChanged(appearance) => {
                self.appearance = *appearance;
                self.resolve_and_apply();
                // The window's hyprglass preset follows the glass
                // settings live (a no-op when nothing changed).
                hyprnux_ui::hyprland::signal_app_glass_preset(&self.hyprnux_theme, |_| {
                    Message::ThemeSignaled
                })
            }
            Message::SystemColorSchemeChanged(scheme) => {
                self.system_scheme = Some(scheme);
                self.resolve_and_apply();
                Task::none()
            }

            // Form controls
            Message::ToggleChanged(v) => {
                self.form_controls.toggle_value = v;
                Task::none()
            }
            Message::SliderChanged(v) => {
                self.form_controls.slider_value = v;
                Task::none()
            }
            Message::SliderReleased => {
                self.form_controls.slider_released_value = Some(self.form_controls.slider_value);
                Task::none()
            }
            Message::SliderField(index, event) => {
                if let Some(demo) = self.form_controls.slider_fields.get_mut(index) {
                    let config = pages::form_controls::slider_field_config(index, demo.value);
                    if let components::SliderFieldOutcome::Changed(value) =
                        components::slider_field_update(&mut demo.state, &config, event)
                    {
                        demo.value = value;
                    }
                }
                Task::none()
            }
            Message::FontsTextSizeChanged(v) => {
                self.fonts.text_size_value = v;
                Task::none()
            }
            Message::FontsTextFontPicker(event) => pages::fonts::update_text_font_picker(
                &mut self.fonts,
                &self.font_picker_catalog,
                event,
            ),
            Message::FontsMonoFontPicker(event) => pages::fonts::update_mono_font_picker(
                &mut self.fonts,
                &self.font_picker_catalog,
                event,
            ),
            Message::DropdownSelected(v) => {
                self.form_controls.dropdown_selected = v;
                Task::none()
            }
            Message::LongLabelSelected(v) => {
                self.form_controls.long_label_selected = v;
                Task::none()
            }
            Message::SelectShortChosen(v) => {
                self.form_controls.select_short_selected = v;
                Task::none()
            }
            Message::SelectLongChosen(v) => {
                self.form_controls.select_long_selected = v;
                Task::none()
            }
            Message::SelectPlaceholderChosen(v) => {
                self.form_controls.select_placeholder_selected = Some(v);
                Task::none()
            }
            Message::SelectBusyChosen(v) => {
                self.form_controls.select_busy_selected = v;
                Task::none()
            }
            Message::NumberChanged(v) => {
                self.form_controls.number_value = v;
                Task::none()
            }
            Message::TimeField24hChanged(v) => {
                self.form_controls.time_field_24h = Some(v);
                Task::none()
            }
            Message::TimeField12hChanged(v) => {
                self.form_controls.time_field_12h = Some(v);
                Task::none()
            }
            Message::TimeFieldNoneChanged(v) => {
                self.form_controls.time_field_none = Some(v);
                Task::none()
            }
            Message::ColorChanged(v) => {
                self.form_controls.color_value = v;
                Task::none()
            }
            Message::ListItemChanged(i, v) => {
                if i < self.form_controls.list_items.len() {
                    self.form_controls.list_items[i] = v;
                }
                Task::none()
            }
            Message::ListItemAdded => {
                self.form_controls.list_items.push(String::new());
                Task::none()
            }
            Message::ListItemRemoved(i) => {
                if i < self.form_controls.list_items.len() {
                    self.form_controls.list_items.remove(i);
                }
                Task::none()
            }
            Message::StatusListItemChanged(i, v) => {
                if i < self.form_controls.status_list_items.len() {
                    self.form_controls.status_list_items[i] = v;
                }
                Task::none()
            }
            Message::StatusListItemAdded => {
                self.form_controls.status_list_items.push(String::new());
                Task::none()
            }
            Message::StatusListItemRemoved(i) => {
                if i < self.form_controls.status_list_items.len() {
                    self.form_controls.status_list_items.remove(i);
                }
                Task::none()
            }
            Message::AccordionToggle(idx) => {
                if self.navigation.expanded_group == Some(idx) {
                    self.navigation.expanded_group = None;
                } else {
                    self.navigation.expanded_group = Some(idx);
                }
                Task::none()
            }
            Message::NoOp => Task::none(),
            Message::DisclosureToggled => {
                self.feedback.disclosure_expanded = !self.feedback.disclosure_expanded;
                Task::none()
            }
            Message::DisclosureGroupToggle(idx) => {
                if self.feedback.disclosure_group_expanded == Some(idx) {
                    self.feedback.disclosure_group_expanded = None;
                } else {
                    self.feedback.disclosure_group_expanded = Some(idx);
                }
                Task::none()
            }

            // Kitchen Sink
            Message::KitchenSinkToggle(v) => {
                self.kitchen_sink.notifications_enabled = v;
                Task::none()
            }
            Message::KitchenSinkFontSelected(v) => {
                self.kitchen_sink.font_selected = v;
                Task::none()
            }
            Message::KitchenSinkRoundness(v) => {
                self.kitchen_sink.roundness = v;
                self.session.roundness = Some(v);
                self.resolve_and_apply();
                Task::none()
            }
            Message::KitchenSinkCycleColor => {
                self.kitchen_sink.color_index =
                    (self.kitchen_sink.color_index + 1) % self.kitchen_sink.color_presets.len();
                Task::none()
            }
            Message::ShortcutField(index, event) => {
                pages::shortcuts::update_shortcut_field(&mut self.shortcuts, index, event);
                Task::none()
            }
            Message::AppMenu(event) => match self.app_menus.update(event) {
                Some(chosen) => self.update(chosen),
                None => Task::none(),
            },
            Message::IconPicker(event) => pages::icon_picker::update(&mut self.icon_picker, event),
            Message::AppMenusDemo(action) => {
                self.app_menus_demo.update(action);
                Task::none()
            }
            Message::ScrollTick => {
                let mut tasks = Vec::new();
                let scrolls = [
                    (
                        self.pending_scroll_offset,
                        pages::liquid_glass::backdrop_scroll_id(),
                    ),
                    (self.pending_page_scroll, page_scroll_id(self.current_page)),
                ];
                if scrolls.iter().any(|(offset, _)| offset.is_some()) {
                    self.scroll_tick_count += 1;
                    if self.scroll_tick_count >= SCROLL_RETRY_TICKS {
                        self.pending_scroll_offset = None;
                        self.pending_page_scroll = None;
                    }
                }
                for (offset, id) in scrolls {
                    if let Some(y) = offset {
                        tasks.push(iced::widget::operation::scroll_to(
                            id,
                            iced::widget::scrollable::AbsoluteOffset { x: 0.0, y },
                        ));
                    }
                }
                if let Some(index) = self.pending_focus_index {
                    self.focus_tick_count += 1;
                    if self.focus_tick_count >= FOCUS_RETRY_TICKS {
                        self.pending_focus_index = None;
                    }
                    tasks.push(components::focus_index(index));
                }
                if let Some(segment) = self.pending_time_field_select {
                    self.time_field_select_tick_count += 1;
                    if self.time_field_select_tick_count >= TIME_FIELD_SELECT_RETRY_TICKS {
                        self.pending_time_field_select = None;
                    }
                    // Not stopped at the *first* reported success
                    // (`Message::TimeFieldSelectResult`, still read below):
                    // a capture can still miss the highlight then.
                    // Re-applying the selection on every tick for the whole
                    // retry window self-heals against it:
                    // the operation runs again well within one 16ms tick of
                    // any later capture, so the selection is never more
                    // than one frame stale.
                    tasks.push(
                        primitives::time_field_select(0, segment)
                            .map(Message::TimeFieldSelectResult),
                    );
                }
                Task::batch(tasks)
            }
            Message::TimeFieldSelectResult(_found) => {
                // See the `ScrollTick` arm above: `pending_time_field_select`
                // is cleared only by the tick cap now, never here.
                Task::none()
            }
            Message::SpinnerTick => {
                self.spinner_angle = (self.spinner_angle + 6.0) % 360.0;
                Task::none()
            }
            Message::CodeBlock(action) => {
                self.code_block.perform(action);
                Task::none()
            }
            Message::CodeCopied(code) => iced::clipboard::write(code),
        }
    }

    fn title(&self, _window: iced::window::Id) -> String {
        "Hyprnux UI Showcase".to_string()
    }

    fn view(&self, _window: iced::window::Id) -> Element<'_, Message> {
        let theme = &self.hyprnux_theme;

        // The Settings Domains mockup is a whole window of its own, in place of the
        // showcase's shell.
        let mockup = match self.current_page {
            Page::SettingsDomains => Some(pages::settings_domains::Screen::Grid),
            Page::SettingsDomainsInside => Some(pages::settings_domains::Screen::Inside),
            _ => None,
        };
        if let Some(screen) = mockup {
            let controls_overlay = self
                .controller
                .controls_overlay(theme, |action| Message::Chrome(chrome::Msg::Action(action)));
            let qa = pages::settings_domains::Qa {
                search: self.cli_args.search_text.as_deref(),
                hover_rail: self.cli_args.hover_rail,
            };
            let window = pages::settings_domains::view(screen, qa, controls_overlay, theme);
            return components::resize_frame_when(
                window,
                self.controller.state().floating,
                Message::ResizeWindow,
            );
        }

        let (nav, composition) = theme.shell_layout();
        let on_drag = Message::Chrome(chrome::Msg::Action(components::ChromeAction::Drag));

        let nav_items: Vec<Element<'_, Message>> = Page::all()
            .into_iter()
            .map(|(icon, label, page)| {
                components::nav_item(
                    icon,
                    label,
                    self.current_page == page,
                    Message::NavigateTo(page),
                    theme,
                )
            })
            .collect();

        let rail_nav_items: Vec<Element<'_, Message>> = Page::all()
            .into_iter()
            .map(|(icon, label, page)| {
                components::nav_item_rail(
                    icon,
                    label,
                    self.current_page == page,
                    Message::NavigateTo(page),
                    theme,
                )
            })
            .collect();

        let bottom_items = vec![
            blur_toggle_item(theme),
            glass_toggle_item(theme),
            glass_intensity_item(theme),
            contrast_toggle_item(theme),
            text_legibility_item(theme),
            primitives::theme_toggle(theme.is_dark(), Message::ToggleTheme, theme),
        ];

        // Two orthogonal QA axes (see `hyprnux-ui`'s CONTRIBUTING.md,
        // "Layout and shell"): `--nav` picks which nav element
        // occupies the sidebar/rail slot; `--composition` picks how it
        // meets the content column. `ShellComposition::Flush` keeps the
        // sidebar/rail's own `RecessStyle::Tint` recess; `Card`/`Panels`
        // need a *bare* sidebar/rail with no background at all (`None`) —
        // `Panels` wraps it in its own card, `Card` sits it directly on the
        // window glass (see `components::app_shell_composed`).
        let background = match composition {
            ShellComposition::Flush => Some(components::RecessStyle::Tint),
            ShellComposition::Card | ShellComposition::Panels => None,
        };

        let sidebar_widget: Element<'_, Message> = match nav {
            NavStyle::Sidebar => components::sidebar_draggable(
                "Hyprnux UI",
                Some(IconName::Drop),
                nav_items,
                bottom_items,
                background,
                on_drag.clone(),
                theme,
            ),
            NavStyle::Rail => components::sidebar_rail(
                IconName::Drop,
                rail_nav_items,
                vec![primitives::icon_button(
                    if theme.is_dark() {
                        IconName::SunDim
                    } else {
                        IconName::Moon
                    },
                    Message::ToggleTheme,
                    theme,
                )],
                background,
                on_drag.clone(),
                theme,
            ),
        };

        let page_content = match self.current_page {
            Page::Tokens => pages::tokens::view(theme, &self.font_catalog),
            Page::Text => pages::text::view(&self.code_block, theme, self.variant),
            Page::Buttons => pages::buttons::view(theme, self.secondary_button_choice()),
            Page::Icons => pages::icons::view(&self.icon_search_value, &self.icon_library, theme),
            Page::Inputs => pages::inputs::view(
                (&self.text_field_value, &self.path_field_value),
                (&self.search_field_value, self.search_field_key),
                &self.password_field_value,
                self.password_revealed,
                (&self.editor, &self.editor_invalid, &self.editor_disabled),
                &self.secret_demo,
                theme,
            ),
            Page::Selection => iced::widget::column![
                pages::selection::view(
                    (self.selected_chip, &self.filter_chips),
                    self.selected_segment,
                    self.checkbox_checked,
                    self.radio_selected,
                    self.radio_selected_h,
                    (
                        self.menu_button_last,
                        self.sort_choice,
                        self.cli_args.open_sort
                    ),
                    theme,
                ),
                pages::icon_picker::view(&self.icon_picker, theme),
            ]
            .spacing(theme.spacing().lg)
            .into(),
            Page::Indicators => {
                let elapsed = self.indeterminate_started.elapsed();
                let phase = primitives::indeterminate_phase(elapsed);
                let cycle = pages::fingerprint::cycle(elapsed);
                pages::indicators::view(
                    self.progress_value,
                    self.spinner_angle,
                    phase,
                    cycle,
                    theme,
                )
            }
            Page::Fingerprint => {
                let elapsed = self.indeterminate_started.elapsed();
                let phase = primitives::indeterminate_phase(elapsed);
                pages::fingerprint::view(
                    phase,
                    pages::fingerprint::cycle(elapsed),
                    self.variant,
                    theme,
                )
            }
            Page::Dividers => pages::dividers::view(theme),
            Page::Surfaces => pages::surfaces::view(theme),
            Page::DataDisplay => pages::data_display::view(
                self.spinner_angle,
                self.variant,
                self.cli_args.action_bar_scrolled,
                &self.data_display,
                theme,
            ),
            Page::Layout => pages::layout_demo::view(theme, self.variant),
            Page::Feedback => pages::feedback::view(&self.feedback, self.variant, theme),
            Page::Focus => pages::focus::view(theme),
            Page::Fonts => pages::fonts::view(
                &self.fonts,
                self.cli_args.text_size_control.unwrap_or_default(),
                &self.font_picker_catalog,
                self.cli_args.picker_rows.unwrap_or_default(),
                self.cli_args.picker_narrow,
                theme,
            ),
            Page::WindowChrome => pages::window_chrome::view(theme, &self.controller),
            Page::LiquidGlass => pages::liquid_glass::view(theme),
            Page::GlassItems => pages::glass_items::view(
                theme,
                self.glass_compositor_active,
                self.cli_args.clip_offset,
                self.cli_args.open_menu,
            ),
            Page::GlassPresets => pages::glass_presets::view(theme, self.cli_args.glass_preset_all),
            Page::Aspects => pages::aspects::view(theme, self.variant),
            Page::FormControls => pages::form_controls::view(
                &self.form_controls,
                self.cli_args.open_select,
                self.cli_args.number_style.unwrap_or_default(),
                self.cli_args.time_field_style.unwrap_or_default(),
                theme,
            ),
            Page::Navigation => pages::navigation::view(&self.navigation, theme),
            Page::KitchenSink => pages::kitchen_sink::view(&self.kitchen_sink, self.variant, theme),
            Page::Shortcuts => pages::shortcuts::view(
                &self.shortcuts,
                self.cli_args.keycaps_style.unwrap_or_default(),
                theme,
            ),
            Page::AppMenus => pages::app_menus::view(
                &self.app_menus_demo,
                &self.app_menus,
                self.cli_args.open_menu,
                theme,
            ),
            Page::ColorScheme => pages::color_scheme::view(theme, &self.color_scheme),
            Page::Media => pages::media::view(self.skeleton_phase(), self.hero_slides, theme),
            Page::Library => pages::library::view(
                &self.library,
                pages::library::slide_at(self.skeleton_started.elapsed().as_secs_f32()),
                theme,
            ),
            Page::Catalog => pages::catalog::view(
                self.catalog_scroll.map(|offset| offset.y),
                self.spinner_angle,
                self.skeleton_phase(),
                theme,
            ),
            // Drawn as a whole window above, never in the showcase's shell.
            Page::SettingsDomains | Page::SettingsDomainsInside => {
                iced::widget::Space::new().into()
            }
        };

        // No `ShellComposition` draws a separate window-wide title strip
        // (see CONTRIBUTING.md, "Window chrome"): the window controls
        // are one overlay layer `app_shell_composed` places over the top of
        // the sidebar or the content pane, the same
        // `chrome::Controller::controls_overlay` `hyprnux-droplet-gui`/
        // `hyprnux-settings` use. The page header's actions slot stays
        // free, and its title doubles as a drag region.
        let on_chrome_action = |action| Message::Chrome(chrome::Msg::Action(action));
        let controls_overlay = self.controller.controls_overlay(theme, on_chrome_action);
        let cluster = iced::widget::Space::new;
        // Every page gets a scrollable id, `page_scroll_id` — for
        // `--page-scroll`, and on the Inputs page for the live demo of
        // `PageOptions::id` (see `pages::inputs::scroll_anchor_section`'s
        // doc).
        let content: Element<'_, Message> = components::page_with(
            self.current_page.title(),
            page_content,
            components::PageOptions {
                wide: self.current_page.is_wide(),
                actions: Some(cluster().into()),
                on_drag: Some(on_drag),
                id: Some(page_scroll_id(self.current_page)),
            },
            theme,
        );
        // The Feedback page's `side_sheet` demo covers the whole content
        // area (page header + scrollable), right of the sidebar.
        let content = if self.current_page == Page::Feedback {
            pages::feedback::with_side_sheet(content, &self.feedback, theme)
        } else {
            content
        };

        let shell = components::app_shell_composed(
            composition,
            sidebar_widget,
            content,
            controls_overlay,
            theme,
        );

        // Always-present edge/corner resize grab strips while floating
        // — a tiled window is compositor-managed, so `drag_resize` on it
        // would be a no-op anyway. `resize_frame_when` keeps `shell` in the
        // same tree either way, so the floating state arriving after
        // startup does not reset page scroll and focus.
        let shell = components::resize_frame_when(
            shell,
            self.controller.state().floating,
            Message::ResizeWindow,
        );

        // `modal_overlay_maybe`: the page keeps its scroll and
        // focus when the modal opens and closes, since `shell` stays in the
        // same tree either way.
        // `--dialog-veil` (this demo only): the panel in the fixed dialog material over no
        // veil or a blurring one, both keeping the window's transparency; the title says which.
        let (veil_options, panel_options, title) = match self.cli_args.dialog_veil {
            None => (
                components::ModalOptions::default(),
                components::DialogOptions::default(),
                "Modal Overlay Demo",
            ),
            Some(veil) => (
                components::ModalOptions::with_veil(veil),
                components::DialogOptions::named(),
                match veil {
                    components::Veil::None => "No veil, dialog material (--dialog-veil none)",
                    _ => "Blurring veil, dialog material (--dialog-veil blur)",
                },
            ),
        };
        let modal = self.show_modal_demo.then(|| {
            components::confirmation_dialog_panel_with(
                IconName::Info,
                title,
                "This dialog floats over the busy Feedback page as it is, with no veil, via components::modal_overlay_maybe — click outside it or press Escape to dismiss; the page keeps its scroll.",
                "Confirm",
                "Cancel",
                Message::CloseModalDemo,
                Message::CloseModalDemo,
                panel_options,
                theme,
            )
        });
        let veil_options = if self.show_modal_demo {
            veil_options
        } else {
            components::ModalOptions::default()
        };
        let (modal, dismiss) = match (modal, &self.field_modal) {
            (Some(modal), _) => (Some(modal), Message::CloseModalDemo),
            (None, Some(name)) => (
                Some(pages::feedback::field_modal_panel(name, theme)),
                Message::CloseFieldModal,
            ),
            (None, None) => (None, Message::CloseModalDemo),
        };
        let shell =
            components::modal_overlay_maybe_with(shell, modal, Some(dismiss), veil_options, theme);
        // The Media page's gallery viewer, over the whole window.
        let viewer = (self.current_page == Page::Media)
            .then(|| {
                components::gallery_viewer(
                    &pages::media::gallery_items(),
                    self.gallery,
                    Message::GalleryStep,
                    Message::GalleryClose,
                    self.skeleton_phase(),
                    theme,
                )
            })
            .flatten();
        let shell =
            components::modal_overlay_maybe(shell, viewer, Some(Message::GalleryClose), theme);

        if self.show_dialog {
            let dialog = components::confirmation_dialog(
                IconName::Info,
                "Demo Dialog",
                "This is a confirmation dialog from the design system. It uses glass_thick styling with the standard confirm/cancel pattern.",
                "Confirm",
                "Cancel",
                Message::ConfirmDialog,
                Message::CloseDialog,
                theme,
            );
            return iced::widget::stack![shell, dialog].into();
        }

        shell
    }

    fn theme(&self, _window: iced::window::Id) -> Theme {
        self.hyprnux_theme.iced_theme()
    }
}

fn blur_toggle_item<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let icon = if theme.has_blur() {
        IconName::Eye
    } else {
        IconName::EyeSlash
    };
    let label = if theme.has_blur() {
        "Blur ON"
    } else {
        "Blur OFF"
    };

    primitives::button_with_icon(
        icon,
        label,
        primitives::ButtonVariant::Ghost,
        Message::ToggleBlur,
        theme,
    )
}

fn glass_toggle_item<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let icon = if theme.has_glass() {
        IconName::Drop
    } else {
        IconName::EyeSlash
    };
    let label = if theme.has_glass() {
        "Glass ON"
    } else {
        "Glass OFF"
    };

    primitives::button_with_icon(
        icon,
        label,
        primitives::ButtonVariant::Ghost,
        Message::ToggleGlass,
        theme,
    )
}

/// Cycles `GlassIntensity` Clear -> Regular -> Frosted -> Transparent ->
/// Clear. Only
/// meaningful in `MaterialMode::Glass` — shown regardless of current mode
/// (like the other sidebar toggles) since it's cheap to leave visible and
/// the label always states the value it's about to apply.
fn glass_intensity_item<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let label = match theme.glass_intensity() {
        GlassIntensity::Clear => "Glass: Clear",
        GlassIntensity::Regular => "Glass: Regular",
        GlassIntensity::Frosted => "Glass: Frosted",
        GlassIntensity::Transparent => "Glass: Transparent",
    };

    primitives::button_with_icon(
        IconName::Drop,
        label,
        primitives::ButtonVariant::Ghost,
        Message::CycleGlassIntensity,
        theme,
    )
}

/// Cycles `TextLegibility` Standard -> Enhanced -> Maximum -> Standard — see
/// `tokens::colors::TextLegibility`'s doc. Only visibly changes
/// light mode; shown regardless of current mode, same reasoning as
/// `glass_intensity_item`.
fn text_legibility_item<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let label = match theme.text_legibility() {
        TextLegibility::Standard => "Legibility: Standard",
        TextLegibility::Enhanced => "Legibility: Enhanced",
        TextLegibility::Maximum => "Legibility: Maximum",
    };

    primitives::button_with_icon(
        IconName::TextAa,
        label,
        primitives::ButtonVariant::Ghost,
        Message::CycleTextLegibility,
        theme,
    )
}

fn contrast_toggle_item<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let icon = if theme.increase_contrast() {
        IconName::CircleHalf
    } else {
        IconName::Circle
    };
    let label = if theme.increase_contrast() {
        "Contrast: High"
    } else {
        "Contrast: Normal"
    };

    primitives::button_with_icon(
        icon,
        label,
        primitives::ButtonVariant::Ghost,
        Message::ToggleIncreaseContrast,
        theme,
    )
}
