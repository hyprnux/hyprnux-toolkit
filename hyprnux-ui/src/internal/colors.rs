use iced::Color;

/// Engraved text body color for light theme — dark, near-opaque
pub(crate) const ENGRAVED_BODY_LIGHT: Color = Color {
    r: 0.10,
    g: 0.10,
    b: 0.16,
    a: 0.92,
};

/// Engraved text body color for dark theme — light, near-opaque
pub(crate) const ENGRAVED_BODY_DARK: Color = Color {
    r: 0.90,
    g: 0.90,
    b: 0.96,
    a: 0.92,
};

/// Returns the appropriate engraved body color for the given theme mode
pub(crate) fn engraved_body(dark_mode: bool) -> Color {
    if dark_mode {
        ENGRAVED_BODY_DARK
    } else {
        ENGRAVED_BODY_LIGHT
    }
}

/// The scheme's glass tint (opaque RGB) — `hyprnux_appearance`'s surface
/// model owns the values.
pub(crate) fn glass_tint(dark_mode: bool) -> hyprnux_appearance::color::Rgba {
    hyprnux_appearance::surface::glass_tint(dark_mode)
}
