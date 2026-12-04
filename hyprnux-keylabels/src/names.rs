//! [`KbNames`]: the keyboard Hyprland compiles its bind keymap from.

use crate::Error;

/// The layout used when Hyprland's `input:kb_layout` is empty. Hyprland's own
/// default is `us`, and libxkbcommon would pick `us` too; naming it keeps the
/// result from depending on `XKB_DEFAULT_LAYOUT`.
pub const FALLBACK_LAYOUT: &str = "us";

/// What `hyprctl getoption -j` answers in `str` for an empty string option,
/// which is what an unset `kb_variant`, `kb_model` or `kb_options` holds
/// (and an unset `kb_file` or `kb_rules`). Read it as the empty string.
pub const GETOPTION_EMPTY: &str = "[[EMPTY]]";

/// The four RMLVO names a keymap is compiled from (the rules are always
/// `evdev`).
///
/// Hyprland matches a bind against its keyboard's FIRST layout only, so
/// [`KbNames::new`] keeps the first entry of the comma lists `kb_layout` and
/// `kb_variant` (`"us,fr"` is `us`). `kb_model` and `kb_options` are taken
/// whole: they are not per-layout lists (options are comma-separated, and all
/// of them apply).
///
/// Only these four global options are read. Hyprland can also build its
/// keymap from `input:kb_file` (a whole `.xkb`), from `input:kb_rules`, or
/// from a keyboard's own `device { kb_layout = … }`; labels computed from
/// these names would then be wrong without an error. [`trusted_names`]
/// gives the names only when none of those applies.
///
/// [`trusted_names`]: crate::trusted_names
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KbNames {
    /// One layout (`fr`). [`KbNames::new`] never leaves it empty; set empty
    /// by hand, it compiles as libxkbcommon's built-in `us`.
    pub layout: String,
    /// The layout's variant (`oss`), empty for its default one.
    pub variant: String,
    /// The keyboard model (`pc105`), empty for libxkbcommon's default.
    pub model: String,
    /// XKB options (`caps:escape,compose:ralt`), possibly empty.
    pub options: String,
}

impl KbNames {
    /// From Hyprland's four raw option strings, as `input:kb_layout`,
    /// `input:kb_variant`, `input:kb_model` and `input:kb_options` hold them.
    ///
    /// An empty first layout is [`FALLBACK_LAYOUT`]. A variant list shorter
    /// than the layout list, or none, leaves the first layout on its default
    /// variant. Every name is trimmed.
    pub fn new(layout: &str, variant: &str, model: &str, options: &str) -> KbNames {
        let layout = first_entry(layout);
        KbNames {
            layout: if layout.is_empty() {
                FALLBACK_LAYOUT.to_string()
            } else {
                layout
            },
            variant: first_entry(variant),
            model: model.trim().to_string(),
            options: options.trim().to_string(),
        }
    }

    /// From the four `hyprctl getoption input:<x> -j` answers, each shaped
    /// `{"option": "input:kb_layout", "str": "fr,us", "set": true}`, then as
    /// [`KbNames::new`].
    ///
    /// Hyprland answers an empty string option, set or not, with `"str":
    /// "[[EMPTY]]"`; that marker reads as the empty string, so an unset
    /// variant is the layout's default one and an unset layout is
    /// [`FALLBACK_LAYOUT`]. An unset non-empty option answers its default
    /// string, `"set": false`.
    ///
    /// An answer that isn't JSON, or has no string `str` (an unknown option
    /// answers plain text), is [`Error::Getoption`].
    pub fn from_getoption_json(
        layout_json: &str,
        variant_json: &str,
        model_json: &str,
        options_json: &str,
    ) -> Result<KbNames, Error> {
        Ok(KbNames::new(
            &getoption_str("input:kb_layout", layout_json)?,
            &getoption_str("input:kb_variant", variant_json)?,
            &getoption_str("input:kb_model", model_json)?,
            &getoption_str("input:kb_options", options_json)?,
        ))
    }
}

