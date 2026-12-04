//! Dev-time-only tool: exports hyprnux-ui's design tokens (dark + light) to
//! hyprnux-shell's own token file (`config/design-tokens.json` in that
//! component), the single source of truth the shell's `Appearance`
//! service reads at runtime, instead of a hand-maintained copy of
//! `hyprnux-ui`'s Rust tokens that would drift. The shell package itself
//! has no dependency on `hyprnux-ui` — it is not necessarily shipped
//! alongside it; only this dev tool does.
//!
//! From the root of this repository:
//!
//! ```text
//! cargo run --manifest-path tools/design-tokens/Cargo.toml -- <path>
//! ```
//!
//! writes the file to `<path>`; without a path the JSON goes to standard
//! output, to compare with the copy the shell has committed.
//!
//! Every value below comes from `hyprnux-ui`'s *public* API
//! (`hyprnux_ui::theme`, `HyprnuxTheme`). Two pieces of data have no direct
//! public accessor: the glass tint RGB (`internal::colors::glass_tint`) and
//! the opaque-mode fallback alpha per tier (`SurfaceLevel::opaque_floor`)
//! are both `pub(crate)` in that crate. Rather than hardcoding those two
//! (which would reintroduce exactly the kind of silently-drifting copy
//! this tool exists to remove), [`style_of`] derives them anyway, without
//! reaching into `hyprnux_ui::internal`, by reading the `container::Style`
//! that the *public* `HyprnuxTheme::surface_style()` already returns — its
//! resolved `.background`/`.border` fields bake in exactly those values,
//! for exactly this reason (see that method's own doc: "Public so a
//! consumer can build a bespoke container..."). The vendored font family
//! names come from `tokens::FONT_SANS_NAME`/`FONT_MONO_NAME` (plain `&str`
//! companions to the `pub const Font` values, which have no name accessor
//! of their own), and the CSS weight
//! numbers from `tokens::css_weight` over the theme's own `FontWeights`.

use std::env;
use std::fs;

use hyprnux_ui::theme::{Elevation, GlassIntensity, HyprnuxTheme, SurfaceLevel};
use hyprnux_ui::tokens::{css_weight, FONT_MONO_NAME, FONT_SANS_NAME};
use iced::widget::container;
use iced::{Background, Color, Theme};
use serde_json::{Map, Value};

const INTENSITIES: [(&str, GlassIntensity); 4] = [
    ("transparent", GlassIntensity::Transparent),
    ("clear", GlassIntensity::Clear),
    ("regular", GlassIntensity::Regular),
    ("frosted", GlassIntensity::Frosted),
];

const TIERS: [(&str, SurfaceLevel); 4] = [
    ("thin", SurfaceLevel::Thin),
    ("base", SurfaceLevel::Base),
    ("regular", SurfaceLevel::Regular),
    ("thick", SurfaceLevel::Thick),
];

