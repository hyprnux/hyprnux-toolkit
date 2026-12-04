//! `keycaps` — renders a [`Shortcut`] as one rounded key per element.
//! Every key shows its [`KeyLabels`]-supplied word, since Hyprland runs on
//! non-Mac keyboards and this crate has no i18n of its own to hardcode a
//! glyph set into — except SUPER, which shows the glyph the theme's
//! [`SuperKeyStyle`] picks (`Text` keeps the word).
//!
//! Three visual variants behind [`KeycapsStyle`] (the showcase's
//! `--keycaps-style 1|2|3` flag): `Outlined`, `Raised` (default), `Inline`.
//! See that enum's doc for each look.

use iced::widget::{container, row, svg, text};
use iced::{Background, Border, Color, Element, Padding, Vector};

use crate::shortcut::{Key, KeyLabels, ModifierKey, Shortcut};
use crate::theme::{Elevation, FontRole, HyprnuxTheme, SurfaceLevel};
use hyprnux_appearance::appearance::SuperKeyStyle;

/// One keycap's content: its word, or SUPER's glyph.
#[derive(Debug, PartialEq)]
enum Cap {
    Label(String),
    Glyph(&'static svg::Handle),
}

/// The glyph a style draws SUPER with (`assets/keys/`, single-color shapes
/// on a 16x16 box, recolored to the keycap's ink), `None` for `Text`.
/// Each handle is built once: `svg::Handle::from_memory` hashes its bytes.
fn glyph_handle(style: SuperKeyStyle) -> Option<&'static svg::Handle> {
    use std::sync::LazyLock;
    static COMMAND: LazyLock<svg::Handle> = LazyLock::new(|| {
        svg::Handle::from_memory(include_bytes!("../../assets/keys/command.svg").as_slice())
    });
    static HYPRNUX: LazyLock<svg::Handle> = LazyLock::new(|| {
        svg::Handle::from_memory(include_bytes!("../../assets/keys/hyprnux.svg").as_slice())
    });
    static TUX: LazyLock<svg::Handle> = LazyLock::new(|| {
        svg::Handle::from_memory(include_bytes!("../../assets/keys/tux.svg").as_slice())
    });
    static WINDOW_GLYPH: LazyLock<svg::Handle> = LazyLock::new(|| {
        svg::Handle::from_memory(include_bytes!("../../assets/keys/window-glyph.svg").as_slice())
    });
    match style {
        SuperKeyStyle::Text => None,
        SuperKeyStyle::Command => Some(&COMMAND),
        SuperKeyStyle::Hyprnux => Some(&HYPRNUX),
        SuperKeyStyle::Tux => Some(&TUX),
        SuperKeyStyle::WindowGlyph => Some(&WINDOW_GLYPH),
    }
}

/// `glyph` at `size` px square, drawn in `ink`.
fn super_glyph<'a, Message: 'a>(
    glyph: &'static svg::Handle,
    size: f32,
    ink: Color,
) -> Element<'a, Message> {
    svg(glyph.clone())
        .width(size)
        .height(size)
        .style(move |_theme, _status| svg::Style { color: Some(ink) })
        .into()
}

/// [`keycaps_styled`] at [`KeycapsStyle::default`] (`Raised`) — the form
/// most callers want. Kept as its own function (rather than growing a
/// style parameter) for the same reason `number_input`/`number_input_
/// with_format` do: every existing call site keeps compiling unchanged
/// once a style axis is added.
pub fn keycaps<'a, Message: 'a>(
    shortcut: &Shortcut,
    labels: &KeyLabels,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    keycaps_styled(shortcut, labels, KeycapsStyle::default(), theme)
}

