use iced::widget::{column, container, row, text};
use iced::{Background, Border, Color, Element, Length};

use hyprnux_ui::components;
use hyprnux_ui::contrast;
use hyprnux_ui::fonts;
use hyprnux_ui::primitives;
use hyprnux_ui::theme::{Elevation, GlassIntensity, HyprnuxTheme, MaterialMode, SurfaceLevel};
use hyprnux_ui::tokens::Radii;

use crate::Message;

/// A cheap boot-time snapshot of `fonts::installed_families()` — computed
/// exactly once, in `ShowcaseApp::new()` (an update/boot path, never
/// `view()`: `installed_families`'s own doc says it takes the font
/// system's *write* lock and scans every installed face, so calling it
/// every frame would stall text shaping anywhere else in the app for as
/// long as the scan takes), then threaded into [`fonts_section`] through
/// `view()`'s ordinary data flow like any other page's demo state —
/// `hyprnux-settings`' real `FontCatalog` follows the same "once, off the
/// hot path" rule, just with its own startup `Task` instead of a
/// synchronous `new()` call.
pub struct FontCatalogSummary {
    total: usize,
    monospace_total: usize,
    /// First few monospace family names — a cheap sample for this QA
    /// table, not the full catalog (a real font picker, e.g.
    /// `hyprnux-settings`' G1, builds its option list from the whole
    /// `installed_families()` result instead).
    monospace_sample: Vec<String>,
}

impl FontCatalogSummary {
    /// How many names to keep in [`Self::monospace_sample`].
    const SAMPLE_SIZE: usize = 5;

    pub fn compute() -> Self {
        let catalog = fonts::installed_families(&fonts::FamilyQuery { covers: "AaBbZz" });
        let monospace_sample: Vec<String> = catalog
            .iter()
            .filter(|f| f.monospace)
            .take(Self::SAMPLE_SIZE)
            .map(|f| f.name.clone())
            .collect();
        let monospace_total = catalog.iter().filter(|f| f.monospace).count();
        Self {
            total: catalog.len(),
            monospace_total,
            monospace_sample,
        }
    }
}

pub fn view<'a>(theme: &HyprnuxTheme, font_catalog: &FontCatalogSummary) -> Element<'a, Message> {
    column![
        typography_section(theme),
        fonts_section(theme, font_catalog),
        spacing_section(theme),
        radii_section(theme),
        roundness_section(theme),
        elevation_section(theme),
        colors_section(theme),
        accent_preview_section(theme),
        sizing_section(theme),
        motion_section(theme),
        material_mode_section(theme),
        glass_alpha_table_section(theme),
        glass_audit_section(theme),
        contrast_audit_section(theme),
    ]
    .spacing(theme.spacing().lg)
    .into()
}

