//! `glass.layerDefaults`: the hyprglass options every glassed layer surface
//! takes unless the layer sets its own (the plugin's `layers:mask_threshold`
//! and `layers:mask_feather`). They are compositor-wide options, not part of
//! any look ([`super::LooksConfig::layer_defaults`]).
//!
//! ```json
//! "glass": { "layerDefaults": { "mask_threshold": 0.001, "mask_feather": 0.0 } }
//! ```
//!
//! Both are alpha values in `0..=1`. A value that is missing, `null`, not a
//! number or out of that range reads as unset, which is the plugin's own
//! default: [`MASK_THRESHOLD`] and [`MASK_FEATHER`].

use serde_json::Value;

/// The plugin's default alpha cutoff: pixels of a layer fainter than this
/// get no glass.
pub const MASK_THRESHOLD: f32 = 0.001;
/// The plugin's default feather: no soft ramp above the cutoff.
pub const MASK_FEATHER: f32 = 0.0;

/// The `glass.layerDefaults` section, each value `None` when unset.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LayerDefaults {
    /// Pixels fainter than this alpha get no glass (shadows, faint fades).
    pub mask_threshold: Option<f32>,
    /// The glass fades in over this much alpha above the threshold, so the
    /// antialiased edge of a rounded panel blends instead of stepping.
    pub mask_feather: Option<f32>,
}

impl LayerDefaults {
    /// Reads `layerDefaults` from the appearance.json `"glass"` section.
    pub fn from_glass_json(glass: &Value) -> Self {
        let section = glass.get("layerDefaults").and_then(Value::as_object);
        let field = |key: &str| -> Option<f32> {
            let value = section?.get(key)?;
            if value.is_null() {
                return None;
            }
            let alpha = value
                .as_f64()
                .map(|n| n as f32)
                .filter(|a| (0.0..=1.0).contains(a));
            if alpha.is_none() {
                eprintln!(
                    "hyprnux-ui: glass.layerDefaults.{key} is not an alpha in 0..=1 ({value}); ignoring it"
                );
            }
            alpha
        };
        LayerDefaults {
            mask_threshold: field("mask_threshold"),
            mask_feather: field("mask_feather"),
        }
    }

    /// The alpha cutoff in effect: the set value, else [`MASK_THRESHOLD`].
    pub fn mask_threshold(&self) -> f32 {
        self.mask_threshold.unwrap_or(MASK_THRESHOLD)
    }

    /// The feather in effect: the set value, else [`MASK_FEATHER`].
    pub fn mask_feather(&self) -> f32 {
        self.mask_feather.unwrap_or(MASK_FEATHER)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    /// Runs `docs/glass-layer-defaults-vectors.json`: each `glass` section
    /// against the set values and the values in effect it expects.
    #[test]
    fn layer_defaults_vectors_match_expected() {
        #[derive(Deserialize)]
        struct VectorFile {
            vectors: Vec<Vector>,
        }
        #[derive(Deserialize)]
        struct Vector {
            name: String,
            glass: Value,
            set: Expected,
            effective: Effective,
        }
        #[derive(Deserialize)]
        struct Expected {
            mask_threshold: Option<f32>,
            mask_feather: Option<f32>,
        }
        #[derive(Deserialize)]
        struct Effective {
            mask_threshold: f32,
            mask_feather: f32,
        }

        let text = include_str!("../../docs/glass-layer-defaults-vectors.json");
        let file: VectorFile = serde_json::from_str(text).expect("vectors file is valid JSON");
        assert!(!file.vectors.is_empty(), "vectors file must not be empty");
        for vector in file.vectors {
            let defaults = LayerDefaults::from_glass_json(&vector.glass);
            let name = &vector.name;
            assert_eq!(defaults.mask_threshold, vector.set.mask_threshold, "{name}");
            assert_eq!(defaults.mask_feather, vector.set.mask_feather, "{name}");
            assert_eq!(
                defaults.mask_threshold(),
                vector.effective.mask_threshold,
                "{name}"
            );
            assert_eq!(
                defaults.mask_feather(),
                vector.effective.mask_feather,
                "{name}"
            );
        }
    }
}
