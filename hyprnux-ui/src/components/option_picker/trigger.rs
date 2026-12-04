//! What the closed trigger shows.

use crate::primitives::form_controls::OptionIcon;
use crate::theme::HyprnuxTheme;
use iced::Font;

use super::OptionPickerConfig;

/// The current value's own label/font (falling back to
/// [`OptionPickerConfig::unavailable_label`], then
/// [`OptionPickerConfig::trigger_placeholder`]) — `option_picker` module doc's "the trigger
/// shows the current value's label, drawn in that option's font".
pub(super) fn resolve_trigger<T: PartialEq>(
    config: &OptionPickerConfig<'_, T>,
    theme: &HyprnuxTheme,
) -> TriggerLabel {
    let ui_font = theme.text_at_weight(theme.typography().weights.regular);
    if let Some(current) = config.current {
        for group in config.groups {
            if let Some(option) = group.options.iter().find(|option| option.value == *current) {
                return TriggerLabel {
                    text: option.label.clone(),
                    font: option.font.unwrap_or(ui_font),
                    leading: option.leading.clone(),
                    placeholder: false,
                };
            }
        }
        if let Some(label) = config.unavailable_label {
            return TriggerLabel {
                text: label.to_string(),
                font: ui_font,
                leading: None,
                placeholder: false,
            };
        }
    }
    TriggerLabel {
        text: config.trigger_placeholder.to_string(),
        font: ui_font,
        leading: None,
        placeholder: true,
    }
}

/// What the closed trigger shows: the chosen option's label, font and icon,
/// or a placeholder.
#[derive(Debug, PartialEq)]
pub(super) struct TriggerLabel {
    pub(super) text: String,
    pub(super) font: Font,
    pub(super) leading: Option<OptionIcon>,
    pub(super) placeholder: bool,
}
