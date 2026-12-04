use iced::keyboard::key;
use iced::Element;

use super::pick_list::{trigger_label_font, trigger_label_right, TriggerMetrics};
use super::slider::{slider_fraction, slider_handle_offset, slider_key_step};
use super::*;
use crate::components::menu_button::menu_row_width;
use crate::internal::text_fade::{line_width, overflow_fade};
use crate::theme::HyprnuxTheme;

/// The natural width holds the widest option uncut in the trigger and
/// in the menu, and no less would.
#[test]
fn the_natural_width_shows_the_widest_option_uncut() {
    crate::fonts::load_vendored_for_tests();
    let theme = HyprnuxTheme::new(true);
    let options = ["Off", "Commande personnalisée", "Suspend"];
    let width = pick_list_natural_width(options, &theme);

    let font = trigger_label_font(&theme);
    let metrics = TriggerMetrics::of(&theme);
    let fits = |width: f32| {
        options.iter().all(|label| {
            let text = line_width(label, font, metrics.label_size);
            overflow_fade(metrics.padding, metrics.label_right(width), text, 0.0).is_none()
                && menu_row_width(label, &theme) <= width
        })
    };
    assert!(fits(width));
    assert!(!fits(width - 1.0));
    assert_eq!(
        width,
        pick_list_natural_width(["Commande personnalisée"], &theme)
    );
    assert_eq!(pick_list_natural_width::<&str>([], &theme), 0.0);
}

#[test]
fn default_format_matches_plain_english_formatting() {
    let f = NumberFormat::default();
    assert_eq!(f.format(40.0, 4.0), "40");
    assert_eq!(f.format(1234.5, 0.5), "1234.5");
    assert_eq!(f.format(-8.0, 4.0), "-8");
}

#[test]
fn fr_fr_format_swaps_decimal_point_and_groups_thousands() {
    let f = NumberFormat::new(',', Some('\u{202f}'));
    assert_eq!(f.format(1234.5, 0.5), "1\u{202f}234,5");
    assert_eq!(f.format(1_000_000.0, 1.0), "1\u{202f}000\u{202f}000");
    assert_eq!(f.format(40.0, 4.0), "40");
}

#[test]
fn negative_values_group_the_magnitude_only() {
    let f = NumberFormat::new('.', Some(' '));
    assert_eq!(f.format(-12345.0, 1.0), "-12 345");
}

// -- trigger label fade geometry --

#[test]
fn trigger_label_right_leaves_room_for_padding_icon_and_gap() {
    assert_eq!(trigger_label_right(200.0, 12.0, 16.0, 8.0), 164.0);
}

#[test]
fn trigger_label_right_clamps_to_padding_on_a_very_narrow_trigger() {
    // The chevron's own reserved space (padding + icon_size + gap = 36)
    // exceeds the whole trigger width (20) — the label area must clamp
    // to `padding`, never invert into a negative-width rectangle.
    assert_eq!(trigger_label_right(20.0, 12.0, 16.0, 8.0), 12.0);
}

/// `pick_list` takes options built in `view` (an owned `Vec`) and a
/// selection pointing into a local: both are dropped before the
/// returned element is, which must compile (hyprnux-settings' translated
/// labels). A bare `None` must still infer `T` from `options`.
#[test]
fn pick_list_takes_owned_options_and_a_short_lived_selection() {
    let theme = HyprnuxTheme::new(true);
    let element: Element<'static, String> = {
        let labels = vec!["Un".to_string(), "Deux".to_string()];
        let current = labels[1].clone();
        pick_list_with_placeholder(
            labels,
            Some(&current),
            String::from("Choisir…"),
            |v| v,
            &theme,
        )
    };
    drop(element);
    // font-scan-allow: this crate's own `pick_list` primitive (it sets the font itself), not iced's.
    let _: Element<'static, String> = pick_list(vec!["A".to_string()], None, |v| v, &theme);
}

#[test]
fn slider_key_step_arrow_right_and_up_increment_by_step_clamped_to_max() {
    assert_eq!(
        slider_key_step(
            &key::Key::Named(key::Named::ArrowRight),
            0.0,
            10.0,
            8.0,
            2.0
        ),
        Some(10.0)
    );
    assert_eq!(
        slider_key_step(&key::Key::Named(key::Named::ArrowUp), 0.0, 10.0, 9.0, 2.0),
        Some(10.0)
    );
}

