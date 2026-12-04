use iced::widget::{
    button as iced_button, container, mouse_area, opaque, row, text, Shader, Space, Stack,
};
use iced::{Border, Color, Element, Length, Subscription, Theme};

use super::focus::focusable;
use super::glass_item::{glass_item_with_hints, ItemHints};
use crate::hyprland::{hx_dialog_preset, hx_scrim_preset};
use crate::icons::{icon_text, IconName};
use crate::internal::glass_backdrop::BackdropGlassProgram;
use crate::internal::sized_underlay::content_sized_underlay;
use crate::internal::subsurface::{occluder, overlay_hint_shape, OverlayKind};
use crate::primitives::button::{action_frame, action_ring_radius, button_ring_radius};
use crate::primitives::glass::compositor_glass_active;
use crate::primitives::text::recessed_legible_text;
use crate::theme::{
    ButtonSize, ButtonVariant, Elevation, HyprnuxTheme, MaterialMode, OverlayGlass, Role,
    SurfaceLevel,
};
use crate::tokens::alert::{ALERT_FILL_ALPHA_DARK, ALERT_FILL_ALPHA_LIGHT};

mod alert;
mod dialog;
mod modal;
#[cfg(test)]
mod tests;

pub use alert::{alert, alert_action, AlertVariant};
pub use dialog::{
    confirmation_dialog, confirmation_dialog_panel, confirmation_dialog_panel_with, dialog,
    dialog_actions, dialog_actions_styled, dialog_panel, dialog_panel_with, DialogActionKind,
    DialogActionsStyle, DialogMaterial, DialogOptions,
};
pub use modal::{
    dialog_confirm_pressed, escape_pressed, modal_overlay, modal_overlay_maybe,
    modal_overlay_maybe_with, ModalOptions, Veil,
};