/// Visual style for [`keycaps`] — the `--keycaps-style 1|2|3` A/B in the
/// showcase's Shortcuts page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeycapsStyle {
    /// `1` — macOS System Settings' keyboard-shortcut look: each
    /// key a small rounded rectangle, a hairline border and a subtle fill
    /// (`SurfaceLevel::Regular`'s own tokens, radius pulled down to
    /// `radii().small`), a small gap between keys, no `+` glyph between
    /// them.
    Outlined,
    /// `2` (default: it reads as keys in both themes, where `Outlined`
    /// fades on dark glass and `Inline` loses the key metaphor) — each key
    /// looks like a physical keycap seen from above: same fill as
    /// `Outlined`, plus a small downward drop shadow (reusing
    /// `Elevation::Raised`'s shadow color, geometry scaled down to
    /// spacing tokens rather than that elevation's own floating-toolbar
    /// size) and a slightly stronger border, so it reads as sitting just
    /// above the surface rather than flush with it.
    #[default]
    Raised,
    /// `3` — one capsule, the names joined by `" + "`, lighter/text-like:
    /// no fill, a hairline border only, `text_secondary` ink at caption
    /// size — closer to a plain description than a set of buttons.
    Inline,
}

/// [`keycaps`] at an explicit [`KeycapsStyle`]. Resolves the shortcut's
/// display keys once (already collapsed for the modifier-tap case — see
/// [`Shortcut::keys`]), maps each through `labels`, then hands the label
/// list to the style-specific layout function.
pub fn keycaps_styled<'a, Message: 'a>(
    shortcut: &Shortcut,
    labels: &KeyLabels,
    style: KeycapsStyle,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    keycaps_impl(
        shortcut,
        labels,
        style,
        theme.super_key_style(),
        false,
        theme,
    )
}

/// [`keycaps_styled`] with SUPER drawn in `super_style` rather than the
/// theme's — e.g. to preview each [`SuperKeyStyle`] side by side.
pub fn keycaps_with_super_style<'a, Message: 'a>(
    shortcut: &Shortcut,
    labels: &KeyLabels,
    style: KeycapsStyle,
    super_style: SuperKeyStyle,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    keycaps_impl(shortcut, labels, style, super_style, false, theme)
}

/// The dimmed [`keycaps_styled`], for `shortcut_field_disabled`: label ink
/// `text_disabled`; `Outlined`/`Raised` key fills at alpha x0.6 (the
/// `input_style` disabled rule), `Raised`'s drop shadow at alpha x0.6 with
/// its border `border_subtle`; `Inline`'s ink `text_disabled`. Same layout as
/// the enabled form.
pub(crate) fn keycaps_styled_disabled<'a, Message: 'a>(
    shortcut: &Shortcut,
    labels: &KeyLabels,
    style: KeycapsStyle,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    keycaps_impl(
        shortcut,
        labels,
        style,
        theme.super_key_style(),
        true,
        theme,
    )
}

fn keycaps_impl<'a, Message: 'a>(
    shortcut: &Shortcut,
    labels: &KeyLabels,
    style: KeycapsStyle,
    super_style: SuperKeyStyle,
    disabled: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let caps = caps_for(shortcut, labels, super_style);

    match style {
        KeycapsStyle::Outlined => keycaps_outlined(&caps, disabled, theme),
        KeycapsStyle::Raised => keycaps_raised(&caps, disabled, theme),
        KeycapsStyle::Inline => keycaps_inline(&caps, disabled, theme),
    }
}

/// Each key's cap: its label, SUPER's glyph unless `super_style` is
/// `Text`.
fn caps_for(shortcut: &Shortcut, labels: &KeyLabels, super_style: SuperKeyStyle) -> Vec<Cap> {
    shortcut
        .keys()
        .into_iter()
        .map(|k| match k {
            Key::Modifier(ModifierKey::Super) => match glyph_handle(super_style) {
                Some(glyph) => Cap::Glyph(glyph),
                None => Cap::Label(labels.label_for(k)),
            },
            k => Cap::Label(labels.label_for(k)),
        })
        .collect()
}

/// Multiplies a container style's solid fill alpha by `factor` (a gradient
/// or missing background is left alone) — the disabled-fill rule.
fn scale_fill_alpha(style: &mut container::Style, factor: f32) {
    if let Some(Background::Color(color)) = &mut style.background {
        color.a *= factor;
    }
}