/// The first entry of a comma list, trimmed: `"fr,us"` is `fr`, `",us"` and
/// `""` are empty.
fn first_entry(list: &str) -> String {
    list.split(',')
        .next()
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// The `str` field of one `getoption -j` answer for `option`, as given,
/// [`GETOPTION_EMPTY`] read as the empty string; [`Error::Getoption`] when
/// the answer isn't JSON with a string `str`.
pub fn getoption_str(option: &'static str, answer: &str) -> Result<String, Error> {
    serde_json::from_str::<serde_json::Value>(answer)
        .ok()
        .and_then(|value| {
            let value = value.get("str")?.as_str()?;
            Some(if value.trim() == GETOPTION_EMPTY {
                String::new()
            } else {
                value.to_string()
            })
        })
        .ok_or_else(|| Error::Getoption {
            option,
            answer: answer.to_string(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(option: &str, value: &str) -> String {
        format!(r#"{{"option": "{option}", "str": "{value}", "set": true }}"#)
    }

    #[test]
    fn the_first_layout_and_variant_are_kept() {
        let names = KbNames::new("us,fr", "dvorak,oss", "pc105", "caps:escape,compose:ralt");
        assert_eq!(names.layout, "us");
        assert_eq!(names.variant, "dvorak");
        assert_eq!(names.model, "pc105");
        assert_eq!(names.options, "caps:escape,compose:ralt");
    }

    #[test]
    fn an_empty_layout_is_us() {
        assert_eq!(KbNames::new("", "", "", "").layout, "us");
        assert_eq!(KbNames::new(" ,fr", "", "", "").layout, "us");
    }

    #[test]
    fn a_short_variant_list_leaves_the_default_variant() {
        assert_eq!(KbNames::new("fr,us", "", "", "").variant, "");
        assert_eq!(KbNames::new("fr,us", ",dvorak", "", "").variant, "");
        assert_eq!(KbNames::new("fr,us", "oss", "", "").variant, "oss");
    }

    #[test]
    fn names_are_trimmed() {
        let names = KbNames::new(" fr , us", " oss ", " pc105 ", " caps:escape ");
        assert_eq!(
            names,
            KbNames {
                layout: "fr".into(),
                variant: "oss".into(),
                model: "pc105".into(),
                options: "caps:escape".into(),
            }
        );
    }

    #[test]
    fn getoption_answers_are_read_from_their_str_field() {
        let names = KbNames::from_getoption_json(
            &answer("input:kb_layout", "ch,us"),
            &answer("input:kb_variant", "fr,"),
            &answer("input:kb_model", ""),
            &answer("input:kb_options", "grp:alt_shift_toggle"),
        )
        .unwrap();
        assert_eq!(names, KbNames::new("ch", "fr", "", "grp:alt_shift_toggle"));
    }

    fn unset(option: &str) -> String {
        format!(r#"{{"option": "{option}", "str": "[[EMPTY]]", "set": false }}"#)
    }

    #[test]
    fn the_empty_marker_is_an_empty_name() {
        let names = KbNames::from_getoption_json(
            &answer("input:kb_layout", "fr"),
            &unset("input:kb_variant"),
            &unset("input:kb_model"),
            &unset("input:kb_options"),
        )
        .unwrap();
        assert_eq!(names, KbNames::new("fr", "", "", ""));
    }

    #[test]
    fn an_empty_marker_layout_is_us() {
        let names = KbNames::from_getoption_json(
            &unset("input:kb_layout"),
            &unset("input:kb_variant"),
            &unset("input:kb_model"),
            &unset("input:kb_options"),
        )
        .unwrap();
        assert_eq!(names, KbNames::new("us", "", "", ""));
    }

    #[test]
    fn an_answer_without_a_string_str_is_an_error() {
        let ok = answer("input:kb_variant", "");
        for bad in [
            r#"{"option": "input:kb_layout", "set": true }"#,
            r#"{"option": "input:kb_layout", "int": 3, "set": true }"#,
            r#"{"option": "input:kb_layout", "str": 3, "set": true }"#,
            "no such option",
            "",
        ] {
            assert_eq!(
                KbNames::from_getoption_json(bad, &ok, &ok, &ok),
                Err(Error::Getoption {
                    option: "input:kb_layout",
                    answer: bad.to_string(),
                }),
                "{bad:?}"
            );
        }
        let err = KbNames::from_getoption_json(&ok, &ok, &ok, "{}").unwrap_err();
        assert!(matches!(
            err,
            Error::Getoption {
                option: "input:kb_options",
                ..
            }
        ));
    }

    #[test]
    fn an_escaped_str_is_unescaped() {
        let names = KbNames::from_getoption_json(
            r#"{"option": "input:kb_layout", "str": "fr,us", "set": true }"#,
            &answer("input:kb_variant", ""),
            &answer("input:kb_model", ""),
            &answer("input:kb_options", ""),
        )
        .unwrap();
        assert_eq!(names.layout, "fr");
    }
}
