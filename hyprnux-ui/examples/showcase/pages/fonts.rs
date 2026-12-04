//! The "Fonts" showcase page — a control-only mock of two rows from the
//! Settings « Polices » page, in FRENCH (the longest labels, and the
//! language its screenshot benches are captured in).
//! Nothing here is the real Settings page: it demos `primitives::
//! stepped_slider`/`primitives::segmented_control`/`components::
//! option_picker` as *controls*, wired to page-local values that never
//! touch this showcase's own `textScale`/`fontFamily`/`Appearance` (see
//! `--text-scale`/`--font`/`--font-mono` for the axes that actually change
//! this window's own fonts).
//!
//! `--text-size-control slider|segmented` (default `segmented`) picks which
//! of the two text-size controls renders; `--text-size-value F`
//! seeds the demo's initial value (e.g. `1.5`, for a deterministic bench
//! capture at a known stop).
//!
//! `--picker-rows name|sample` (default `sample`) picks the picker's row
//! style; `--picker-open` starts the "Police du texte" picker already open
//! (like `--open-select`) — the "Police à largeur fixe" one always starts
//! closed, so two open panels never overlap; `--picker-query <text>`
//! pre-fills their search box; `--picker-expanded` opens the "Toutes les
//! polices…" collapsible group; `--picker-narrow` pins the "Police à
//! largeur fixe" picker to a 200px width so its rows reliably overflow —
//! see [`mono_font_section`], and `components::option_picker`'s own
//! `fill_line_with_fade` doc, for the right-edge fade.

use iced::font::{Family, Style, Weight};
use iced::widget::{column, container, row, text};
use iced::{Alignment, Element, Font, Length, Task};

use hyprnux_ui::components::{
    focus_search, option_picker, option_picker_update, OptionGroup, OptionPickerConfig,
    OptionPickerEvent, OptionPickerOutcome, OptionPickerState, OptionRow, OptionRowStyle,
};
use hyprnux_ui::fonts::{self, FamilyQuery};
use hyprnux_ui::primitives;
use hyprnux_ui::theme::HyprnuxTheme;

use crate::Message;

/// The 7 text-scale stops — not evenly spaced, exactly what
/// `stepped_slider` is for.
const TEXT_SIZE_STOPS: [f64; 7] = [0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];

/// Captions aligned with [`TEXT_SIZE_STOPS`] by index — blank entries are
/// the middle three stops (`stepped_slider` allows blank labels).
const TEXT_SIZE_LABELS: [&str; 7] = ["Plus petit", "Par défaut", "", "", "", "", "Très grand"];

/// The four named stops of the segmented control — a subset of
/// [`TEXT_SIZE_STOPS`] (that ladder has 7 stops; this one names 4).
const SEGMENTED_OPTIONS: [(&str, f64); 4] = [
    ("Petite", 0.9),
    ("Normale", 1.0),
    ("Grande", 1.25),
    ("Très grande", 1.5),
];

/// The nine DM Sans weights, with the name each face carries.
const DM_SANS_WEIGHTS: [(Weight, &str); 9] = [
    (Weight::Thin, "Thin 100"),
    (Weight::ExtraLight, "ExtraLight 200"),
    (Weight::Light, "Light 300"),
    (Weight::Normal, "Regular 400"),
    (Weight::Medium, "Medium 500"),
    (Weight::Semibold, "SemiBold 600"),
    (Weight::Bold, "Bold 700"),
    (Weight::ExtraBold, "ExtraBold 800"),
    (Weight::Black, "Black 900"),
];

/// The line each DM Sans specimen draws.
const DM_SANS_SPECIMEN: &str = "Pack my box with five dozen liquor jugs";

/// The suggestion candidates for the "Police du texte" picker — only those
/// installed are shown, filtered against [`FontPickerCatalog::text`] by
/// [`text_font_groups`].
const TEXT_SUGGESTIONS: [&str; 6] = [
    "DM Sans",
    "Adwaita Sans",
    "Noto Sans",
    "Open Sans",
    "DejaVu Sans",
    "Liberation Sans",
];

