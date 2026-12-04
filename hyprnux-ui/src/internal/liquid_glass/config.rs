/// Fully customizable liquid glass configuration.
/// All parameters mirror hyprglass's shader uniforms, adapted for in-app use.
#[derive(Debug, Clone, Copy)]
pub struct LiquidGlassConfig {
    // Shape
    pub corner_radius: f32,
    pub edge_thickness: f32,
    pub rounding_power: f32,

    // Refraction & optics
    pub refraction_strength: f32,
    pub chromatic_aberration: f32,
    pub lens_distortion: f32,
    pub fresnel_strength: f32,

    // Lighting
    pub specular_strength: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,

    // Color
    pub tint_color: [f32; 3],
    pub tint_alpha: f32,
    pub glass_opacity: f32,

    // Vibrancy
    pub vibrancy: f32,
    pub vibrancy_darkness: f32,

    // Adaptive tone mapping
    pub adaptive_dim: f32,
    pub adaptive_boost: f32,

    // Interaction behavior
    pub cursor_reactive: bool,
}

impl LiquidGlassConfig {
    /// Linearly interpolate between two configs.
    /// Used for animated transitions between interaction states.
    pub fn lerp(&self, other: &Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let inv = 1.0 - t;
        Self {
            corner_radius: self.corner_radius * inv + other.corner_radius * t,
            edge_thickness: self.edge_thickness * inv + other.edge_thickness * t,
            rounding_power: self.rounding_power * inv + other.rounding_power * t,
            refraction_strength: self.refraction_strength * inv + other.refraction_strength * t,
            chromatic_aberration: self.chromatic_aberration * inv + other.chromatic_aberration * t,
            lens_distortion: self.lens_distortion * inv + other.lens_distortion * t,
            fresnel_strength: self.fresnel_strength * inv + other.fresnel_strength * t,
            specular_strength: self.specular_strength * inv + other.specular_strength * t,
            brightness: self.brightness * inv + other.brightness * t,
            contrast: self.contrast * inv + other.contrast * t,
            saturation: self.saturation * inv + other.saturation * t,
            tint_color: [
                self.tint_color[0] * inv + other.tint_color[0] * t,
                self.tint_color[1] * inv + other.tint_color[1] * t,
                self.tint_color[2] * inv + other.tint_color[2] * t,
            ],
            tint_alpha: self.tint_alpha * inv + other.tint_alpha * t,
            glass_opacity: self.glass_opacity * inv + other.glass_opacity * t,
            vibrancy: self.vibrancy * inv + other.vibrancy * t,
            vibrancy_darkness: self.vibrancy_darkness * inv + other.vibrancy_darkness * t,
            adaptive_dim: self.adaptive_dim * inv + other.adaptive_dim * t,
            adaptive_boost: self.adaptive_boost * inv + other.adaptive_boost * t,
            // Non-interpolatable — take from target
            cursor_reactive: other.cursor_reactive,
        }
    }

    // ========================================================================
    // Theme-aware presets
    // ========================================================================

    pub fn subtle_dark() -> Self {
        Self {
            corner_radius: 12.0,
            edge_thickness: 0.04,
            rounding_power: 2.0,
            refraction_strength: 0.3,
            chromatic_aberration: 0.2,
            lens_distortion: 0.2,
            fresnel_strength: 0.3,
            specular_strength: 0.4,
            brightness: 0.88,
            contrast: 0.92,
            saturation: 0.85,
            tint_color: [0.10, 0.14, 0.25],
            tint_alpha: 0.15,
            glass_opacity: 0.3,
            vibrancy: 0.10,
            vibrancy_darkness: 0.0,
            adaptive_dim: 0.3,
            adaptive_boost: 0.15,
            cursor_reactive: true,
        }
    }

    pub fn subtle_light() -> Self {
        Self {
            brightness: 1.08,
            contrast: 0.94,
            saturation: 0.88,
            tint_color: [0.85, 0.88, 0.94],
            tint_alpha: 0.12,
            glass_opacity: 0.25,
            vibrancy: 0.08,
            adaptive_dim: 0.3,
            adaptive_boost: 0.15,
            ..Self::subtle_dark()
        }
    }

