/// Spacing scale for padding, margins, and gaps.
/// Based on a 4px base unit with consistent multipliers.
#[derive(Debug, Clone, Copy)]
pub struct Spacing {
    /// 4.0
    pub xxs: f32,
    /// 8.0
    pub xs: f32,
    /// 12.0
    pub sm: f32,
    /// 16.0
    pub md: f32,
    /// 24.0
    pub lg: f32,
    /// 32.0
    pub xl: f32,
    /// 48.0
    pub xxl: f32,
}

impl Spacing {
    pub(crate) fn default_scale() -> Self {
        Self {
            xxs: 4.0,
            xs: 8.0,
            sm: 12.0,
            md: 16.0,
            lg: 24.0,
            xl: 32.0,
            xxl: 48.0,
        }
    }
}