#[test]
fn slider_key_step_arrow_left_and_down_decrement_by_step_clamped_to_min() {
    assert_eq!(
        slider_key_step(&key::Key::Named(key::Named::ArrowLeft), 0.0, 10.0, 1.0, 2.0),
        Some(0.0)
    );
    assert_eq!(
        slider_key_step(&key::Key::Named(key::Named::ArrowDown), 0.0, 10.0, 5.0, 2.0),
        Some(3.0)
    );
}

#[test]
fn slider_key_step_home_and_end_jump_to_min_and_max() {
    assert_eq!(
        slider_key_step(&key::Key::Named(key::Named::Home), 0.0, 10.0, 5.0, 2.0),
        Some(0.0)
    );
    assert_eq!(
        slider_key_step(&key::Key::Named(key::Named::End), 0.0, 10.0, 5.0, 2.0),
        Some(10.0)
    );
}

#[test]
fn slider_key_step_ignores_every_other_key() {
    assert_eq!(
        slider_key_step(&key::Key::Named(key::Named::Escape), 0.0, 10.0, 5.0, 2.0),
        None
    );
    assert_eq!(
        slider_key_step(&key::Key::Character("a".into()), 0.0, 10.0, 5.0, 2.0),
        None
    );
}

/// `pick_list_disabled`/`pick_list_disabled_with_placeholder` build no
/// `Popover`/`on_select` at all, so unlike every interactive control in
/// `form_controls` their `Message` bound is just `'a`, not `Clone + 'a` —
/// this compiles with a `Message` type that deliberately isn't `Clone`,
/// proving that relaxed bound stays in place.
#[test]
fn pick_list_disabled_does_not_require_message_clone() {
    struct NotClone;

    let theme = HyprnuxTheme::new(true);
    let options = vec!["Un".to_string(), "Deux".to_string()];
    let selected = options[0].clone();

    let element: Element<'_, NotClone> =
        pick_list_disabled(options.as_slice(), Some(&selected), &theme);
    drop(element);

    let element: Element<'_, NotClone> =
        pick_list_disabled_with_placeholder(options.as_slice(), None, "Choisir…", &theme);
    drop(element);
}

// -- slider_disabled geometry --

#[test]
fn slider_fraction_maps_value_into_the_range() {
    assert_eq!(slider_fraction(0.0, 10.0, 5.0), 0.5);
    assert_eq!(slider_fraction(10.0, 20.0, 10.0), 0.0);
    assert_eq!(slider_fraction(10.0, 20.0, 20.0), 1.0);
}

#[test]
fn slider_fraction_clamps_out_of_range_values() {
    assert_eq!(slider_fraction(0.0, 10.0, -3.0), 0.0);
    assert_eq!(slider_fraction(0.0, 10.0, 99.0), 1.0);
}

#[test]
fn slider_fraction_is_zero_for_an_empty_or_inverted_range() {
    assert_eq!(slider_fraction(5.0, 5.0, 5.0), 0.0);
    assert_eq!(slider_fraction(10.0, 0.0, 5.0), 0.0);
}

#[test]
fn slider_handle_offset_keeps_the_handle_inside_the_track() {
    assert_eq!(slider_handle_offset(200.0, 16.0, 0.0), 0.0);
    assert_eq!(slider_handle_offset(200.0, 16.0, 0.5), 92.0);
    assert_eq!(slider_handle_offset(200.0, 16.0, 1.0), 184.0);
}

#[test]
fn disabled_number_inputs_and_slider_build_in_every_style() {
    let theme = HyprnuxTheme::new(true);
    let format = NumberFormat::default();
    let _: Element<'_, ()> = slider_disabled(0.0, 100.0, 50.0, &theme);
    for style in [
        NumberInputStyle::Inline,
        NumberInputStyle::MacOs,
        NumberInputStyle::Ios,
    ] {
        let _: Element<'_, ()> =
            number_input_disabled_styled(4.0, 1.0, Some(" px".into()), &format, style, &theme);
    }
    let _: Element<'_, ()> = number_input_disabled(4.0, 1.0, None, &format, &theme);
}
