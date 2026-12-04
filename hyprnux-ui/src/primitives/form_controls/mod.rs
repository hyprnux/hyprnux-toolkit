//! Form controls: toggles, sliders, pick lists and number inputs, each in a
//! module of its own.
//!
//! Each control has a `*_disabled` twin rather than an `enabled` flag: a
//! disabled control takes no callback, so a caller passes no placeholder
//! closure, some twins need only `Message: 'a` (no `Clone`), and the
//! control leaves the Tab order with no code of its own. The twins share
//! their rendering with the enabled form wherever that form is drawn here
//! (the pick list's trigger is one program with an enabled and a disabled
//! palette).

mod number_input;
mod pick_list;
mod slider;
#[cfg(test)]
mod tests;
mod toggle;

pub(crate) use number_input::decimal_places;
pub use number_input::{
    number_input, number_input_disabled, number_input_disabled_styled, number_input_styled,
    number_input_with_format, NumberFormat, NumberInputStyle,
};
pub use pick_list::{
    pick_list, pick_list_disabled, pick_list_disabled_with_placeholder, pick_list_natural_width,
    pick_list_opened, pick_list_with_placeholder, OptionIcon,
};
pub(crate) use pick_list::{themed_trigger, themed_trigger_disabled};
pub use slider::{slider, slider_disabled, slider_with_release};
pub use toggle::{switch, toggle, toggle_disabled, toggle_disabled_with_tag, toggle_with_tag};
