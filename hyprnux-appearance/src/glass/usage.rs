//! [`GlassUsage`]: where the desktop's glass is drawn by the compositor, the `glass.usage` entry of
//! the appearance.json `"glass"` section.
//!
//! ```json
//! "glass": { "usage": { "windows": true, "hyprnuxApps": true, "bar": true, "panels": true, "desktop": true } }
//! ```
//!
//! Five independent switches, each on by default, the ones Settings › Hyprglass shows under
//! « Where to use glass » and hyprnux-shell's `GlassSync.qml` reads (`GlassSyncCategories.mjs`).
//! A boolean `hyprglass.sync.<use>` of the shell's own config, where they used to live, is read
//! as `glass.usage.<use>` by the cascade's legacy tiers
//! ([`crate::appearance::cascade`], `map_legacy_layer`):
//!
//! - `windows`: app windows' glass and the per-app window rules.
//! - `hyprnuxApps`: the menu, dialog and veil glass of Hyprnux apps, and the glass of small
//!   elements inside a window.
//! - `bar`, `panels`, `desktop`: the shell's layer surfaces of each group.
//!
//! Read tolerantly: a section, `usage` or key that is missing, `null` or not shaped right is
//! that use's default, alone; a misshaped one is reported on stderr, never an error. Nothing
//! reads it while a crate loads: it is read only when asked for
//! ([`crate::appearance::cascade::load_glass_usage`]).

use serde_json::{Map, Value};

/// Where the compositor draws Hyprnux's glass: see this module's doc. [`Default`] is every use
/// on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GlassUsage {
    /// `windows`: app windows.
    pub windows: bool,
    /// `hyprnuxApps`: Hyprnux apps' own menu, dialog and veil glass, and small elements.
    pub hyprnux_apps: bool,
    /// `bar`: the shell's bar and its bezel.
    pub bar: bool,
    /// `panels`: the shell's launcher, pop-outs, notification center and dialogs.
    pub panels: bool,
    /// `desktop`: the shell's OSD, notification pop-ups and edge handles.
    pub desktop: bool,
}

impl Default for GlassUsage {
    fn default() -> Self {
        GlassUsage {
            windows: true,
            hyprnux_apps: true,
            bar: true,
            panels: true,
            desktop: true,
        }
    }
}

impl GlassUsage {
    /// The keys of `glass.usage`, in the shell's order.
    pub const KEYS: [&'static str; 5] = ["windows", "hyprnuxApps", "bar", "panels", "desktop"];

    /// Reads `glass.usage` from a `"glass"` section, tolerantly (see this module's doc). Pure.
    pub fn from_glass_json(glass: &Value) -> Self {
        let defaults = GlassUsage::default();
        let map = match glass.get("usage") {
            None | Some(Value::Null) => return defaults,
            Some(Value::Object(map)) => map,
            Some(other) => {
                eprintln!("hyprnux-ui: glass.usage is not an object ({other}); ignoring it");
                return defaults;
            }
        };
        GlassUsage {
            windows: switch(map, "windows", defaults.windows),
            hyprnux_apps: switch(map, "hyprnuxApps", defaults.hyprnux_apps),
            bar: switch(map, "bar", defaults.bar),
            panels: switch(map, "panels", defaults.panels),
            desktop: switch(map, "desktop", defaults.desktop),
        }
    }

    /// Whether any use is on: the compositor's glass file is Hyprnux's to write only then.
    pub fn any(self) -> bool {
        self.windows || self.hyprnux_apps || self.bar || self.panels || self.desktop
    }
}

/// `map[key]` when it is a boolean, else `default`, with a warning when it is there but not one.
fn switch(map: &Map<String, Value>, key: &str, default: bool) -> bool {
    match map.get(key) {
        None | Some(Value::Null) => default,
        Some(Value::Bool(on)) => *on,
        Some(other) => {
            eprintln!("hyprnux-ui: glass.usage.{key} is not a boolean ({other}); ignoring it");
            default
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::*;

    const ALL_ON: GlassUsage = GlassUsage {
        windows: true,
        hyprnux_apps: true,
        bar: true,
        panels: true,
        desktop: true,
    };

    /// Every use is on by default, as the Settings toggles' manifest `default` and the shell's
    /// `GlassSyncCategories.mjs` say.
    #[test]
    fn every_use_is_on_by_default() {
        assert_eq!(GlassUsage::default(), ALL_ON);
        assert!(GlassUsage::default().any());
    }

    #[test]
    fn reads_each_key() {
        let usage = GlassUsage::from_glass_json(&json!({
            "usage": { "windows": false, "hyprnuxApps": true, "bar": false, "panels": true, "desktop": false },
        }));
        assert_eq!(
            usage,
            GlassUsage {
                windows: false,
                hyprnux_apps: true,
                bar: false,
                panels: true,
                desktop: false,
            }
        );
        let one = GlassUsage::from_glass_json(&json!({ "usage": { "hyprnuxApps": false } }));
        assert_eq!(
            one,
            GlassUsage {
                hyprnux_apps: false,
                ..ALL_ON
            }
        );
    }

    /// A missing, `null` or misshaped section, `usage` or key is that use's default, alone:
    /// the keys beside it keep their value.
    #[test]
    fn reads_tolerantly() {
        for glass in [
            Value::Null,
            json!(42),
            json!({}),
            json!({ "usage": null }),
            json!({ "usage": "off" }),
            json!({ "usage": [false] }),
            json!({ "usage": {} }),
            json!({ "usage": { "windows": null, "bar": "no", "panels": 0, "desktop": {}, "other": false } }),
        ] {
            assert_eq!(GlassUsage::from_glass_json(&glass), ALL_ON, "{glass}");
        }
        let mixed =
            GlassUsage::from_glass_json(&json!({ "usage": { "windows": "no", "bar": false } }));
        assert_eq!(
            mixed,
            GlassUsage {
                bar: false,
                ..ALL_ON
            }
        );
    }

    #[test]
    fn any_is_off_only_with_every_use_off() {
        let off = GlassUsage {
            windows: false,
            hyprnux_apps: false,
            bar: false,
            panels: false,
            desktop: false,
        };
        assert!(!off.any());
        for key in GlassUsage::KEYS {
            let one = GlassUsage::from_glass_json(&json!({ "usage": {
                "windows": false, "hyprnuxApps": false, "bar": false, "panels": false, "desktop": false,
                key: true,
            } }));
            assert!(one.any(), "{key}");
        }
    }

    /// The keys are the shell's own category names, in its order (GlassSyncCategories.mjs).
    #[test]
    fn keys_are_the_shell_categories() {
        assert_eq!(
            GlassUsage::KEYS,
            ["windows", "hyprnuxApps", "bar", "panels", "desktop"]
        );
    }
}
