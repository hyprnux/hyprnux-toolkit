//! [`trusted_names`]: whether Hyprland's bind keymap is the one the four
//! global keyboard options name, so that labels computed from them are right.

use crate::names::{getoption_str, GETOPTION_EMPTY};
use crate::{Error, KbNames};

/// Hyprland's raw answers [`trusted_names`] decides from, each the stdout of
/// one `hyprctl` call, as given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HyprlandAnswers<'a> {
    /// `hyprctl getoption input:kb_layout -j`.
    pub kb_layout: &'a str,
    /// `hyprctl getoption input:kb_variant -j`.
    pub kb_variant: &'a str,
    /// `hyprctl getoption input:kb_model -j`.
    pub kb_model: &'a str,
    /// `hyprctl getoption input:kb_options -j`.
    pub kb_options: &'a str,
    /// `hyprctl getoption input:kb_file -j`.
    pub kb_file: &'a str,
    /// `hyprctl getoption input:kb_rules -j`.
    pub kb_rules: &'a str,
    /// `hyprctl devices -j`.
    pub devices: &'a str,
}

/// The names Hyprland compiles its bind keymap from, when labels computed
/// from them can be trusted: `Ok(None)` when its keymap may come from
/// something else, and labels would then be wrong without an error.
///
/// Every `getoption` answer's `str` is trimmed, [`GETOPTION_EMPTY`]
/// (`[[EMPTY]]`) read as the empty string. Then:
///
/// 1. `input:kb_file` (a whole `.xkb`) or `input:kb_rules` not empty:
///    `Ok(None)`.
/// 2. Each entry of the `keyboards` array of `hyprctl devices -j`, main or
///    not, must hold `layout`, `variant`, `model` and `options` as strings
///    equal, read the same way, to the global `kb_layout`, `kb_variant`,
///    `kb_model` and `kb_options`, whole (`"fr,us"` is compared as such, not
///    as `fr`), and an empty `rules`. A keyboard with its own
///    `device { kb_layout = … }` or `kb_rules` differs, and Hyprland matches
///    its binds in its own keymap. Any difference, a missing or non-string
///    field, a `devices` answer that isn't JSON or has no `keyboards` array:
///    `Ok(None)`. An empty array leaves the globals.
/// 3. Otherwise the names, as [`KbNames::from_getoption_json`] makes them
///    from the four answers.
///
/// A `getoption` answer (any of the six) that isn't JSON with a string
/// `str` is [`Error::Getoption`]: Hyprland didn't answer as it does.
///
/// [`GETOPTION_EMPTY`]: crate::GETOPTION_EMPTY
pub fn trusted_names(answers: &HyprlandAnswers<'_>) -> Result<Option<KbNames>, Error> {
    let option = |name: &'static str, answer: &str| -> Result<String, Error> {
        Ok(getoption_str(name, answer)?.trim().to_string())
    };
    let globals = [
        option("input:kb_layout", answers.kb_layout)?,
        option("input:kb_variant", answers.kb_variant)?,
        option("input:kb_model", answers.kb_model)?,
        option("input:kb_options", answers.kb_options)?,
    ];
    let file = option("input:kb_file", answers.kb_file)?;
    let rules = option("input:kb_rules", answers.kb_rules)?;
    if !file.is_empty() || !rules.is_empty() || !keyboards_follow(answers.devices, &globals) {
        return Ok(None);
    }
    let [layout, variant, model, options] = &globals;
    Ok(Some(KbNames::new(layout, variant, model, options)))
}