/// The suggestion candidates for the "Police à largeur fixe" picker.
const MONO_SUGGESTIONS: [&str; 5] = [
    "JetBrains Mono",
    "Adwaita Mono",
    "Noto Sans Mono",
    "DejaVu Sans Mono",
    "Liberation Mono",
];

/// The line [`OptionRowStyle::Sample`] draws under each row's label, unless
/// `--picker-sample` overrides it (EN "There was a long silence, of the kind
/// known only to old stones and trees."). hyprnux-settings owns the real, translated copy in
/// its catalog.
const SAMPLE_TEXT: &str =
    "Il y eut un long silence, du genre que seuls connaissent les vieilles pierres et les arbres.";

/// `--picker-rows` — see the module doc.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PickerRowsArg {
    Name,
    #[default]
    Sample,
}

impl From<PickerRowsArg> for OptionRowStyle {
    fn from(value: PickerRowsArg) -> Self {
        match value {
            PickerRowsArg::Name => OptionRowStyle::Name,
            PickerRowsArg::Sample => OptionRowStyle::Sample,
        }
    }
}

/// `--text-size-control` — see the module doc.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextSizeControl {
    /// The 7-stop `stepped_slider` with a « 125 % »-style readout.
    Slider,
    /// The 4-word `segmented_control` (Petite · Normale · Grande · Très
    /// grande) — the default.
    #[default]
    Segmented,
}

/// [`fonts::installed_families`]'s boot-time snapshot for this page's two
/// `option_picker` demos, already resolved to real [`Font`]s
/// ([`fonts::family`]) — both calls this crate's own doc says are
/// **apply-time-only, never from `view()`** (they take the font system's
/// write lock), so this is computed exactly once, in `ShowcaseApp::new`,
/// mirroring `pages::tokens::FontCatalogSummary::compute`'s own doc for
/// the identical reason. `view()`/`text_font_groups`/`mono_font_groups`
/// only ever clone out of this snapshot.
pub struct FontPickerCatalog {
    /// Every installed family able to draw `AaBbZz`, name + resolved
    /// `Font`, sorted case-insensitively (the order `installed_families`
    /// already returns).
    text: Vec<(String, Font)>,
    /// The subset of [`Self::text`] fontdb itself reports as monospaced.
    mono: Vec<(String, Font)>,
}

impl FontPickerCatalog {
    pub fn compute() -> Self {
        let families = fonts::installed_families(&FamilyQuery { covers: "AaBbZz" });
        let mut text = Vec::with_capacity(families.len());
        let mut mono = Vec::new();
        for family in &families {
            let Some(font) = fonts::family(&family.name) else {
                // Present in the catalog scan but not resolvable as a
                // `Font` right now — skip rather than draw an unusable row.
                continue;
            };
            if family.monospace {
                mono.push((family.name.clone(), font));
            }
            text.push((family.name.clone(), font));
        }
        Self { text, mono }
    }
}

/// This page's own demo state — standing in for the Basic "Taille du
/// texte"/"Police du texte"/"Police à largeur fixe" rows. Not `Default`:
/// initial values are a showcase QA concern (`--text-size-value`,
/// `--picker-query`, `--picker-expanded`), set once by `ShowcaseApp::new`.
#[derive(Debug, Clone)]
pub struct FontsState {
    pub text_size_value: f64,
    pub text_font_value: String,
    pub mono_font_value: String,
    pub text_font_picker: OptionPickerState,
    pub mono_font_picker: OptionPickerState,
    /// The sample line under each picker row — [`SAMPLE_TEXT`], or
    /// `--picker-sample`.
    pub sample_text: String,
}

