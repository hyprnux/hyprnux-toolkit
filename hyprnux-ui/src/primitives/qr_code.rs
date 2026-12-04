//! `qr_code` — a themed QR code, built on iced's own `qr_code` widget
//! (`iced_widget`'s `qr_code` feature, `dep:qrcode`) rather than a
//! hand-rolled canvas renderer, since the built-in widget already covers
//! encoding, a built-in 2-cell quiet zone and its own draw cache.

use iced::widget::container;
use iced::widget::qr_code::{self, QRCode};
use iced::{Border, Color, Element, Length};

use crate::theme::HyprnuxTheme;

/// Encoded QR payload — a bare re-export of iced's own `qr_code::Data`
/// (the same convention `components::tooltip::TooltipPosition` already
/// uses for `iced::widget::tooltip::Position`: no reason to wrap a type
/// this crate adds no behavior to). Kept **caller-owned**, matching iced's
/// own documented usage (`struct State { data: qr_code::Data }`): encoding
/// is real work with its own internal draw cache (`Data::cache`), so it
/// belongs in the caller's state — built once via
/// `QrCodeData::new(payload)` (or `with_error_correction`/`with_version`
/// for an explicit correction level/size) — not redone on every `view()`
/// call, which this stateless primitive has no way to memoize itself.
pub type QrCodeData = qr_code::Data;

/// Renders `data` at an explicit `size` (px, the full square including its
/// backing plate), always on a solid white plate with pure black modules —
/// unlike every other primitive in this crate, this **ignores**
/// `MaterialMode`/theme tint entirely: a QR code must stay reliably
/// scannable when placed over translucent glass or a colored background,
/// and a themed/tinted code risks falling under a scanner's contrast
/// threshold. `theme` is only consulted for the plate's corner radius, so
/// it still sits consistently among this crate's other rounded surfaces.
///
/// The plate's own padding plus iced's built-in 2-cell quiet zone are both
/// folded into `size` — the rendered plate is exactly `size × size`,
/// nothing further to add at the call site.
pub fn qr_code<'a, Message: 'a>(
    data: &'a QrCodeData,
    size: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let padding = theme.spacing().sm;
    let inner_size = (size - padding * 2.0).max(1.0);
    let radius = theme.radii().small;

    let code: Element<'a, Message> = QRCode::new(data)
        .total_size(inner_size)
        .style(|_theme: &iced::Theme| qr_code::Style {
            cell: Color::BLACK,
            background: Color::WHITE,
        })
        .into();

    container(code)
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .padding(padding)
        .align_x(iced::Alignment::Center)
        .align_y(iced::Alignment::Center)
        .style(move |_theme: &iced::Theme| container::Style {
            background: Some(Color::WHITE.into()),
            border: Border {
                radius: radius.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}