fn hex8(c: Color) -> String {
    format!(
        "#{:02X}{:02X}{:02X}{:02X}",
        (c.r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (c.g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (c.b.clamp(0.0, 1.0) * 255.0).round() as u8,
        (c.a.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

fn hex6(c: Color) -> String {
    format!(
        "#{:02X}{:02X}{:02X}",
        (c.r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (c.g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (c.b.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

/// A material tier's fully-resolved container style. `theme`'s own
/// `material_mode()` (glass vs. opaque — see how the two callers below set
/// it up) decides what alpha ends up baked into `.background`; the tint
/// RGB and border are the same either way. The closure never reads its
/// `&Theme` argument (see `materials::surface_style`), so the value passed
/// here is an arbitrary placeholder.
fn style_of(theme: &HyprnuxTheme, level: SurfaceLevel) -> container::Style {
    let f = theme.surface_style(level, Elevation::Flat);
    f(&Theme::Dark)
}

fn background_of(style: &container::Style) -> Color {
    match style.background {
        Some(Background::Color(c)) => c,
        _ => Color::TRANSPARENT,
    }
}

/// One tier's tokens for one mode: the glass alpha matrix (every
/// [`GlassIntensity`] — via the *public* `SurfaceLevel::glass_alpha`
/// directly, independent of either theme's own configured intensity), the
/// opaque-mode fallback alpha (read off `opaque_theme`, which has
/// `reduce_transparency` forced on), and the border/radius (read off
/// `glass_theme`, alpha-independent).
fn tier_json(
    glass_theme: &HyprnuxTheme,
    opaque_theme: &HyprnuxTheme,
    dark: bool,
    level: SurfaceLevel,
) -> Value {
    let glass_style = style_of(glass_theme, level);
    let opaque_style = style_of(opaque_theme, level);

    let mut alpha = Map::new();
    for (name, intensity) in INTENSITIES {
        alpha.insert(
            name.to_string(),
            Value::from(level.glass_alpha(dark, intensity)),
        );
    }

    let border = glass_style.border;
    let mut border_json = Map::new();
    border_json.insert("color".to_string(), Value::String(hex8(border.color)));
    border_json.insert("width".to_string(), Value::from(border.width));

    let mut out = Map::new();
    out.insert("alpha".to_string(), Value::Object(alpha));
    out.insert(
        "opaqueFloor".to_string(),
        Value::from(background_of(&opaque_style).a),
    );
    out.insert("border".to_string(), Value::Object(border_json));
    out.insert(
        "radius".to_string(),
        Value::from(glass_theme.radii_for(level)),
    );
    Value::Object(out)
}

/// Every token for one dark/light mode.
fn mode_json(dark: bool) -> Value {
    // has_blur = true → material_mode() resolves Glass(_) on this instance
    // (used only for tint/border/radius extraction, all independent of
    // *which* GlassIntensity it happens to be set to).
    let mut glass_theme = HyprnuxTheme::new(true);
    glass_theme.set_dark(dark);

    // reduce_transparency forces MaterialMode::Opaque *without* the
    // increase_contrast boost, so resolve_tier_alpha (pub(crate)) returns
    // SurfaceLevel::opaque_floor (pub(crate)) itself, unmodified.
    let mut opaque_theme = HyprnuxTheme::new(true);
    opaque_theme.set_dark(dark);
    opaque_theme.set_reduce_transparency(true);

    let colors = glass_theme.colors();

    let mut text = Map::new();
    text.insert(
        "primary".to_string(),
        Value::String(hex8(colors.text_primary)),
    );
    text.insert(
        "secondary".to_string(),
        Value::String(hex8(colors.text_secondary)),
    );
    text.insert(
        "tertiary".to_string(),
        Value::String(hex8(colors.text_tertiary)),
    );
    text.insert(
        "disabled".to_string(),
        Value::String(hex8(colors.text_disabled)),
    );
    text.insert(
        "onAccent".to_string(),
        Value::String(hex8(colors.text_on_accent)),
    );
    text.insert("mono".to_string(), Value::String(hex8(colors.text_mono)));

    let mut status = Map::new();
    status.insert("accent".to_string(), Value::String(hex8(colors.accent)));
    status.insert("success".to_string(), Value::String(hex8(colors.success)));
    status.insert("warning".to_string(), Value::String(hex8(colors.warning)));
    status.insert("danger".to_string(), Value::String(hex8(colors.danger)));
    status.insert("info".to_string(), Value::String(hex8(colors.info)));

    let mut border = Map::new();
    border.insert(
        "subtle".to_string(),
        Value::String(hex8(colors.border_subtle)),
    );
    border.insert(
        "emphasis".to_string(),
        Value::String(hex8(colors.border_emphasis)),
    );
    border.insert(
        "focus".to_string(),
        Value::String(hex8(colors.border_focus)),
    );

    let mut interactive = Map::new();
    interactive.insert(
        "hover".to_string(),
        Value::String(hex8(colors.hover_overlay)),
    );
    interactive.insert(
        "pressed".to_string(),
        Value::String(hex8(colors.pressed_overlay)),
    );

    // Glass tint RGB — same for every tier at a given dark/light mode
    // (see the module doc: not directly public, derived via Base's style).
    let base_style = style_of(&glass_theme, SurfaceLevel::Base);
    let tint = hex6(background_of(&base_style));

    let mut tiers = Map::new();
    for (name, level) in TIERS {
        tiers.insert(
            name.to_string(),
            tier_json(&glass_theme, &opaque_theme, dark, level),
        );
    }
    let mut glass = Map::new();
    glass.insert("tint".to_string(), Value::String(tint));
    glass.insert("tiers".to_string(), Value::Object(tiers));

    let mut out = Map::new();
    out.insert("text".to_string(), Value::Object(text));
    out.insert("status".to_string(), Value::Object(status));
    out.insert("border".to_string(), Value::Object(border));
    out.insert("interactive".to_string(), Value::Object(interactive));
    out.insert(
        "highlightTop".to_string(),
        Value::String(hex8(colors.highlight_top)),
    );
    out.insert("scrim".to_string(), Value::String(hex8(colors.scrim)));
    out.insert(
        "surfaceOverlay".to_string(),
        Value::String(hex8(colors.surface_overlay)),
    );
    out.insert("glass".to_string(), Value::Object(glass));
    Value::Object(out)
}

fn main() {
    let reference_theme = HyprnuxTheme::new(true);
    let typography = reference_theme.typography();
    let radii = reference_theme.radii();
    let spacing = reference_theme.spacing();
    let sizing = reference_theme.sizing();

    let mut sizes = Map::new();
    sizes.insert("display".to_string(), Value::from(typography.display));
    sizes.insert(
        "headingLarge".to_string(),
        Value::from(typography.heading_large),
    );
    sizes.insert(
        "headingSmall".to_string(),
        Value::from(typography.heading_small),
    );
    sizes.insert("body".to_string(), Value::from(typography.body));
    sizes.insert("caption".to_string(), Value::from(typography.caption));
    sizes.insert("label".to_string(), Value::from(typography.label));
    sizes.insert("mono".to_string(), Value::from(typography.mono));
    sizes.insert("menu".to_string(), Value::from(typography.menu));
    sizes.insert(
        "windowTitle".to_string(),
        Value::from(typography.window_title),
    );

    let mut families = Map::new();
    families.insert(
        "sans".to_string(),
        Value::String(FONT_SANS_NAME.to_string()),
    );
    families.insert(
        "mono".to_string(),
        Value::String(FONT_MONO_NAME.to_string()),
    );

    let mut weights = Map::new();
    for (name, weight) in [
        ("regular", typography.weights.regular),
        ("medium", typography.weights.medium),
        ("semibold", typography.weights.semibold),
    ] {
        weights.insert(name.to_string(), Value::from(css_weight(weight)));
    }

    let mut typography_json = Map::new();
    typography_json.insert("families".to_string(), Value::Object(families));
    typography_json.insert("weights".to_string(), Value::Object(weights));
    typography_json.insert("sizes".to_string(), Value::Object(sizes));
    // Which formula `heading_small`/`heading_large`/
    // `display` grow with — see `tokens::TitleScaling`'s doc. The
    // reference theme's own default (`Additive`) until the shell reads a
    // real `Appearance`/QA override; this generator has no such input.
    typography_json.insert(
        "titleScaling".to_string(),
        Value::String(typography.title_scaling.as_str().to_string()),
    );

    let mut radii_json = Map::new();
    radii_json.insert("none".to_string(), Value::from(radii.none));
    radii_json.insert("small".to_string(), Value::from(radii.small));
    radii_json.insert("medium".to_string(), Value::from(radii.medium));
    radii_json.insert("large".to_string(), Value::from(radii.large));
    radii_json.insert("pill".to_string(), Value::from(radii.pill));

    let mut spacing_json = Map::new();
    spacing_json.insert("xxs".to_string(), Value::from(spacing.xxs));
    spacing_json.insert("xs".to_string(), Value::from(spacing.xs));
    spacing_json.insert("sm".to_string(), Value::from(spacing.sm));
    spacing_json.insert("md".to_string(), Value::from(spacing.md));
    spacing_json.insert("lg".to_string(), Value::from(spacing.lg));
    spacing_json.insert("xl".to_string(), Value::from(spacing.xl));
    spacing_json.insert("xxl".to_string(), Value::from(spacing.xxl));

    let mut sizing_json = Map::new();
    sizing_json.insert("iconSmall".to_string(), Value::from(sizing.icon_small));
    sizing_json.insert("iconMedium".to_string(), Value::from(sizing.icon_medium));
    sizing_json.insert("iconLarge".to_string(), Value::from(sizing.icon_large));
    sizing_json.insert(
        "controlHeight".to_string(),
        Value::from(sizing.control_height),
    );
    sizing_json.insert(
        "navItemHeight".to_string(),
        Value::from(sizing.nav_item_height),
    );

    let mut modes = Map::new();
    modes.insert("dark".to_string(), mode_json(true));
    modes.insert("light".to_string(), mode_json(false));

    let mut doc = Map::new();
    doc.insert(
        "_comment".to_string(),
        Value::String(
            "This is the shell's own token file. It is generated at dev time by the \
             design-tokens tool of hyprnux-toolkit (tools/design-tokens) from hyprnux-ui's \
             public theme API (see that crate's src/theme.rs, src/tokens/) — the shell has no \
             runtime dependency on hyprnux-ui. Do not hand-edit — run `cargo run --manifest-path \
             tools/design-tokens/Cargo.toml -- <this file>` to regenerate it, or without a path \
             to print it and compare."
                .to_string(),
        ),
    );
    doc.insert("modes".to_string(), Value::Object(modes));
    doc.insert("typography".to_string(), Value::Object(typography_json));
    doc.insert("radii".to_string(), Value::Object(radii_json));
    doc.insert("spacing".to_string(), Value::Object(spacing_json));
    doc.insert("sizing".to_string(), Value::Object(sizing_json));

    let mut text =
        serde_json::to_string_pretty(&Value::Object(doc)).expect("serialize design tokens");
    text.push('\n');

    match env::args().nth(1) {
        Some(path) => {
            if let Err(e) = fs::write(&path, &text) {
                eprintln!("failed to write {path}: {e}");
                std::process::exit(1);
            }
        }
        None => print!("{text}"),
    }
}
