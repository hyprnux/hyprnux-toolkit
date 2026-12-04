//! A block of code or a command to read, select and copy, never edit: the
//! exact command an action will run, shown in an Advanced view.
//!
//! ```ignore
//! // state: block: CodeBlock::new("pacman -S firefox")
//! components::code_block(&state.block, Message::Block, Message::Copy, &theme)
//! // update: Message::Block(action) => state.block.perform(action),
//! //         Message::Copy(code) => return iced::clipboard::write(code),
//! ```
//!
//! Selection needs state: iced 0.14's `text_editor` selects nothing without
//! an action handler, so the caller keeps a [`CodeBlock`] and hands every
//! action back to [`CodeBlock::perform`], which drops edits. Ctrl+C copies
//! the selection on its own; the copy button sends the whole code to
//! `on_copy`, and the app writes the clipboard.

use iced::widget::{row, text_editor, text_input};
use iced::{Alignment, Element, Length};

use crate::icons::IconName;
use crate::primitives::icon_button_small;
use crate::theme::HyprnuxTheme;

/// What the reader did in a [`code_block`]: a click, a drag, a selection, a
/// scroll. Hand it to [`CodeBlock::perform`].
pub type CodeBlockAction = text_editor::Action;

/// The text a [`code_block`] shows, and its selection.
#[derive(Debug, Default)]
pub struct CodeBlock {
    code: String,
    content: text_editor::Content,
}

impl CodeBlock {
    pub fn new(code: &str) -> Self {
        Self {
            code: code.to_string(),
            content: text_editor::Content::with_text(code),
        }
    }

    /// The code, exactly as given.
    pub fn code(&self) -> &str {
        &self.code
    }

    /// Shows `code` instead, with no selection.
    pub fn set_code(&mut self, code: &str) {
        *self = Self::new(code);
    }

    /// Applies what the reader did, except an edit: typing, pasting,
    /// cutting or deleting leaves the code as it is.
    pub fn perform(&mut self, action: CodeBlockAction) {
        if !action.is_edit() {
            self.content.perform(action);
        }
    }
}

/// The look of a read-only monospace `text_editor`: a field's fill, border and
/// selection, the theme's mono ink for the text. Shared by [`code_block`] and
/// the log view.
pub(crate) fn mono_editor_style(
    theme: &HyprnuxTheme,
) -> impl Fn(&iced::Theme, text_editor::Status) -> text_editor::Style {
    let input = theme.input_style(false);
    let ink = theme.colors().text_mono;
    move |theme: &iced::Theme, status: text_editor::Status| {
        let status = match status {
            text_editor::Status::Active => text_input::Status::Active,
            text_editor::Status::Hovered => text_input::Status::Hovered,
            text_editor::Status::Focused { is_hovered } => {
                text_input::Status::Focused { is_hovered }
            }
            text_editor::Status::Disabled => text_input::Status::Disabled,
        };
        let style = input(theme, status);
        text_editor::Style {
            background: style.background,
            border: style.border,
            placeholder: style.placeholder,
            value: ink,
            selection: style.selection,
        }
    }
}

/// `block`'s code in the theme's monospace, wrapped, on a field's fill and
/// corner, with a copy button that sends the whole code to `on_copy`.
pub fn code_block<'a, Message: Clone + 'a>(
    block: &'a CodeBlock,
    on_action: impl Fn(CodeBlockAction) -> Message + 'a,
    on_copy: impl Fn(String) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let editor = text_editor(&block.content)
        .font(theme.fonts().mono)
        .size(theme.typography().mono)
        .padding(theme.spacing().sm)
        .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
        .on_action(on_action)
        .style(mono_editor_style(theme));
    row![
        editor,
        icon_button_small(IconName::Copy, on_copy(block.code.clone()), theme),
    ]
    .spacing(theme.spacing().xs)
    .align_y(Alignment::Start)
    .width(Length::Fill)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::text_editor::{Action, Edit, Motion};

    /// Reading actions move the selection; edits never touch the code.
    #[test]
    fn a_code_block_selects_but_never_edits() {
        let mut block = CodeBlock::new("pacman -S firefox");
        block.perform(Action::SelectAll);
        assert_eq!(
            block.content.selection().as_deref(),
            Some("pacman -S firefox")
        );
        for edit in [
            Edit::Insert('x'),
            Edit::Paste(std::sync::Arc::new("rm -rf".to_string())),
            Edit::Backspace,
            Edit::Delete,
            Edit::Enter,
        ] {
            block.perform(Action::Edit(edit));
        }
        block.perform(Action::Move(Motion::DocumentEnd));
        // font-scan-allow: the editor content's text, not a text widget.
        assert_eq!(block.content.text().trim_end(), "pacman -S firefox");
        assert_eq!(block.code(), "pacman -S firefox");
    }

    #[test]
    fn set_code_replaces_the_code_and_clears_the_selection() {
        let mut block = CodeBlock::new("one");
        block.perform(Action::SelectAll);
        block.set_code("two");
        assert_eq!(block.code(), "two");
        assert_eq!(block.content.selection(), None);
        let theme = HyprnuxTheme::new(true);
        let _: Element<'_, String> = code_block(&block, |_| String::new(), |code| code, &theme);
    }
}
