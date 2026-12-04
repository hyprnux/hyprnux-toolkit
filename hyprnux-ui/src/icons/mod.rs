use iced::widget::Text;
use iced::Font;

mod generated;
pub use generated::IconName;

/// Phosphor Regular font bytes, embedded at compile time.
pub const PHOSPHOR_FONT_BYTES: &[u8] = include_bytes!("phosphor/Phosphor.ttf");

/// The iced Font handle for Phosphor icons.
pub const PHOSPHOR_FONT: Font = Font::with_name("Phosphor");

/// Load the Phosphor font into iced's font system, as a task.
///
/// Prefer the application builder's `.font(PHOSPHOR_FONT_BYTES)`, which
/// loads it before the first frame. This task lands a few frames in, and a
/// glyph drawn before it (a checkbox's check mark on the startup page)
/// stays wrong for as long as it's on screen: iced's text cache never
/// re-shapes a live entry.
pub fn load_phosphor_font() -> iced::Task<Result<(), iced::font::Error>> {
    iced::font::load(PHOSPHOR_FONT_BYTES)
}

/// Returns a `Text` widget for a Phosphor icon at the given size.
/// Composable into `row![]` / `column![]` — use `primitives::icon()` when you need an `Element`.
pub fn icon_text<'a>(name: IconName, size: f32) -> Text<'a> {
    iced::widget::text(name.codepoint())
        .font(PHOSPHOR_FONT)
        .size(size)
}

#[cfg(test)]
mod tests;