    pub fn standard_dark() -> Self {
        Self {
            corner_radius: 12.0,
            edge_thickness: 0.06,
            rounding_power: 1.0,
            refraction_strength: 0.6,
            chromatic_aberration: 0.05,
            lens_distortion: 0.5,
            fresnel_strength: 0.6,
            specular_strength: 0.8,
            brightness: 0.82,
            contrast: 0.90,
            saturation: 0.80,
            tint_color: [0.12, 0.18, 0.30],
            tint_alpha: 0.10,
            glass_opacity: 0.4,
            vibrancy: 0.15,
            vibrancy_darkness: 0.0,
            adaptive_dim: 0.4,
            adaptive_boost: 0.2,
            cursor_reactive: true,
        }
    }

    pub fn standard_light() -> Self {
        Self {
            brightness: 1.12,
            contrast: 0.92,
            saturation: 0.85,
            tint_color: [0.76, 0.80, 0.87],
            tint_alpha: 0.15,
            glass_opacity: 0.35,
            vibrancy: 0.12,
            adaptive_dim: 0.4,
            adaptive_boost: 0.2,
            ..Self::standard_dark()
        }
    }

    pub fn punchy_dark() -> Self {
        Self {
            corner_radius: 12.0,
            edge_thickness: 0.06,
            rounding_power: 2.0,
            refraction_strength: 1.2,
            chromatic_aberration: 0.25,
            lens_distortion: 0.5,
            fresnel_strength: 0.3,
            specular_strength: 0.8,
            brightness: 0.92,
            contrast: 1.14,
            saturation: 0.92,
            tint_color: [0.08, 0.18, 0.35],
            tint_alpha: 0.40,
            glass_opacity: 0.5,
            vibrancy: 0.50,
            vibrancy_darkness: 0.2,
            adaptive_dim: 0.15,
            adaptive_boost: 0.08,
            cursor_reactive: true,
        }
    }

    pub fn punchy_light() -> Self {
        Self {
            brightness: 1.03,
            contrast: 0.92,
            saturation: 0.80,
            tint_color: [0.76, 0.80, 0.87],
            tint_alpha: 0.20,
            glass_opacity: 0.45,
            vibrancy: 0.12,
            vibrancy_darkness: 5.0,
            adaptive_dim: 0.35,
            adaptive_boost: 0.18,
            ..Self::punchy_dark()
        }
    }

    // ========================================================================
    // Convenience constructors
    // ========================================================================

    pub fn subtle(dark_mode: bool) -> Self {
        if dark_mode {
            Self::subtle_dark()
        } else {
            Self::subtle_light()
        }
    }

    pub fn standard(dark_mode: bool) -> Self {
        if dark_mode {
            Self::standard_dark()
        } else {
            Self::standard_light()
        }
    }

    pub fn punchy(dark_mode: bool) -> Self {
        if dark_mode {
            Self::punchy_dark()
        } else {
            Self::punchy_light()
        }
    }

    // ========================================================================
    // Interaction state scaling
    // ========================================================================

    /// Idle state — baseline config as-is
    pub fn idle(&self) -> Self {
        *self
    }

    /// Hover state — intensified glass effects
    pub fn hover(&self) -> Self {
        Self {
            fresnel_strength: self.fresnel_strength * 1.6,
            specular_strength: self.specular_strength * 1.4,
            refraction_strength: self.refraction_strength * 1.2,
            glass_opacity: (self.glass_opacity * 1.1).min(1.0),
            ..*self
        }
    }

    /// Active/pressed state — strong glass feedback
    pub fn active(&self) -> Self {
        Self {
            fresnel_strength: self.fresnel_strength * 2.0,
            specular_strength: self.specular_strength * 1.8,
            refraction_strength: self.refraction_strength * 0.8,
            brightness: self.brightness * 0.95,
            glass_opacity: (self.glass_opacity * 1.15).min(1.0),
            ..*self
        }
    }

    /// Non-reactive variant for draggable surfaces
    pub fn non_reactive(&self) -> Self {
        Self {
            cursor_reactive: false,
            ..*self
        }
    }
}

impl Default for LiquidGlassConfig {
    fn default() -> Self {
        Self::standard_dark()
    }
}