/// The live type ladder: every role's size, which family it resolved to,
/// and whether that's a fallback rather than the requested name.
/// "Fallback" is derived purely from comparing the already-resolved family
/// name against `theme.font_prefs()`'s raw request (a cheap string
/// comparison — never re-checking the font database from `view()`, which
/// is exactly what `fonts::family`'s doc forbids). `menu`/`window_title`
/// are the only roles that can actually differ from `fonts().text` here
/// (`small` resolves the same as `text` unless a caller passes a distinct
/// `fontFamilySmall`) — this table has no caption/label row of its own
/// since those are shown at their own size already, not sampled at 100%
/// scale like the roles below.
fn typography_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let typo = theme.typography();
    let resolved = theme.fonts();
    let prefs = theme.font_prefs();
    let items = vec![
        (
            "display",
            typo.display,
            resolved.text,
            prefs.family.as_str(),
        ),
        (
            "heading_large",
            typo.heading_large,
            resolved.text,
            prefs.family.as_str(),
        ),
        (
            "heading_small",
            typo.heading_small,
            resolved.text,
            prefs.family.as_str(),
        ),
        ("body", typo.body, resolved.text, prefs.family.as_str()),
        (
            "caption",
            typo.caption,
            resolved.small,
            prefs.small.as_str(),
        ),
        ("label", typo.label, resolved.small, prefs.small.as_str()),
        ("mono", typo.mono, resolved.mono, prefs.mono.as_str()),
        ("menu", typo.menu, resolved.menu, prefs.menu.as_str()),
        (
            "window_title",
            typo.window_title,
            resolved.window_title,
            prefs.window_title.as_str(),
        ),
    ];

    fn family_name(font: iced::Font) -> String {
        match font.family {
            iced::font::Family::Name(name) => name.to_string(),
            other => format!("{other:?}"),
        }
    }

    /// "" (`fontFamilySmall`/`fontFamilyMenu`/`fontFamilyWindowTitle`'s
    /// "same as text" convention) or a name the resolved family doesn't
    /// match (not installed, so `HyprnuxTheme::set_fonts` fell back).
    fn fallback_note(requested: &str, resolved_name: &str) -> &'static str {
        if requested.trim().is_empty() {
            "(same as text)"
        } else if requested != resolved_name {
            "(fallback — not installed)"
        } else {
            ""
        }
    }

    let mut col = column![].spacing(theme.spacing().xs);
    for (name, size, font, requested) in items {
        let resolved_name = family_name(font);
        let note = fallback_note(requested, &resolved_name);
        col = col.push(
            row![
                text(name.to_string())
                    .font(theme.fonts().small)
                    .size(theme.typography().label)
                    .style(theme.text_style(theme.colors().text_secondary))
                    .width(Length::Fixed(120.0)),
                text(format!("{size}px"))
                    .font(theme.fonts().mono)
                    .size(theme.typography().label)
                    .style(theme.text_style(theme.colors().text_mono))
                    .width(Length::Fixed(60.0)),
                text(resolved_name)
                    .font(theme.fonts().mono)
                    .size(theme.typography().label)
                    .style(theme.text_style(theme.colors().text_mono))
                    .width(Length::Fixed(110.0)),
                text(note)
                    .font(theme.fonts().small)
                    .size(theme.typography().label)
                    .style(theme.text_style(theme.colors().text_tertiary))
                    .width(Length::Fixed(150.0)),
                text("The quick brown fox jumps over the lazy dog")
                    .font(font)
                    .size(size)
                    .style(theme.text_style(theme.colors().text_primary)),
            ]
            .spacing(theme.spacing().md)
            .align_y(iced::Alignment::Center),
        );
    }

    components::section("Typography Scale", col, theme)
}

/// Demos the font API: `HyprnuxTheme::fonts()`
/// (resolved families per role), `text_scale()`/`title_scaling()`, and
/// `fonts::installed_families()` (the catalog `hyprnux-settings`' font
/// picker will build its option list from) — `font_catalog` is
/// [`FontCatalogSummary::compute`]'s result, computed once at boot (see
/// that type's doc), never re-derived here.
fn fonts_section<'a>(
    theme: &HyprnuxTheme,
    font_catalog: &FontCatalogSummary,
) -> Element<'a, Message> {
    fn family_label(font: iced::Font) -> String {
        match font.family {
            iced::font::Family::Name(name) => name.to_string(),
            other => format!("{other:?}"),
        }
    }

    let resolved = theme.fonts();
    let role_rows = [
        ("text", family_label(resolved.text)),
        ("mono", family_label(resolved.mono)),
        ("small", family_label(resolved.small)),
        ("menu", family_label(resolved.menu)),
        ("window_title", family_label(resolved.window_title)),
        ("text_scale", format!("{:.0}%", theme.text_scale() * 100.0)),
        ("title_scaling", theme.title_scaling().as_str().to_string()),
    ];

    let mut col = column![].spacing(theme.spacing().xs);
    for (label, value) in role_rows {
        col = col.push(
            row![
                text(label.to_string())
                    .font(theme.fonts().small)
                    .size(theme.typography().label)
                    .style(theme.text_style(theme.colors().text_secondary))
                    .width(Length::Fixed(120.0)),
                text(value)
                    .font(theme.fonts().mono)
                    .size(theme.typography().body)
                    .style(theme.text_style(theme.colors().text_primary)),
            ]
            .spacing(theme.spacing().md)
            .align_y(iced::Alignment::Center),
        );
    }
    col = col.push(
        text(format!(
            "fonts::installed_families(\"AaBbZz\"): {} families ({} monospace)",
            font_catalog.total, font_catalog.monospace_total
        ))
        .font(theme.fonts().small)
        .size(theme.typography().caption)
        .style(theme.text_style(theme.colors().text_secondary)),
    );
    if !font_catalog.monospace_sample.is_empty() {
        col = col.push(
            text(format!(
                "first {}: {}",
                font_catalog.monospace_sample.len(),
                font_catalog.monospace_sample.join(", ")
            ))
            .font(theme.fonts().mono)
            .size(theme.typography().caption)
            .style(theme.text_style(theme.colors().text_secondary)),
        );
    }

    components::section("Fonts", col, theme)
}