/// Sizes shared by `Outlined`/`Raised`'s per-key text — caption-sized
/// (KDE "Small" role), medium weight (reads as a label, not body copy),
/// already `textScale`-aware since `theme.typography()` derives its sizes
/// from the same `FontPrefs` scale everything else does — no separate
/// scaling logic needed here.
///
/// `LineHeight::Relative(1.0)`, as `components::layout`'s nav item labels
/// use: iced's default 1.3 line box adds its extra leading above the
/// glyphs, which left each key's label sitting visibly low in its cap.
fn key_label<'a, Message: 'a>(
    cap: &Cap,
    disabled: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let ink = if disabled {
        theme.colors().text_disabled
    } else {
        theme.colors().text_primary
    };
    let label = match cap {
        // The glyph fills the label's own line box (caption size, line
        // height 1.0), so a glyph cap is exactly as tall as a word cap.
        Cap::Glyph(glyph) => return super_glyph(glyph, theme.typography().caption, ink),
        Cap::Label(label) => label,
    };
    text(label.to_string())
        .font(theme.font_at_weight(FontRole::Small, theme.typography().weights.medium))
        .size(theme.typography().caption)
        .line_height(text::LineHeight::Relative(1.0))
        .style(theme.text_style(ink))
        .into()
}

/// The padding around a key's label: `[xxs, sm]`, with the label moved up
/// by about 8% of its size, in whole pixels. Its 1.0 line box is
/// centered, but capitals, which most key labels are, sit low in it: the
/// font's ascent above the capitals is larger than its descent below the
/// baseline. Measured on screen (DM Sans, caption 12px): 4px above a "C",
/// 2px below. Text lands on whole pixels, so a fractional
/// nudge would round away.
fn key_padding(theme: &HyprnuxTheme) -> Padding {
    let nudge = (theme.typography().caption * 0.08).round();
    Padding {
        top: theme.spacing().xxs - nudge,
        bottom: theme.spacing().xxs + nudge,
        left: theme.spacing().sm,
        right: theme.spacing().sm,
    }
}

/// `KeycapsStyle::Outlined` — see that variant's doc.
fn keycaps_outlined<'a, Message: 'a>(
    labels: &[Cap],
    disabled: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let radius = theme.radii().small;

    let mut caps = row![].spacing(theme.spacing().xxs);
    for label in labels {
        // Built fresh per key rather than shared: `surface_style`'s
        // returned closure captures no non-`Copy` state (just resolved
        // primitives), but isn't itself `Copy`, so a loop of `move`
        // closures each needs its own instance.
        let fill_style = theme.surface_style(SurfaceLevel::Regular, Elevation::Flat);
        let style = move |t: &iced::Theme| {
            let mut resolved = fill_style(t);
            resolved.border.radius = radius.into();
            if disabled {
                scale_fill_alpha(&mut resolved, 0.6);
            }
            resolved
        };
        caps = caps.push(
            container(key_label(label, disabled, theme))
                .padding(key_padding(theme))
                .style(style),
        );
    }
    caps.align_y(iced::Alignment::Center).into()
}

