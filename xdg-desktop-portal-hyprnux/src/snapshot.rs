//! The published state, as pure data: what the portal's namespaces hold, how
//! a `ReadAll`/`Read` request selects from them and which keys a change
//! touches. No I/O, no D-Bus connection.

use std::collections::HashMap;

use zbus::zvariant::Value;

/// The portal spec's appearance namespace.
pub const NAMESPACE: &str = "org.freedesktop.appearance";
pub const KEY_COLOR_SCHEME: &str = "color-scheme";
pub const KEY_ACCENT_COLOR: &str = "accent-color";
pub const KEY_CONTRAST: &str = "contrast";
pub const KEY_REDUCED_MOTION: &str = "reduced-motion";

/// GNOME's window-manager namespace, which GTK reads its title-bar button
/// layout from (`gtk-decoration-layout`), live.
pub const NAMESPACE_WM: &str = "org.gnome.desktop.wm.preferences";
pub const KEY_BUTTON_LAYOUT: &str = "button-layout";

/// Every published `(namespace, key)`, in a stable order. Every key
/// [`Snapshot::read`] knows must be here too, or `ReadAll` and `diff` (so
/// `SettingChanged`) would miss it.
const KEYS: [(&str, &str); 5] = [
    (NAMESPACE, KEY_COLOR_SCHEME),
    (NAMESPACE, KEY_ACCENT_COLOR),
    (NAMESPACE, KEY_CONTRAST),
    (NAMESPACE, KEY_REDUCED_MOTION),
    (NAMESPACE_WM, KEY_BUTTON_LAYOUT),
];

/// `color-scheme` values (the portal spec's 0 "no preference" is never
/// published: Hyprnux always has a scheme).
pub const SCHEME_DARK: u32 = 1;
pub const SCHEME_LIGHT: u32 = 2;

/// One published value per key.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Snapshot {
    /// 1 dark, 2 light.
    pub color_scheme: u32,
    /// sRGB, each channel 0..1.
    pub accent: (f64, f64, f64),
    /// 0 no preference, 1 more contrast.
    pub contrast: u32,
    /// 0 no preference, 1 reduce motion.
    pub reduced_motion: u32,
    /// GTK's decoration layout, such as `:maximize,close`.
    pub button_layout: &'static str,
}

impl Snapshot {
    /// `Read(namespace, key)`, as the variant the spec types it with: `None`
    /// outside our namespaces and keys.
    pub fn read(&self, namespace: &str, key: &str) -> Option<Value<'static>> {
        match (namespace, key) {
            (NAMESPACE, KEY_COLOR_SCHEME) => Some(Value::from(self.color_scheme)),
            (NAMESPACE, KEY_ACCENT_COLOR) => Some(Value::from(self.accent)),
            (NAMESPACE, KEY_CONTRAST) => Some(Value::from(self.contrast)),
            (NAMESPACE, KEY_REDUCED_MOTION) => Some(Value::from(self.reduced_motion)),
            (NAMESPACE_WM, KEY_BUTTON_LAYOUT) => Some(Value::from(self.button_layout)),
            _ => None,
        }
    }

    /// `ReadAll(namespaces)`: an empty list, or an empty pattern, selects
    /// everything; a trailing `*` is a prefix match; anything else must be
    /// the exact namespace. The result holds the selected namespaces only.
    pub fn read_all(
        &self,
        patterns: &[String],
    ) -> HashMap<String, HashMap<String, Value<'static>>> {
        let mut out: HashMap<String, HashMap<String, Value<'static>>> = HashMap::new();
        for (namespace, key) in KEYS {
            let selected =
                patterns.is_empty() || patterns.iter().any(|p| namespace_matches(p, namespace));
            if let (true, Some(value)) = (selected, self.read(namespace, key)) {
                out.entry(namespace.to_string())
                    .or_default()
                    .insert(key.to_string(), value);
            }
        }
        out
    }
}

/// Whether a `ReadAll` pattern selects `namespace`. The portal hands its
/// clients' patterns to a backend verbatim, so this is ours to interpret:
/// `""` matches everything, a trailing `*` matches by prefix, anything else
/// exactly.
pub fn namespace_matches(pattern: &str, namespace: &str) -> bool {
    if pattern.is_empty() {
        return true;
    }
    match pattern.strip_suffix('*') {
        Some(prefix) => namespace.starts_with(prefix),
        None => pattern == namespace,
    }
}