/// Whether every keyboard of a `hyprctl devices -j` answer has the global
/// `[layout, variant, model, options]` and no rules of its own. An answer of
/// another shape doesn't.
fn keyboards_follow(devices: &str, globals: &[String; 4]) -> bool {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(devices) else {
        return false;
    };
    let Some(keyboards) = value.get("keyboards").and_then(|k| k.as_array()) else {
        return false;
    };
    let expected = [
        ("layout", globals[0].as_str()),
        ("variant", globals[1].as_str()),
        ("model", globals[2].as_str()),
        ("options", globals[3].as_str()),
        ("rules", ""),
    ];
    keyboards.iter().all(|keyboard| {
        expected.iter().all(|&(field, global)| {
            keyboard
                .get(field)
                .and_then(|own| own.as_str())
                .map(|own| match own.trim() {
                    GETOPTION_EMPTY => "",
                    own => own,
                })
                .is_some_and(|own| own == global)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(option: &str, value: &str) -> String {
        format!(
            r#"{{"option": "{option}", "str": "{value}", "set": {} }}"#,
            value != "[[EMPTY]]"
        )
    }

    /// One keyboard of `hyprctl devices -j`, every field Hyprland gives.
    fn keyboard(name: &str, layout: &str, variant: &str, main: bool) -> serde_json::Value {
        serde_json::json!({
            "address": "0x5578989630a0",
            "name": name,
            "rules": "",
            "model": "",
            "layout": layout,
            "variant": variant,
            "options": "",
            "active_layout_index": 0,
            "active_keymap": "English (Macintosh, ABC, ANSI)",
            "capsLock": false,
            "numLock": true,
            "main": main,
        })
    }

    /// The 14 keyboards of a real laptop, all on `us`/`mac`.
    fn laptop() -> Vec<serde_json::Value> {
        [
            "video-bus",
            "sof-soundwire-jack",
            "video-bus-1",
            "intel-hid-events",
            "intel-hid-5-button-array",
            "power-button",
            "sleep-button",
            "dell-privacy-driver",
            "dell-wmi-hotkeys",
            "at-translated-set-2-keyboard",
            "keyd-virtual-keyboard",
            "ydotoold-virtual-device",
            "clavier-de-test",
            "casque-de-test-(avrcp)",
        ]
        .iter()
        .map(|name| keyboard(name, "us", "mac", *name == "keyd-virtual-keyboard"))
        .collect()
    }

    fn devices(keyboards: Vec<serde_json::Value>) -> String {
        serde_json::json!({
            "mice": [],
            "keyboards": keyboards,
            "tablets": [],
            "touch": [],
            "switches": [],
        })
        .to_string()
    }

    /// The answers of a session on `us`/`mac`, every other option unset.
    struct Session {
        layout: String,
        variant: String,
        model: String,
        options: String,
        file: String,
        rules: String,
        devices: String,
    }

    impl Session {
        fn us_mac() -> Session {
            Session {
                layout: answer("input:kb_layout", "us"),
                variant: answer("input:kb_variant", "mac"),
                model: answer("input:kb_model", "[[EMPTY]]"),
                options: answer("input:kb_options", "[[EMPTY]]"),
                file: answer("input:kb_file", "[[EMPTY]]"),
                rules: answer("input:kb_rules", "[[EMPTY]]"),
                devices: devices(laptop()),
            }
        }

        fn trusted(&self) -> Result<Option<KbNames>, Error> {
            trusted_names(&HyprlandAnswers {
                kb_layout: &self.layout,
                kb_variant: &self.variant,
                kb_model: &self.model,
                kb_options: &self.options,
                kb_file: &self.file,
                kb_rules: &self.rules,
                devices: &self.devices,
            })
        }
    }

    #[test]
    fn keyboards_that_all_follow_the_globals_are_trusted() {
        let session = Session::us_mac();
        assert_eq!(laptop().len(), 14);
        assert_eq!(
            session.trusted(),
            Ok(Some(KbNames::new("us", "mac", "", "")))
        );
    }

    #[test]
    fn the_names_are_those_of_the_four_answers() {
        let mut session = Session::us_mac();
        session.layout = answer("input:kb_layout", " fr,us ");
        session.variant = answer("input:kb_variant", "oss,");
        session.options = answer("input:kb_options", "caps:escape");
        let mut keyboards = laptop();
        for keyboard in &mut keyboards {
            keyboard["layout"] = "fr,us".into();
            keyboard["variant"] = " oss, ".into();
            keyboard["options"] = "caps:escape".into();
        }
        session.devices = devices(keyboards);
        let expected = KbNames::from_getoption_json(
            &session.layout,
            &session.variant,
            &session.model,
            &session.options,
        )
        .unwrap();
        assert_eq!(expected, KbNames::new("fr", "oss", "", "caps:escape"));
        assert_eq!(session.trusted(), Ok(Some(expected)));
    }

    #[test]
    fn a_keymap_file_or_other_rules_are_not_trusted() {
        let mut session = Session::us_mac();
        session.file = answer("input:kb_file", "/home/u/my.xkb");
        assert_eq!(session.trusted(), Ok(None));
        let mut session = Session::us_mac();
        session.rules = answer("input:kb_rules", "base");
        assert_eq!(session.trusted(), Ok(None));
        // Spaces only are empty.
        let mut session = Session::us_mac();
        session.rules = answer("input:kb_rules", "  ");
        assert!(session.trusted().unwrap().is_some());
    }

    #[test]
    fn one_keyboard_with_its_own_variant_is_not_trusted() {
        let mut session = Session::us_mac();
        let mut keyboards = laptop();
        // Not the main one: every keyboard counts.
        keyboards[12]["variant"] = "".into();
        session.devices = devices(keyboards);
        assert_eq!(session.trusted(), Ok(None));
    }

    #[test]
    fn each_field_of_a_keyboard_counts() {
        for (field, own) in [
            ("layout", "de"),
            ("variant", "dvorak"),
            ("model", "pc105"),
            ("options", "caps:escape"),
            ("rules", "base"),
        ] {
            let mut session = Session::us_mac();
            let mut keyboards = laptop();
            keyboards[0][field] = own.into();
            session.devices = devices(keyboards);
            assert_eq!(session.trusted(), Ok(None), "{field}");
        }
    }

    /// The lists are compared whole: a keyboard on `us` while the globals
    /// say `us,fr` has a layout of its own, though the first entries match.
    #[test]
    fn layout_lists_are_compared_whole() {
        let mut session = Session::us_mac();
        session.layout = answer("input:kb_layout", "us,fr");
        assert_eq!(session.trusted(), Ok(None));
        let mut keyboards = laptop();
        for keyboard in &mut keyboards {
            keyboard["layout"] = "us,fr".into();
        }
        session.devices = devices(keyboards);
        assert_eq!(
            session.trusted(),
            Ok(Some(KbNames::new("us", "mac", "", "")))
        );
    }

    /// A keyboard's own fields are read like a `getoption` answer:
    /// `[[EMPTY]]` and blanks are the empty string.
    #[test]
    fn a_keyboard_field_reads_empty_like_getoption() {
        let mut session = Session::us_mac();
        let mut keyboards = laptop();
        keyboards[5]["rules"] = "[[EMPTY]]".into();
        keyboards[6]["options"] = " [[EMPTY]] ".into();
        keyboards[7]["model"] = "  ".into();
        session.devices = devices(keyboards);
        assert_eq!(
            session.trusted(),
            Ok(Some(KbNames::new("us", "mac", "", "")))
        );
    }

    #[test]
    fn a_keyboard_missing_a_field_is_not_trusted() {
        let mut session = Session::us_mac();
        let mut keyboards = laptop();
        keyboards[3].as_object_mut().unwrap().remove("options");
        session.devices = devices(keyboards);
        assert_eq!(session.trusted(), Ok(None));
        let mut keyboards = laptop();
        keyboards[3]["model"] = serde_json::Value::Null;
        session.devices = devices(keyboards);
        assert_eq!(session.trusted(), Ok(None));
        let mut keyboards = laptop();
        keyboards[9].as_object_mut().unwrap().remove("rules");
        session.devices = devices(keyboards);
        assert_eq!(session.trusted(), Ok(None));
    }

    #[test]
    fn no_keyboards_at_all_leaves_the_globals() {
        let mut session = Session::us_mac();
        session.devices = devices(Vec::new());
        assert_eq!(
            session.trusted(),
            Ok(Some(KbNames::new("us", "mac", "", "")))
        );
    }

    #[test]
    fn a_devices_answer_of_another_shape_is_not_trusted() {
        for odd in [
            r#"{"mice": [], "tablets": []}"#,
            r#"{"keyboards": {"name": "kbd"}}"#,
            r#"{"keyboards": [3]}"#,
            "[]",
            "not json",
            "",
        ] {
            let mut session = Session::us_mac();
            session.devices = odd.to_string();
            assert_eq!(session.trusted(), Ok(None), "{odd:?}");
        }
    }

    #[test]
    fn an_unreadable_getoption_answer_is_an_error() {
        let mut session = Session::us_mac();
        session.file = "no such option".to_string();
        assert_eq!(
            session.trusted(),
            Err(Error::Getoption {
                option: "input:kb_file",
                answer: "no such option".to_string(),
            })
        );
        let mut session = Session::us_mac();
        session.variant = r#"{"option": "input:kb_variant", "int": 3}"#.to_string();
        assert!(matches!(
            session.trusted(),
            Err(Error::Getoption {
                option: "input:kb_variant",
                ..
            })
        ));
        // Even when the devices alone would leave the labels out.
        let mut session = Session::us_mac();
        session.devices = "not json".to_string();
        session.rules = "garbage".to_string();
        assert!(session.trusted().is_err());
    }
}