impl FontsState {
    /// `picker_query`/`picker_expanded` seed *both* pickers identically —
    /// this page has no need for the two to diverge, and a single pair of
    /// QA flags covering both keeps `CliArgs` smaller. `picker_open`
    /// applies to the "Police du texte" picker *only* — see the module
    /// doc's `--picker-open` entry (a single flag opening both would
    /// overlap two panels on top of each other).
    pub fn new(
        text_size_value: f64,
        picker_query: Option<&str>,
        picker_expanded: bool,
        picker_open: bool,
        picker_sample: Option<&str>,
    ) -> Self {
        let mut text_font_picker = OptionPickerState {
            open: picker_open,
            ..Default::default()
        };
        let mut mono_font_picker = OptionPickerState::default();
        if let Some(query) = picker_query {
            text_font_picker.search = query.to_string();
            mono_font_picker.search = query.to_string();
        }
        if picker_expanded {
            // Group index 1 — see `text_font_groups`/`mono_font_groups`:
            // 0 is "Suggestions", 1 is the collapsible "Toutes les
            // polices…" group.
            text_font_picker.expanded.insert(1);
            mono_font_picker.expanded.insert(1);
        }
        Self {
            text_size_value,
            text_font_value: "DM Sans".to_string(),
            mono_font_value: "JetBrains Mono".to_string(),
            text_font_picker,
            mono_font_picker,
            sample_text: picker_sample.unwrap_or(SAMPLE_TEXT).to_string(),
        }
    }
}

/// `value * 100`, formatted with the narrow no-break space fr-FR puts
/// before `%` (U+202F, as in Settings' FR pattern `{{value}} %`). This
/// page's own copy: `primitives::NumberFormat` formats a raw number, not a
/// percentage, and a percent formatter isn't a hyprnux-ui primitive (Settings
/// uses its own `format_number` + catalog pattern).
fn format_percent(value: f64) -> String {
    format!("{:.0}\u{202f}%", value * 100.0)
}

/// Builds the "Police du texte" picker's groups fresh from `catalog` — a
/// local, short-lived `Vec` is exactly what `option_picker`'s config is
/// designed to take (see `OptionPickerConfig`'s/`DrawRow`'s own doc on why
/// its rows own their strings rather than borrowing this temporary).
fn text_font_groups(catalog: &FontPickerCatalog) -> Vec<OptionGroup<String>> {
    let suggestions: Vec<OptionRow<String>> = TEXT_SUGGESTIONS
        .iter()
        .filter_map(|name| {
            catalog
                .text
                .iter()
                .find(|(installed, _)| installed == name)
                .map(|(installed, font)| {
                    OptionRow::new(installed.clone(), installed.clone()).font(*font)
                })
        })
        .collect();
    let all: Vec<OptionRow<String>> = catalog
        .text
        .iter()
        .map(|(name, font)| OptionRow::new(name.clone(), name.clone()).font(*font))
        .collect();
    let count = all.len();
    vec![
        OptionGroup::new("Suggestions", suggestions),
        OptionGroup::new("Toutes les polices", all)
            .collapsible(format!("Toutes les polices ({count})")),
    ]
}

/// Same as [`text_font_groups`], for the "Police à largeur fixe" picker.
fn mono_font_groups(catalog: &FontPickerCatalog) -> Vec<OptionGroup<String>> {
    let suggestions: Vec<OptionRow<String>> = MONO_SUGGESTIONS
        .iter()
        .filter_map(|name| {
            catalog
                .mono
                .iter()
                .find(|(installed, _)| installed == name)
                .map(|(installed, font)| {
                    OptionRow::new(installed.clone(), installed.clone()).font(*font)
                })
        })
        .collect();
    let all: Vec<OptionRow<String>> = catalog
        .mono
        .iter()
        .map(|(name, font)| OptionRow::new(name.clone(), name.clone()).font(*font))
        .collect();
    let count = all.len();
    vec![
        OptionGroup::new("Suggestions", suggestions),
        OptionGroup::new("Toutes les polices", all)
            .collapsible(format!("Toutes les polices ({count})")),
    ]
}

pub fn view<'a>(
    state: &'a FontsState,
    control: TextSizeControl,
    catalog: &'a FontPickerCatalog,
    row_style: PickerRowsArg,
    narrow: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    // Whether either picker starts open lives in `state.{text,mono}_font_
    // picker.open` (seeded once by `FontsState::new` from `--picker-open`)
    // — `option_picker` is controlled, so there's no separate "opened"
    // call to branch into here (see that function's own doc).
    column![
        text_size_section(state, control, theme),
        text_font_section(state, catalog, row_style, theme),
        mono_font_section(state, catalog, row_style, narrow, theme),
        dm_sans_family_section(theme),
    ]
    .spacing(theme.spacing().lg)
    .into()
}