/// `KeycapsStyle::Raised` — see that variant's doc. The drop shadow reuses
/// `Elevation::Raised`'s own color (so it's the same "one light source,
/// top-left" ink the rest of the crate's raised surfaces use, not a new
/// literal), with `offset`/`blur_radius` scaled down to this element's own
/// size via spacing tokens — `Elevation::Raised`'s shipped geometry
/// (`offset (0, 6)`, `blur 20`) is tuned for floating toolbars/popovers,
/// far too large for a small keycap chip.
///
/// No top-highlight strip (the technique `components::surfaces::
/// raised` uses via `internal::shading::top_highlight`): that helper is a
/// `Length::Fill` layer, sized for a surface that already fills its parent
/// — stacking it under a `Length::Shrink` keycap needs the stack's own
/// size pinned to the key's measured size first, which isn't exercised
/// anywhere else in this crate.
fn keycaps_raised<'a, Message: 'a>(
    labels: &[Cap],
    disabled: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let radius = theme.radii().small;
    let mut shadow = theme.shadow(Elevation::Raised);
    shadow.offset = Vector::new(0.0, theme.spacing().xxs * 0.5);
    shadow.blur_radius = theme.spacing().xxs;
    if disabled {
        shadow.color.a *= 0.6;
    }
    let border_color = if disabled {
        theme.colors().border_subtle
    } else {
        theme.colors().border_emphasis
    };

    let mut caps = row![].spacing(theme.spacing().sm);
    for label in labels {
        // See `keycaps_outlined`'s comment: built fresh per key.
        let fill_style = theme.surface_style(SurfaceLevel::Regular, Elevation::Flat);
        let style = move |t: &iced::Theme| {
            let mut resolved = fill_style(t);
            resolved.border = Border {
                color: border_color,
                width: 1.0,
                radius: radius.into(),
            };
            resolved.shadow = shadow;
            if disabled {
                scale_fill_alpha(&mut resolved, 0.6);
            }
            resolved
        };
        caps = caps.push(
            container(key_label(label, disabled, theme))
                .padding(key_padding(theme))
                .style(style),
        );
    }
    caps.align_y(iced::Alignment::Center).into()
}

/// `KeycapsStyle::Inline` — see that variant's doc.
fn keycaps_inline<'a, Message: 'a>(
    caps: &[Cap],
    disabled: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let radius = theme.radii().pill;
    let border_color = theme.colors().border_subtle;

    let ink = if disabled {
        theme.colors().text_disabled
    } else {
        theme.colors().text_secondary
    };
    let word = |label: String| -> Element<'a, Message> {
        text(label)
            .font(theme.fonts().small)
            .size(theme.typography().caption)
            .style(theme.text_style(ink))
            .into()
    };
    // The names joined by " + ", SUPER's glyph in its place.
    let mut content = row![].align_y(iced::Alignment::Center);
    for (i, cap) in caps.iter().enumerate() {
        if i > 0 {
            content = content.push(word(" + ".to_string()));
        }
        content = content.push(match cap {
            Cap::Label(label) => word(label.clone()),
            Cap::Glyph(glyph) => super_glyph(glyph, theme.typography().caption, ink),
        });
    }

    container(content)
        .padding([theme.spacing().xxs, theme.spacing().sm])
        .style(move |_t: &iced::Theme| container::Style {
            background: None,
            border: Border {
                color: border_color,
                width: 1.0,
                radius: radius.into(),
            },
            ..Default::default()
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SUPER takes the style's glyph, every other key its word.
    #[test]
    fn super_shows_the_chosen_glyph_and_other_keys_their_word() {
        let shortcut = Shortcut::parse("SUPER + T");
        let labels = KeyLabels::default();
        assert_eq!(
            caps_for(&shortcut, &labels, SuperKeyStyle::Tux),
            vec![
                Cap::Glyph(glyph_handle(SuperKeyStyle::Tux).unwrap()),
                Cap::Label("T".to_string())
            ]
        );
        assert_eq!(
            caps_for(&shortcut, &labels, SuperKeyStyle::Text),
            vec![Cap::Label("Super".to_string()), Cap::Label("T".to_string())]
        );
    }

    /// Every glyph is one of `assets/keys/`'s 16x16 SVGs.
    #[test]
    fn every_glyph_style_has_its_svg() {
        for style in [
            SuperKeyStyle::Command,
            SuperKeyStyle::Hyprnux,
            SuperKeyStyle::Tux,
            SuperKeyStyle::WindowGlyph,
        ] {
            let handle = glyph_handle(style).expect("a glyph");
            let iced::advanced::svg::Data::Bytes(bytes) = handle.data() else {
                panic!("{style:?}: embedded bytes");
            };
            let svg = std::str::from_utf8(bytes).unwrap();
            assert!(
                svg.starts_with("<svg") && svg.contains(r#"viewBox="0 0 16 16""#),
                "{style:?}"
            );
        }
        assert!(glyph_handle(SuperKeyStyle::Text).is_none());
    }
}
