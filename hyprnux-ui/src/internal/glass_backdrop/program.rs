use iced::mouse;
use iced::widget::shader;
use iced::Rectangle;

use super::preset::GlassPreset;
use super::primitive::BackdropGlassPrimitive;
use crate::internal::glass_key::ScratchKey;

/// The `shader::Program` for a backdrop-sampling glass widget. Deliberately
/// static/decorative — no hover/press animation state machine like
/// `internal::liquid_glass::GlassProgram` — because what it provides is the
/// backdrop-sampling mechanism itself, not interaction polish. A real widget
/// would likely want the same idle/hover/active preset-lerp treatment; it is
/// not implemented here.
pub(crate) struct BackdropGlassProgram {
    pub preset: GlassPreset,
    /// The caller's name for this surface, for logs only: each `Shader`
    /// widget keys its scratch textures by its own [`ScratchKey`].
    pub label: &'static str,
}

impl BackdropGlassProgram {
    pub fn new(preset: GlassPreset, label: &'static str) -> Self {
        Self { preset, label }
    }
}

impl<Message> shader::Program<Message> for BackdropGlassProgram {
    type State = ScratchKey;
    type Primitive = BackdropGlassPrimitive;

    fn draw(
        &self,
        state: &Self::State,
        _cursor: mouse::Cursor,
        _bounds: Rectangle,
    ) -> Self::Primitive {
        BackdropGlassPrimitive {
            preset: self.preset,
            label: self.label,
            key: state.id(),
        }
    }
}