fn spacing_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let sp = theme.spacing();
    let items = vec![
        ("xxs", sp.xxs),
        ("xs", sp.xs),
        ("sm", sp.sm),
        ("md", sp.md),
        ("lg", sp.lg),
        ("xl", sp.xl),
        ("xxl", sp.xxl),
    ];

    let mut col = column![].spacing(theme.spacing().xs);
    for (name, value) in items {
        let accent = theme.colors().accent;
        let bar_color = Color::from_rgba(accent.r, accent.g, accent.b, 0.6);
        col = col.push(
            row![
                text(name.to_string())
                    .font(theme.fonts().small)
                    .size(theme.typography().label)
                    .style(theme.text_style(theme.colors().text_secondary))
                    .width(Length::Fixed(40.0)),
                text(format!("{value}px"))
                    .font(theme.fonts().small)
                    .size(theme.typography().label)
                    .style(theme.text_style(theme.colors().text_mono))
                    .width(Length::Fixed(50.0)),
                container(text("").font(theme.fonts().text))
                    .width(Length::Fixed(value))
                    .height(Length::Fixed(16.0))
                    .style(move |_: &iced::Theme| container::Style {
                        background: Some(Background::Color(bar_color)),
                        border: Border::default(),
                        ..Default::default()
                    }),
            ]
            .spacing(theme.spacing().sm)
            .align_y(iced::Alignment::Center),
        );
    }

    components::section("Spacing Scale", col, theme)
}

fn radii_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let r = theme.radii();
    let items = vec![
        ("none", r.none),
        ("small", r.small),
        ("medium", r.medium),
        ("large", r.large),
        ("pill", 24.0), // clamp pill for visual
    ];

    let mut row_items = row![].spacing(theme.spacing().md);
    for (name, radius) in items {
        let border_color = theme.colors().border_emphasis;
        let accent = theme.colors().accent;
        let bg = Color::from_rgba(accent.r, accent.g, accent.b, 0.12);
        row_items = row_items.push(
            column![
                container(text("").font(theme.fonts().text))
                    .width(Length::Fixed(64.0))
                    .height(Length::Fixed(64.0))
                    .style(move |_: &iced::Theme| container::Style {
                        background: Some(Background::Color(bg)),
                        border: Border {
                            color: border_color,
                            width: 1.0,
                            radius: radius.into(),
                        },
                        ..Default::default()
                    }),
                text(name)
                    .font(theme.fonts().small)
                    .size(theme.typography().label)
                    .style(theme.text_style(theme.colors().text_secondary)),
                text(format!("{radius}"))
                    .font(theme.fonts().small)
                    .size(theme.typography().label)
                    .style(theme.text_style(theme.colors().text_mono)),
            ]
            .spacing(theme.spacing().xxs)
            .align_x(iced::Alignment::Center),
        );
    }

    components::section("Border Radii", row_items, theme)
}

fn colors_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let c = theme.colors();

    let semantic_items: Vec<(&str, Color)> = vec![
        ("accent", c.accent),
        ("accent_strong", c.accent_strong),
        ("success", c.success),
        ("warning", c.warning),
        ("danger", c.danger),
        ("info", c.info),
    ];

    let text_items: Vec<(&str, Color)> = vec![
        ("text_primary", c.text_primary),
        ("text_secondary", c.text_secondary),
        ("text_tertiary", c.text_tertiary),
        ("text_disabled", c.text_disabled),
        ("text_on_accent", c.text_on_accent),
        ("text_mono", c.text_mono),
    ];

    let surface_items: Vec<(&str, Color)> = vec![
        ("border_subtle", c.border_subtle),
        ("border_emphasis", c.border_emphasis),
        ("border_focus", c.border_focus),
        ("highlight_top", c.highlight_top),
        ("scrim", c.scrim),
        ("hover_overlay", c.hover_overlay),
        ("pressed_overlay", c.pressed_overlay),
    ];

    let semantic_row = color_row("Semantic", &semantic_items, theme);
    let text_row = color_row("Text", &text_items, theme);
    let surface_row = color_row("Surfaces & States", &surface_items, theme);

    components::section(
        "Color Palette",
        column![semantic_row, text_row, surface_row].spacing(theme.spacing().md),
        theme,
    )
}