/// The `(namespace, key)`s whose value differs between `old` and `new`,
/// with their new value. Exact comparison, accent included: no epsilon.
pub fn diff(old: &Snapshot, new: &Snapshot) -> Vec<(&'static str, &'static str, Value<'static>)> {
    KEYS.into_iter()
        .filter_map(|(namespace, key)| {
            let value = new.read(namespace, key)?;
            (old.read(namespace, key).as_ref() != Some(&value)).then_some((namespace, key, value))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: Snapshot = Snapshot {
        color_scheme: SCHEME_DARK,
        accent: (0.3, 0.56, 0.92),
        contrast: 0,
        reduced_motion: 0,
        button_layout: ":maximize,close",
    };

    #[test]
    fn pattern_matching() {
        assert!(namespace_matches("", NAMESPACE));
        assert!(namespace_matches("*", NAMESPACE));
        assert!(namespace_matches("org.freedesktop.*", NAMESPACE));
        assert!(namespace_matches("org.freedesktop.appearance", NAMESPACE));
        assert!(namespace_matches("org.freedesktop.appearance*", NAMESPACE));
        assert!(!namespace_matches(
            "org.freedesktop.appearance.x",
            NAMESPACE
        ));
        assert!(!namespace_matches("org.gnome.*", NAMESPACE));
        assert!(!namespace_matches("org.freedesktop", NAMESPACE));
        assert!(namespace_matches("org.gnome.*", NAMESPACE_WM));
    }

    #[test]
    fn read_all_selection() {
        assert_eq!(BASE.read_all(&[]).len(), 2);
        assert_eq!(BASE.read_all(&["".to_string()]).len(), 2);
        let freedesktop = BASE.read_all(&["org.freedesktop.*".to_string()]);
        assert_eq!(freedesktop.len(), 1);
        assert_eq!(freedesktop[NAMESPACE].len(), 4);
        let gnome = BASE.read_all(&["org.gnome.*".to_string()]);
        assert_eq!(gnome.len(), 1);
        assert_eq!(gnome[NAMESPACE_WM].len(), 1);
        assert!(BASE
            .read_all(&["org.gnome.desktop.interface".to_string()])
            .is_empty());
    }

    #[test]
    fn every_listed_key_is_readable() {
        for (namespace, key) in KEYS {
            assert!(BASE.read(namespace, key).is_some(), "{namespace} {key}");
        }
        let published: usize = BASE.read_all(&[]).values().map(HashMap::len).sum();
        assert_eq!(published, KEYS.len());
    }

    #[test]
    fn read_outside_our_keys_is_none() {
        assert!(BASE
            .read("org.gnome.desktop.interface", KEY_COLOR_SCHEME)
            .is_none());
        assert!(BASE.read(NAMESPACE, "nope").is_none());
        assert!(BASE.read(NAMESPACE, KEY_BUTTON_LAYOUT).is_none());
        assert!(BASE.read(NAMESPACE, KEY_CONTRAST).is_some());
    }

    #[test]
    fn variant_types() {
        assert!(matches!(
            BASE.read(NAMESPACE, KEY_COLOR_SCHEME),
            Some(Value::U32(1))
        ));
        assert!(matches!(
            BASE.read(NAMESPACE, KEY_CONTRAST),
            Some(Value::U32(0))
        ));
        assert!(matches!(
            BASE.read(NAMESPACE, KEY_REDUCED_MOTION),
            Some(Value::U32(0))
        ));
        let accent = BASE.read(NAMESPACE, KEY_ACCENT_COLOR).unwrap();
        assert_eq!(accent.value_signature().to_string(), "(ddd)");
        assert_eq!(
            accent
                .try_clone()
                .and_then(<(f64, f64, f64)>::try_from)
                .ok(),
            Some(BASE.accent)
        );
        assert_eq!(
            BASE.read(NAMESPACE_WM, KEY_BUTTON_LAYOUT),
            Some(Value::from(":maximize,close"))
        );
    }

    #[test]
    fn diff_of_identical_snapshots_is_empty() {
        assert!(diff(&BASE, &BASE).is_empty());
    }

    #[test]
    fn diff_lists_only_changed_keys() {
        let new = Snapshot {
            color_scheme: SCHEME_LIGHT,
            accent: (0.3, 0.56, 0.9200001),
            ..BASE
        };
        let keys: Vec<_> = diff(&BASE, &new).into_iter().map(|(_, k, _)| k).collect();
        assert_eq!(keys, [KEY_COLOR_SCHEME, KEY_ACCENT_COLOR]);
        let only_motion = Snapshot {
            reduced_motion: 1,
            ..BASE
        };
        let keys: Vec<_> = diff(&BASE, &only_motion)
            .into_iter()
            .map(|(_, k, _)| k)
            .collect();
        assert_eq!(keys, [KEY_REDUCED_MOTION]);
        let only_layout = Snapshot {
            button_layout: "close,maximize:",
            ..BASE
        };
        let changed: Vec<_> = diff(&BASE, &only_layout)
            .into_iter()
            .map(|(ns, k, _)| (ns, k))
            .collect();
        assert_eq!(changed, [(NAMESPACE_WM, KEY_BUTTON_LAYOUT)]);
    }
}