/// A DM Sans face at an exact weight and style. The specimens name the
/// family on purpose (not the user's chosen font), since they show what the
/// toolkit embeds.
fn dm_sans(weight: Weight, italic: bool) -> Font {
    // font-scan-allow: the specimens show the embedded DM Sans faces, not the user's font.
    Font {
        family: Family::Name("DM Sans"),
        weight,
        style: if italic { Style::Italic } else { Style::Normal },
        ..Font::DEFAULT
    }
}

/// One specimen line per DM Sans weight, upright then italic: the whole
/// embedded family, as every app loads it from `fonts::EMBEDDED`.
fn dm_sans_family_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let specimen = |weight: Weight, italic: bool| {
        text(DM_SANS_SPECIMEN)
            .font(dm_sans(weight, italic))
            .size(theme.typography().body)
            .style(theme.text_style(theme.colors().text_primary))
    };

    let mut lines = column![].spacing(theme.spacing().xs);
    for (weight, name) in DM_SANS_WEIGHTS {
        lines = lines.push(
            row![
                container(primitives::caption(name, theme)).width(Length::Fixed(110.0)),
                specimen(weight, false),
                specimen(weight, true),
            ]
            .spacing(theme.spacing().md)
            .align_y(Alignment::Center),
        );
    }

    hyprnux_ui::components::section(
        "Famille DM Sans",
        column![
            lines,
            primitives::caption(
                "fonts::EMBEDDED — neuf graisses, droites et italiques, chargées par chaque application avant la première image",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn text_size_section<'a>(
    state: &'a FontsState,
    control: TextSizeControl,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    hyprnux_ui::components::section(
        "Texte",
        column![
            primitives::body("Taille du texte", theme),
            text_size_control(state, control, theme),
            primitives::caption(
                match control {
                    TextSizeControl::Slider =>
                        "stepped_slider(stops, value, labels, on_change, on_release, theme) — --text-size-control slider (default)",
                    TextSizeControl::Segmented =>
                        "segmented_control(items, theme) — --text-size-control segmented",
                },
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn text_size_control<'a>(
    state: &'a FontsState,
    control: TextSizeControl,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    match control {
        TextSizeControl::Slider => row![
            primitives::stepped_slider(
                &TEXT_SIZE_STOPS,
                state.text_size_value,
                &TEXT_SIZE_LABELS,
                Message::FontsTextSizeChanged,
                None,
                theme,
            ),
            primitives::body(&format_percent(state.text_size_value), theme),
        ]
        .spacing(theme.spacing().md)
        .align_y(Alignment::Center)
        .into(),
        TextSizeControl::Segmented => {
            let is_on_list = SEGMENTED_OPTIONS
                .iter()
                .any(|(_, v)| (state.text_size_value - v).abs() < f64::EPSILON);

            let items = SEGMENTED_OPTIONS
                .iter()
                .map(|&(label, value)| {
                    let is_active = (state.text_size_value - value).abs() < f64::EPSILON;
                    (None, label, is_active, Message::FontsTextSizeChanged(value))
                })
                .collect();
            let segmented = primitives::segmented_control(items, theme);

            if is_on_list {
                segmented
            } else {
                column![
                    segmented,
                    primitives::caption(
                        &format!("Personnalisée ({})", format_percent(state.text_size_value)),
                        theme,
                    ),
                ]
                .spacing(theme.spacing().xs)
                .into()
            }
        }
    }
}

fn text_font_section<'a>(
    state: &'a FontsState,
    catalog: &'a FontPickerCatalog,
    row_style: PickerRowsArg,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let groups = text_font_groups(catalog);
    let config = OptionPickerConfig::new(
        &groups,
        Some(&state.text_font_value),
        "Choisir…",
        "Rechercher",
        "Aucun résultat",
        "showcase-fonts-text-picker",
    )
    .row_style(row_style.into())
    .sample_text(&state.sample_text);

    let picker = option_picker(
        &state.text_font_picker,
        config,
        Message::FontsTextFontPicker,
        theme,
    );

    hyprnux_ui::components::section(
        "Police",
        column![
            primitives::body("Police du texte", theme),
            picker,
            primitives::caption(
                "components::option_picker — Suggestions (installées) + Toutes les polices (N), repliable",
                theme,
            ),
            primitives::caption(
                "Keyboard: Tab reaches the trigger, Enter/Space/\u{2193} opens it \
                 (only while closed — a controlled OptionPickerState, so this doesn't re-fire once \
                 open), then the existing arrow/Enter/Escape row navigation applies; Escape returns \
                 focus to the trigger. This page has no fixed --focus-index of its own (too many \
                 controls above it to count reliably without a live screenshot) — --page fonts \
                 then Tab reaches it live.",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn mono_font_section<'a>(
    state: &'a FontsState,
    catalog: &'a FontPickerCatalog,
    row_style: PickerRowsArg,
    narrow: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let groups = mono_font_groups(catalog);
    let config = OptionPickerConfig::new(
        &groups,
        Some(&state.mono_font_value),
        "Choisir…",
        "Rechercher",
        "Aucun résultat",
        "showcase-fonts-mono-picker",
    )
    .row_style(row_style.into())
    .sample_text(&state.sample_text);

    let picker = option_picker(
        &state.mono_font_picker,
        config,
        Message::FontsMonoFontPicker,
        theme,
    );
    // `--picker-narrow`: `option_picker`'s trigger renders
    // `Length::Fill` and its `Popover` matches the panel to that trigger's
    // own width (`match_anchor_width`), so pinning this container narrower
    // than the section reliably overflows `OptionRowStyle::Sample`'s
    // label/sample lines — the row-list right-edge fade this page exists
    // to demo — without depending on the showcase window's own size.
    let picker: Element<'a, Message> = if narrow {
        container(picker).width(Length::Fixed(200.0)).into()
    } else {
        picker
    };

    hyprnux_ui::components::section(
        "Police à largeur fixe",
        column![
            primitives::body("Police à largeur fixe", theme),
            picker,
            primitives::caption(
                "components::option_picker — fed with monospace families only",
                theme
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

/// Applies an [`OptionPickerEvent`] fired by the "Police du texte" picker —
/// `ShowcaseApp::update`'s own `Message::FontsTextFontPicker` arm calls
/// this so the pure reducer (and the config it needs) live next to the
/// state/groups they operate on, not duplicated in `main.rs`. Returns the
/// `Task` the caller's own `update()` should run — `Task::none()` unless
/// the panel just opened, in which case it's [`focus_search`]'s `Task`
/// (opening the panel moves the focus to its search field).
pub fn update_text_font_picker(
    state: &mut FontsState,
    catalog: &FontPickerCatalog,
    event: OptionPickerEvent,
) -> Task<Message> {
    let groups = text_font_groups(catalog);
    let config = OptionPickerConfig::new(
        &groups,
        Some(&state.text_font_value),
        "Choisir…",
        "Rechercher",
        "Aucun résultat",
        "showcase-fonts-text-picker",
    );
    match option_picker_update(&mut state.text_font_picker, &config, event) {
        OptionPickerOutcome::Picked(picked) => {
            state.text_font_value = picked;
            Task::none()
        }
        OptionPickerOutcome::Opened => focus_search("showcase-fonts-text-picker"),
        OptionPickerOutcome::None => Task::none(),
    }
}

/// Same as [`update_text_font_picker`], for the "Police à largeur fixe" one.
pub fn update_mono_font_picker(
    state: &mut FontsState,
    catalog: &FontPickerCatalog,
    event: OptionPickerEvent,
) -> Task<Message> {
    let groups = mono_font_groups(catalog);
    let config = OptionPickerConfig::new(
        &groups,
        Some(&state.mono_font_value),
        "Choisir…",
        "Rechercher",
        "Aucun résultat",
        "showcase-fonts-mono-picker",
    );
    match option_picker_update(&mut state.mono_font_picker, &config, event) {
        OptionPickerOutcome::Picked(picked) => {
            state.mono_font_value = picked;
            Task::none()
        }
        OptionPickerOutcome::Opened => focus_search("showcase-fonts-mono-picker"),
        OptionPickerOutcome::None => Task::none(),
    }
}