fn color_row<'a>(
    label: &'a str,
    items: &[(&str, Color)],
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let mut swatch_row = row![].spacing(theme.spacing().sm);
    for (name, color) in items {
        let c = *color;
        let border_color = theme.colors().border_subtle;
        swatch_row = swatch_row.push(
            column![
                container(text("").font(theme.fonts().text))
                    .width(Length::Fixed(48.0))
                    .height(Length::Fixed(32.0))
                    .style(move |_: &iced::Theme| container::Style {
                        background: Some(Background::Color(c)),
                        border: Border {
                            color: border_color,
                            width: 1.0,
                            radius: 6.0.into(),
                        },
                        ..Default::default()
                    }),
                text(name.to_string())
                    .font(theme.fonts().small)
                    .size(theme.typography().label)
                    .style(theme.text_style(theme.colors().text_secondary)),
            ]
            .spacing(theme.spacing().xxs)
            .align_x(iced::Alignment::Center),
        );
    }

    column![
        text(label)
            .font(theme.fonts().small)
            .size(theme.typography().caption)
            .style(theme.text_style(theme.colors().text_secondary)),
        swatch_row,
    ]
    .spacing(theme.spacing().xs)
    .into()
}

/// `accent` vs `accent_strong`, each with `text_on_accent` sample text
/// rendered on top and its measured contrast ratio underneath — shows at a
/// glance whether the *fill a label actually sits on* (`accent_strong`,
/// primary buttons/selected segments/`avatar`) still reads, which the flat
/// swatches in `colors_section` above don't demonstrate. With no `--accent`
/// override the two columns are pixel-identical (see
/// `HyprnuxTheme::resolve_colors`'s doc) — pass `--accent '#rrggbb'` to see
/// them diverge.
fn accent_preview_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let c = *theme.colors();
    let radius = theme.radii().medium;
    let border_color = theme.colors().border_subtle;

    let mut swatches = row![].spacing(theme.spacing().lg);
    for (label, color) in [("accent", c.accent), ("accent_strong", c.accent_strong)] {
        let ratio = contrast::contrast_ratio(c.text_on_accent, color);
        swatches = swatches.push(
            column![
                container(
                    text("Aa")
                        .font(theme.fonts().text)
                        .size(theme.typography().heading_small)
                        .style(theme.text_style(c.text_on_accent)),
                )
                .width(Length::Fixed(96.0))
                .height(Length::Fixed(56.0))
                .center_x(Length::Fill)
                .center_y(Length::Fill)
                .style(move |_: &iced::Theme| container::Style {
                    background: Some(Background::Color(color)),
                    border: Border {
                        color: border_color,
                        width: 1.0,
                        radius: radius.into(),
                    },
                    ..Default::default()
                }),
                text(label)
                    .font(theme.fonts().small)
                    .size(theme.typography().label)
                    .style(theme.text_style(theme.colors().text_secondary)),
                text(format!("{ratio:.2}:1"))
                    .font(theme.fonts().small)
                    .size(theme.typography().label)
                    .style(theme.text_style(theme.colors().text_mono)),
            ]
            .spacing(theme.spacing().xxs)
            .align_x(iced::Alignment::Center),
        );
    }

    components::section(
        "Accent Preview",
        column![
            swatches,
            primitives::caption(
                "accent — non-text UI (switches, sliders, focus ring, chrome_pin, 3:1 is enough); accent_strong — fills carrying text_on_accent (primary buttons, selected segments, avatar, 4.7:1 target). --accent '#rrggbb' overrides both; see HyprnuxTheme::set_accent.",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn sizing_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let s = theme.sizing();
    let items = vec![
        ("icon_small", s.icon_small),
        ("icon_medium", s.icon_medium),
        ("icon_large", s.icon_large),
        ("title_bar_height", s.title_bar_height),
        ("sidebar_width", s.sidebar_width),
        ("sidebar_collapsed_width", s.sidebar_collapsed_width),
        ("control_height", s.control_height),
        ("input_height", s.input_height),
        ("button_height", s.button_height),
        ("button_height_small", s.button_height_small),
        ("nav_item_height", s.nav_item_height),
        ("toggle_size", s.toggle_size),
        ("badge_height", s.badge_height),
        ("chrome_dot", s.chrome_dot),
        ("chrome_cell", s.chrome_cell),
        ("chrome_edge", s.chrome_edge),
        ("chrome_band", s.chrome_band),
        ("gutter", s.gutter),
        ("reading_width", s.reading_width),
        ("scrollbar_width", s.scrollbar_width),
    ];

    let mut col = column![].spacing(theme.spacing().xxs);
    for (name, value) in items {
        col = col.push(
            row![
                text(name)
                    .font(theme.fonts().small)
                    .size(theme.typography().label)
                    .style(theme.text_style(theme.colors().text_secondary))
                    .width(Length::Fixed(160.0)),
                text(format!("{value}px"))
                    .font(theme.fonts().small)
                    .size(theme.typography().label)
                    .style(theme.text_style(theme.colors().text_mono)),
            ]
            .spacing(theme.spacing().sm),
        );
    }

    components::section("Sizing Tokens", col, theme)
}

fn motion_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let m = theme.motion();
    let items = vec![
        ("duration_fast", m.duration_fast_ms, "hover, focus"),
        ("duration_normal", m.duration_normal_ms, "expand, collapse"),
        (
            "duration_slow",
            m.duration_slow_ms,
            "page transitions, modals",
        ),
    ];

    let mut col = column![].spacing(theme.spacing().xxs);
    for (name, value, usage) in items {
        col = col.push(
            row![
                text(name)
                    .font(theme.fonts().small)
                    .size(theme.typography().label)
                    .style(theme.text_style(theme.colors().text_secondary))
                    .width(Length::Fixed(140.0)),
                text(format!("{value}ms"))
                    .font(theme.fonts().small)
                    .size(theme.typography().label)
                    .style(theme.text_style(theme.colors().text_mono))
                    .width(Length::Fixed(60.0)),
                text(usage)
                    .font(theme.fonts().small)
                    .size(theme.typography().label)
                    .style(theme.text_style(theme.colors().text_disabled)),
            ]
            .spacing(theme.spacing().sm),
        );
    }
    col = col.push(primitives::caption(
        "theme.motion() — resolves every duration above to 0ms when reduce_motion is on \
         (Appearance::reduceMotion, or the showcase's own --reduce-motion QA flag)",
        theme,
    ));

    components::section("Motion Tokens", col, theme)
}

fn roundness_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let factors = [0.0_f32, 1.0, 1.5];

    let mut row_items = row![].spacing(theme.spacing().lg);
    for factor in factors {
        let radii = Radii::scaled(factor);
        let border_color = theme.colors().border_emphasis;
        let accent = theme.colors().accent;
        let bg = Color::from_rgba(accent.r, accent.g, accent.b, 0.12);

        let mut swatches = row![].spacing(theme.spacing().sm);
        for (label, radius) in [
            ("small", radii.small),
            ("medium", radii.medium),
            ("large", radii.large),
        ] {
            swatches = swatches.push(
                column![
                    container(text("").font(theme.fonts().text))
                        .width(Length::Fixed(56.0))
                        .height(Length::Fixed(56.0))
                        .style(move |_: &iced::Theme| container::Style {
                            background: Some(Background::Color(bg)),
                            border: Border {
                                color: border_color,
                                width: 1.0,
                                radius: radius.into(),
                            },
                            ..Default::default()
                        }),
                    text(label)
                        .font(theme.fonts().small)
                        .size(theme.typography().label)
                        .style(theme.text_style(theme.colors().text_tertiary)),
                ]
                .spacing(theme.spacing().xxs)
                .align_x(iced::Alignment::Center),
            );
        }

        row_items = row_items.push(
            column![
                text(format!("roundness {factor}"))
                    .font(theme.fonts().small)
                    .size(theme.typography().caption)
                    .style(theme.text_style(theme.colors().text_secondary)),
                swatches,
            ]
            .spacing(theme.spacing().xs),
        );
    }

    components::section(
        "Roundness (Radii::scaled)",
        column![
            text("0.0 collapses to true square; 1.0 is the default scale; 1.5 is the roundest.")
                .font(theme.fonts().small)
                .size(theme.typography().caption)
                .style(theme.text_style(theme.colors().text_tertiary)),
            row_items,
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn elevation_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let tiles = [
        (
            "Recessed",
            "Sidebar / nav well — same Thin glass, ambient shading at the seam, no shadow",
            Elevation::Recessed,
        ),
        ("Flat", "Content plane — no shadow at all", Elevation::Flat),
        (
            "Raised",
            "Primary actions, floating toolbars, popovers — real drop shadow",
            Elevation::Raised,
        ),
        (
            "Overlay",
            "Dialogs / sheets — largest, darkest shadow, over a scrim",
            Elevation::Overlay,
        ),
    ];

    let mut row_items = row![].spacing(theme.spacing().lg);
    for (name, description, elevation) in tiles {
        let style = theme.surface_style(SurfaceLevel::Thin, elevation);
        let tile = container(text("").font(theme.fonts().text))
            .width(Length::Fixed(96.0))
            .height(Length::Fixed(64.0))
            .style(style);

        row_items = row_items.push(
            column![
                container(tile).padding(theme.spacing().md),
                text(name)
                    .font(theme.fonts().small)
                    .size(theme.typography().label)
                    .style(theme.text_style(theme.colors().text_primary)),
                text(description)
                    .font(theme.fonts().small)
                    .size(theme.typography().caption)
                    .style(theme.text_style(theme.colors().text_tertiary))
                    .width(Length::Fixed(160.0)),
            ]
            .spacing(theme.spacing().xxs)
            .align_x(iced::Alignment::Center),
        );
    }

    components::section("Elevation & Shadows", row_items, theme)
}

fn contrast_audit_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let entries = contrast::audit_theme(theme);

    // Condense to (role, tier) -> worst ratio + overall pass, per the
    // showcase spec (full backdrop/scenario detail lives in the audit
    // module's own tests).
    let mut rows: Vec<(&'static str, SurfaceLevel, f32, bool)> = Vec::new();
    for entry in &entries {
        if let Some(existing) = rows
            .iter_mut()
            .find(|(role, tier, _, _)| *role == entry.role && *tier == entry.tier)
        {
            existing.2 = existing.2.min(entry.ratio);
            existing.3 = existing.3 && entry.pass;
        } else {
            rows.push((entry.role, entry.tier, entry.ratio, entry.pass));
        }
    }

    let mut col = column![row![
        text("role")
            .font(theme.fonts().small)
            .size(theme.typography().label)
            .style(theme.text_style(theme.colors().text_tertiary))
            .width(Length::Fixed(140.0)),
        text("tier")
            .font(theme.fonts().small)
            .size(theme.typography().label)
            .style(theme.text_style(theme.colors().text_tertiary))
            .width(Length::Fixed(100.0)),
        text("worst ratio")
            .font(theme.fonts().small)
            .size(theme.typography().label)
            .style(theme.text_style(theme.colors().text_tertiary))
            .width(Length::Fixed(100.0)),
        text("result")
            .font(theme.fonts().small)
            .size(theme.typography().label)
            .style(theme.text_style(theme.colors().text_tertiary)),
    ]
    .spacing(theme.spacing().sm)]
    .spacing(theme.spacing().xxs);

    for (role, tier, ratio, pass) in rows {
        let tier_name = match tier {
            SurfaceLevel::Base => "Base",
            SurfaceLevel::Thin => "Thin",
            SurfaceLevel::Regular => "Regular",
            SurfaceLevel::Thick => "Thick",
        };
        let result_color = if pass {
            theme.colors().success
        } else {
            theme.colors().danger
        };
        let result_label = if pass { "PASS" } else { "FAIL" };

        col = col.push(
            row![
                text(role)
                    .font(theme.fonts().mono)
                    .size(theme.typography().caption)
                    .style(theme.text_style(theme.colors().text_primary))
                    .width(Length::Fixed(140.0)),
                text(tier_name)
                    .font(theme.fonts().small)
                    .size(theme.typography().caption)
                    .style(theme.text_style(theme.colors().text_secondary))
                    .width(Length::Fixed(100.0)),
                text(format!("{ratio:.2}:1"))
                    .font(theme.fonts().mono)
                    .size(theme.typography().caption)
                    .style(theme.text_style(theme.colors().text_mono))
                    .width(Length::Fixed(100.0)),
                text(result_label)
                    .font(theme.fonts().small)
                    .size(theme.typography().caption)
                    .style(theme.text_style(result_color)),
            ]
            .spacing(theme.spacing().sm)
            .align_y(iced::Alignment::Center),
        );
    }

    let failing = contrast::failures(&entries).len();
    let summary = if failing == 0 {
        format!(
            "All {} pairings pass (floor + minimum-vibrancy clamp, black/mid-gray/white backdrops).",
            entries.len()
        )
    } else {
        format!(
            "{failing} of {} pairings fail — see rows above.",
            entries.len()
        )
    };

    components::section(
        "Contrast Audit — Opaque fallback (contrast::audit_theme)",
        column![
            text(summary)
                .font(theme.fonts().small)
                .size(theme.typography().caption)
                .style(theme.text_style(theme.colors().text_secondary)),
            col,
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

/// Reports the theme's current `MaterialMode` — which table (`Glass` +
/// intensity, or `Opaque`) every surface in the app is actually reading its
/// alpha from right now, and why (capability vs. accessibility override).
fn material_mode_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let (mode_label, reason) = match theme.material_mode() {
        MaterialMode::Glass(intensity) => (
            format!("Glass ({})", intensity_label(intensity)),
            "Compositor blur or shader glass is available, and no accessibility override is forcing Opaque.".to_string(),
        ),
        MaterialMode::Opaque => {
            let reason = if theme.increase_contrast() {
                "increase_contrast is on."
            } else if theme.reduce_transparency() {
                "reduce_transparency is on."
            } else {
                "no compositor blur and no shader glass — nothing to show translucent tint over."
            };
            ("Opaque (fallback)".to_string(), reason.to_string())
        }
    };

    components::section(
        "Material Mode (theme.material_mode())",
        column![
            row![
                text("resolved:")
                    .font(theme.fonts().small)
                    .size(theme.typography().label)
                    .style(theme.text_style(theme.colors().text_tertiary))
                    .width(Length::Fixed(80.0)),
                text(mode_label)
                    .font(theme.fonts().mono)
                    .size(theme.typography().body)
                    .style(theme.text_style(theme.colors().text_primary)),
            ]
            .spacing(theme.spacing().sm)
            .align_y(iced::Alignment::Center),
            text(reason)
                .font(theme.fonts().small)
                .size(theme.typography().caption)
                .style(theme.text_style(theme.colors().text_tertiary)),
        ]
        .spacing(theme.spacing().xs),
        theme,
    )
}

fn intensity_label(intensity: GlassIntensity) -> &'static str {
    match intensity {
        GlassIntensity::Transparent => "Transparent",
        GlassIntensity::Clear => "Clear",
        // The default level in both dark and light mode
        // — see the caption below the table.
        GlassIntensity::Regular => "Regular*",
        GlassIntensity::Frosted => "Frosted",
    }
}

const GLASS_INTENSITIES: [GlassIntensity; 4] = [
    GlassIntensity::Transparent,
    GlassIntensity::Clear,
    GlassIntensity::Regular,
    GlassIntensity::Frosted,
];

const GLASS_TIERS: [(&str, SurfaceLevel); 4] = [
    ("Thin", SurfaceLevel::Thin),
    ("Base", SurfaceLevel::Base),
    ("Regular", SurfaceLevel::Regular),
    ("Thick", SurfaceLevel::Thick),
];

/// The shipped `GlassIntensity` tint-alpha table (`tokens::glass`) for the
/// theme's current dark/light mode — one row per tier, one column per
/// intensity.
fn glass_alpha_table_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let dark = theme.is_dark();

    let mut header = row![text("tier")
        .font(theme.fonts().small)
        .size(theme.typography().label)
        .style(theme.text_style(theme.colors().text_tertiary))
        .width(Length::Fixed(80.0))]
    .spacing(theme.spacing().md);
    for intensity in GLASS_INTENSITIES {
        header = header.push(
            text(intensity_label(intensity))
                .font(theme.fonts().small)
                .size(theme.typography().label)
                .style(theme.text_style(theme.colors().text_tertiary))
                .width(Length::Fixed(80.0)),
        );
    }

    let mut col = column![header].spacing(theme.spacing().xxs);
    for (name, tier) in GLASS_TIERS {
        let mut r = row![text(name)
            .font(theme.fonts().mono)
            .size(theme.typography().caption)
            .style(theme.text_style(theme.colors().text_primary))
            .width(Length::Fixed(80.0))]
        .spacing(theme.spacing().md)
        .align_y(iced::Alignment::Center);
        for intensity in GLASS_INTENSITIES {
            let alpha = tier.glass_alpha(dark, intensity);
            r = r.push(
                text(format!("{alpha:.2}"))
                    .font(theme.fonts().mono)
                    .size(theme.typography().caption)
                    .style(theme.text_style(theme.colors().text_mono))
                    .width(Length::Fixed(80.0)),
            );
        }
        col = col.push(r);
    }

    let title = format!(
        "Glass Tint Alpha — {} mode (tokens::glass::glass_alpha)",
        if dark { "dark" } else { "light" }
    );

    components::section(
        &title,
        column![
            text("Starting values tuned from screenshots against the real hyprglass plugin — not an AA floor. See the audit below.")
                .font(theme.fonts().small)
                .size(theme.typography().caption)
                .style(theme.text_style(theme.colors().text_tertiary)),
            col,
            text("* Regular (\"Standard\" in Settings) is the default level in both dark and light mode.")
                .font(theme.fonts().small)
                .size(theme.typography().caption)
                .style(theme.text_style(theme.colors().text_tertiary)),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

/// `contrast::audit_glass` for all three intensities at once — one table
/// per intensity, condensed to worst ratio per role/tier like the Opaque
/// audit above. Only the `text_primary`/`mid_gray` row is a hard guarantee
/// (see `contrast::audit_glass`'s doc); every other row is reported, not
/// asserted, and colored accordingly.
fn glass_audit_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let mut sections = column![].spacing(theme.spacing().md);

    for intensity in GLASS_INTENSITIES {
        let entries = contrast::audit_glass(theme, intensity);

        let mut rows: Vec<(&'static str, SurfaceLevel, f32, bool, bool)> = Vec::new();
        for entry in &entries {
            match rows
                .iter_mut()
                .find(|(role, tier, _, _, _)| *role == entry.role && *tier == entry.tier)
            {
                Some(existing) => {
                    existing.2 = existing.2.min(entry.ratio);
                    existing.3 = existing.3 && entry.pass;
                    existing.4 = existing.4 || entry.asserted;
                }
                None => rows.push((
                    entry.role,
                    entry.tier,
                    entry.ratio,
                    entry.pass,
                    entry.asserted,
                )),
            }
        }

        let mut col = column![row![
            text("role")
                .font(theme.fonts().small)
                .size(theme.typography().label)
                .style(theme.text_style(theme.colors().text_tertiary))
                .width(Length::Fixed(130.0)),
            text("tier")
                .font(theme.fonts().small)
                .size(theme.typography().label)
                .style(theme.text_style(theme.colors().text_tertiary))
                .width(Length::Fixed(90.0)),
            text("worst ratio")
                .font(theme.fonts().small)
                .size(theme.typography().label)
                .style(theme.text_style(theme.colors().text_tertiary))
                .width(Length::Fixed(90.0)),
            text("result")
                .font(theme.fonts().small)
                .size(theme.typography().label)
                .style(theme.text_style(theme.colors().text_tertiary)),
        ]
        .spacing(theme.spacing().sm)]
        .spacing(theme.spacing().xxs);

        for (role, tier, ratio, pass, asserted) in rows {
            let tier_name = match tier {
                SurfaceLevel::Base => "Base",
                SurfaceLevel::Thin => "Thin",
                SurfaceLevel::Regular => "Regular",
                SurfaceLevel::Thick => "Thick",
            };
            let result_color = if pass {
                theme.colors().success
            } else if asserted {
                theme.colors().danger
            } else {
                theme.colors().warning
            };
            let result_label = if pass {
                "PASS"
            } else if asserted {
                "FAIL"
            } else {
                "reported"
            };

            col = col.push(
                row![
                    text(role)
                        .font(theme.fonts().mono)
                        .size(theme.typography().caption)
                        .style(theme.text_style(theme.colors().text_primary))
                        .width(Length::Fixed(130.0)),
                    text(tier_name)
                        .font(theme.fonts().small)
                        .size(theme.typography().caption)
                        .style(theme.text_style(theme.colors().text_secondary))
                        .width(Length::Fixed(90.0)),
                    text(format!("{ratio:.2}:1"))
                        .font(theme.fonts().mono)
                        .size(theme.typography().caption)
                        .style(theme.text_style(theme.colors().text_mono))
                        .width(Length::Fixed(90.0)),
                    text(result_label)
                        .font(theme.fonts().small)
                        .size(theme.typography().caption)
                        .style(theme.text_style(result_color)),
                ]
                .spacing(theme.spacing().sm)
                .align_y(iced::Alignment::Center),
            );
        }

        sections = sections.push(components::section(
            &format!("{} intensity", intensity_label(intensity)),
            col,
            theme,
        ));
    }

    components::section(
        "Glass Audit (contrast::audit_glass)",
        column![
            text("Only text_primary over mid_gray is asserted (see doc comment); black/white and every other role are reported for QA, colored amber when unmet rather than red.")
                .font(theme.fonts().small)
                .size(theme.typography().caption)
                .style(theme.text_style(theme.colors().text_secondary)),
            sections,
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}
