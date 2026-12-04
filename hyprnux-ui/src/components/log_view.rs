//! A scrolling log to read, select and copy, never edit: the output of an
//! install or an update, in an Advanced view.
//!
//! The caller owns a [`LogViewState`], appends lines to it as they arrive,
//! and runs [`update`] on every [`LogViewEvent`] the view reports:
//!
//! ```ignore
//! // state: log: LogViewState::new(2_000)
//! // on each new line of output:
//! state.log.push_line(line);
//! // view()
//! components::log_view(&state.log, LogViewLabels::new("Jump to the end", "Copy all"),
//!     Message::Log, &theme)
//! // update()
//! Message::Log(event) => {
//!     let (_outcome, task) = components::log_view_update(&mut state.log, event);
//!     return task;
//! }
//! ```
//!
//! - The text is a read-only `text_editor` held inside the state, so mouse
//!   and keyboard selection work and Ctrl+C copies the selection. Editing
//!   actions (typing, pasting, cutting, deleting) are dropped by [`update`]
//!   and the view's key bindings; movement, selection and scrolling apply.
//! - The public API is line based: [`LogViewState::push_line`] and
//!   [`LogViewState::push_lines`] append at the end, and the view keeps at
//!   most `max_lines` lines (the oldest drop). What draws the text can change
//!   without touching a caller.
//! - Monospace, one ink, no per-line colour. There is no virtualization: the
//!   view is meant for up to a few thousand lines, which is why it is bounded.
//! - It follows the end: while the reader has not moved away from the last
//!   line, each new line keeps the view at the bottom. Scrolling up with the
//!   wheel or moving up with the keyboard stops following, and a "jump to the
//!   end" button appears; pressing it goes to the end and follows again, and
//!   so does reaching the end by hand (keyboard, or scrolling back down).
//! - While the reader is away from the end, or holds a selection, new lines
//!   wait out of sight so the text under the eyes never moves; they appear when
//!   the view follows the end again. [`LogViewState::full_text`] always has them.
//! - The editor reports no scroll position, so a wheel scroll is tracked by
//!   the amount scrolled up. A wrapped line counts as one line there, so the
//!   point where following resumes by wheel can be a line or two off.
//! - "Copy all" sends the whole text to the clipboard, [`update`] returning
//!   the `Task` that writes it.
//! - No timer and no polling: following is driven by new lines and by what the
//!   reader does.

use std::collections::VecDeque;
use std::sync::Arc;

use iced::widget::text_editor::{Action, Binding, Content, Edit, Motion};
use iced::widget::{column, row, text_editor, Space};
use iced::{Element, Length, Task};

use super::code_block::mono_editor_style;
use crate::primitives::{button_sized, ButtonSize, ButtonVariant};
use crate::theme::HyprnuxTheme;

/// The default bound of a [`LogViewState`]: a few thousand lines.
pub const DEFAULT_MAX_LINES: usize = 5_000;

/// The text the log shows, the reader's selection and whether the view
/// follows the end. Owned by the caller; only [`update`] and the `push_*`
/// methods change it.
#[derive(Debug)]
pub struct LogViewState {
    /// What the editor draws: the model's lines, minus the `pending` newest
    /// ones, plus the `stale` oldest ones the bound has already dropped.
    content: Content,
    /// The log itself, oldest first, at most `max_lines` long.
    lines: VecDeque<String>,
    max_lines: usize,
    /// The newest lines of `lines` the editor does not hold yet.
    pending: usize,
    /// Lines at the top of the editor the bound has already dropped.
    stale: usize,
    following: bool,
    /// How far the reader scrolled up or moved up from the end, in lines.
    away: usize,
}

impl Default for LogViewState {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_LINES)
    }
}

impl LogViewState {
    /// An empty log keeping at most `max_lines` lines (at least one).
    pub fn new(max_lines: usize) -> Self {
        Self {
            content: Content::new(),
            lines: VecDeque::new(),
            max_lines: max_lines.max(1),
            pending: 0,
            stale: 0,
            following: true,
            away: 0,
        }
    }

    /// Appends `line` at the end. A line holding newlines is several lines,
    /// and one trailing newline is ignored.
    pub fn push_line(&mut self, line: impl AsRef<str>) {
        self.push_lines([line]);
    }

    /// Appends each of `lines` at the end, as [`Self::push_line`] does.
    pub fn push_lines<I, S>(&mut self, lines: I)
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        for line in lines {
            let line = line.as_ref();
            let line = line.strip_suffix('\n').unwrap_or(line);
            for part in line.split('\n') {
                self.lines
                    .push_back(part.strip_suffix('\r').unwrap_or(part).to_string());
                self.pending += 1;
            }
        }
        self.trim();
        self.settle();
    }

    /// Drops every line; the view follows the end again.
    pub fn clear(&mut self) {
        *self = Self::new(self.max_lines);
    }

    /// Keeps at most `max_lines` lines (at least one) from now on, dropping
    /// the oldest at once if there are more.
    pub fn set_max_lines(&mut self, max_lines: usize) {
        self.max_lines = max_lines.max(1);
        self.trim();
        self.settle();
    }

    pub fn max_lines(&self) -> usize {
        self.max_lines
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// The whole log, one line per line, with no trailing newline.
    pub fn full_text(&self) -> String {
        join(self.lines.iter().map(String::as_str))
    }

    /// Whether new lines keep the view at the bottom.
    pub fn is_following(&self) -> bool {
        self.following
    }

    /// Whether the "jump to the end" button shows: the reader is away from
    /// the end.
    pub fn jump_visible(&self) -> bool {
        !self.following
    }

    /// Drops the oldest lines past the bound from the log. The editor loses
    /// them later, in [`Self::flush`], so a reader away from the end keeps
    /// the text they are looking at.
    fn trim(&mut self) {
        let excess = self.lines.len().saturating_sub(self.max_lines);
        if excess == 0 {
            return;
        }
        let in_editor = self.lines.len() - self.pending;
        self.lines.drain(..excess);
        let from_editor = excess.min(in_editor);
        self.stale += from_editor;
        self.pending -= excess - from_editor;
    }

    /// Brings the editor up to date when the reader is at the end and holds
    /// no selection: a selection would not survive an edit of the text.
    fn settle(&mut self) {
        if self.following && self.content.selection().is_none() {
            self.flush();
        }
    }

    /// Makes the editor hold exactly the log, with the cursor at its end, which
    /// the editor scrolls into view.
    fn flush(&mut self) {
        if self.pending == 0 && self.stale == 0 {
            return;
        }
        let held = self.lines.len() - self.pending;
        if self.stale > 0 && self.stale >= held {
            self.content = Content::with_text(&self.full_text());
            self.pending = 0;
            self.stale = 0;
            self.scroll_to_end();
            return;
        }
        if self.stale > 0 {
            self.content.perform(Action::Move(Motion::DocumentStart));
            for _ in 0..self.stale {
                // The line's text, then the line break after it.
                self.content.perform(Action::SelectLine);
                self.content.perform(Action::Edit(Edit::Delete));
                self.content.perform(Action::Edit(Edit::Delete));
            }
            self.stale = 0;
            if self.pending == 0 {
                // The deletions left the cursor, and the view, at the start.
                self.scroll_to_end();
            }
        }
        if self.pending > 0 {
            let new = self.lines.iter().skip(held).map(String::as_str);
            let mut text = String::new();
            if held > 0 {
                text.push('\n');
            }
            text.push_str(&join(new));
            self.content.perform(Action::Move(Motion::DocumentEnd));
            self.content
                .perform(Action::Edit(Edit::Paste(Arc::new(text))));
            self.pending = 0;
        }
    }

    /// Puts the cursor at the end and the view with it. The editor scrolls to
    /// the cursor only when it moved, hence the trip through the start.
    fn scroll_to_end(&mut self) {
        self.content.perform(Action::Move(Motion::DocumentStart));
        self.content.perform(Action::Move(Motion::DocumentEnd));
    }

    fn jump_to_end(&mut self) {
        self.following = true;
        self.away = 0;
        self.content.perform(Action::Move(Motion::DocumentEnd));
        self.flush();
        self.scroll_to_end();
    }

    /// Applies one reading action, then follows or stops following.
    fn apply(&mut self, action: Action) {
        match action {
            Action::Scroll { lines } => {
                self.content.perform(Action::Scroll { lines });
                self.scrolled(lines);
            }
            Action::Move(motion) => {
                let before = self.content.cursor();
                let was_following = self.following;
                self.content.perform(Action::Move(motion));
                self.cursor_moved();
                // A cursor already at the end does not scroll the view back.
                if !was_following && self.following && before == self.content.cursor() {
                    self.scroll_to_end();
                }
            }
            Action::Select(motion) => {
                self.content.perform(Action::Select(motion));
                self.cursor_moved();
            }
            Action::SelectAll => {
                self.content.perform(Action::SelectAll);
                self.cursor_moved();
            }
            Action::Click(_) | Action::Drag(_) | Action::SelectWord | Action::SelectLine => {
                self.content.perform(action);
            }
            // Never reaches here: `update` drops edits first.
            Action::Edit(_) => {}
        }
        self.settle();
    }

    /// The wheel scrolled `lines` down (positive) or up (negative).
    fn scrolled(&mut self, lines: i32) {
        let farthest = self.content.line_count().saturating_sub(1);
        let amount = lines.unsigned_abs() as usize;
        if lines < 0 {
            self.following = false;
            self.away = (self.away + amount).min(farthest);
        } else if lines > 0 {
            self.away = self.away.saturating_sub(amount);
            self.following = self.away == 0;
        }
    }

    /// The cursor moved: the view follows the end exactly when the cursor is
    /// on the last line, and is that far away from it otherwise.
    fn cursor_moved(&mut self) {
        let last = self.content.line_count().saturating_sub(1);
        let line = self.content.cursor().position.line;
        self.away = last.saturating_sub(line);
        self.following = self.away == 0;
    }
}

/// `lines` joined by newlines.
fn join<'a>(lines: impl Iterator<Item = &'a str>) -> String {
    let mut text = String::new();
    for (index, line) in lines.enumerate() {
        if index > 0 {
            text.push('\n');
        }
        text.push_str(line);
    }
    text
}

/// What the log view reports; hand each one to [`update`].
#[derive(Debug, Clone, PartialEq)]
pub enum LogViewEvent {
    /// The reader clicked, dragged, selected, moved or scrolled in the text
    /// (or tried to edit it: [`update`] drops that).
    Action(text_editor::Action),
    /// The "jump to the end" button.
    JumpToEnd,
    /// The "Copy all" button.
    CopyAll,
}

/// What [`update`] decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogViewOutcome {
    None,
    /// The whole text went to the clipboard: a caller may confirm it.
    Copied,
}

/// The pure reducer: no I/O besides the clipboard `Task` it returns, see the
/// module doc for the rules. Editing actions change nothing.
pub fn update<Message: 'static>(
    state: &mut LogViewState,
    event: LogViewEvent,
) -> (LogViewOutcome, Task<Message>) {
    match event {
        LogViewEvent::Action(action) => {
            if !action.is_edit() {
                state.apply(action);
            }
            (LogViewOutcome::None, Task::none())
        }
        LogViewEvent::JumpToEnd => {
            state.jump_to_end();
            (LogViewOutcome::None, Task::none())
        }
        LogViewEvent::CopyAll => (
            LogViewOutcome::Copied,
            iced::clipboard::write(state.full_text()),
        ),
    }
}

/// The captions of the log view's buttons, already translated.
#[derive(Debug, Clone)]
pub struct LogViewLabels<'a> {
    /// The button that appears when the reader is away from the end.
    pub jump_to_end: &'a str,
    pub copy_all: &'a str,
    /// The text area's height.
    pub height: Length,
}

impl<'a> LogViewLabels<'a> {
    /// These captions, over a text area 260 px high.
    pub fn new(jump_to_end: &'a str, copy_all: &'a str) -> Self {
        Self {
            jump_to_end,
            copy_all,
            height: Length::Fixed(260.0),
        }
    }

    /// The same, with the text area `height` high.
    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.height = height.into();
        self
    }
}

/// The log's text in the theme's monospace, on a field's fill, with a
/// "jump to the end" button while the reader is away from the end and a
/// "Copy all" button — see the module doc.
pub fn log_view<'a, Message: Clone + 'a>(
    state: &'a LogViewState,
    labels: LogViewLabels<'a>,
    on_event: impl Fn(LogViewEvent) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let jump = state.jump_visible().then(|| {
        button_sized(
            labels.jump_to_end,
            ButtonVariant::Secondary,
            ButtonSize::Small,
            on_event(LogViewEvent::JumpToEnd),
            theme,
        )
    });
    let copy = button_sized(
        labels.copy_all,
        ButtonVariant::Secondary,
        ButtonSize::Small,
        on_event(LogViewEvent::CopyAll),
        theme,
    );
    let text_area = text_editor(&state.content)
        .font(theme.fonts().mono)
        .size(theme.typography().mono)
        .padding(theme.spacing().sm)
        .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
        .height(labels.height)
        .on_action(move |action| on_event(LogViewEvent::Action(action)))
        .key_binding(read_only_binding)
        .style(mono_editor_style(theme));

    let mut actions = row![Space::new().width(Length::Fill)].spacing(theme.spacing().sm);
    if let Some(jump) = jump {
        actions = actions.push(jump);
    }
    actions = actions.push(copy);
    column![text_area, actions]
        .spacing(theme.spacing().sm)
        .width(Length::Fill)
        .into()
}

/// The editor's default key bindings, minus everything that would edit:
/// cut copies instead, and typing, pasting, Enter, Backspace and Delete do
/// nothing (and are left to the rest of the window).
fn read_only_binding<Message>(press: text_editor::KeyPress) -> Option<Binding<Message>> {
    match Binding::from_key_press(press)? {
        Binding::Cut => Some(Binding::Copy),
        Binding::Paste
        | Binding::Insert(_)
        | Binding::Enter
        | Binding::Backspace
        | Binding::Delete => None,
        other => Some(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbered(count: usize) -> LogViewState {
        let mut log = LogViewState::new(100);
        log.push_lines((1..=count).map(|n| format!("line {n}")));
        log
    }

    fn act(log: &mut LogViewState, action: Action) {
        let (outcome, _task) = update::<()>(log, LogViewEvent::Action(action));
        assert_eq!(outcome, LogViewOutcome::None);
    }

    /// What the editor holds, as opposed to what the log holds.
    fn shown(log: &LogViewState) -> String {
        // font-scan-allow: the editor content's text, not a text widget.
        log.content.text()
    }

    fn cursor_line(log: &LogViewState) -> usize {
        log.content.cursor().position.line
    }

    #[test]
    fn pushed_lines_are_the_text_in_order() {
        let mut log = LogViewState::new(10);
        assert!(log.is_empty());
        log.push_line("first");
        log.push_lines(["second", "third"]);
        assert_eq!(log.full_text(), "first\nsecond\nthird");
        assert_eq!(shown(&log), "first\nsecond\nthird");
        assert_eq!(log.len(), 3);
    }

    #[test]
    fn a_pushed_line_with_newlines_is_several_lines() {
        let mut log = LogViewState::new(10);
        log.push_line("a\r\nb\n");
        log.push_line("");
        assert_eq!(log.full_text(), "a\nb\n");
        assert_eq!(log.len(), 3);
        assert_eq!(shown(&log), "a\nb\n");
    }

    #[test]
    fn an_edit_changes_nothing() {
        let mut log = numbered(3);
        act(&mut log, Action::SelectAll);
        let before = (shown(&log), log.full_text(), log.content.cursor());
        for edit in [
            Edit::Insert('x'),
            Edit::Paste(Arc::new("rm -rf".to_string())),
            Edit::Enter,
            Edit::Indent,
            Edit::Unindent,
            Edit::Backspace,
            Edit::Delete,
        ] {
            act(&mut log, Action::Edit(edit));
        }
        assert_eq!((shown(&log), log.full_text(), log.content.cursor()), before);
        assert_eq!(
            log.content.selection().as_deref(),
            Some("line 1\nline 2\nline 3")
        );
    }

    #[test]
    fn movement_and_selection_apply() {
        let mut log = numbered(3);
        act(&mut log, Action::Move(Motion::DocumentStart));
        assert_eq!(cursor_line(&log), 0);
        act(&mut log, Action::Select(Motion::Down));
        assert_eq!(log.content.selection().as_deref(), Some("line 1\n"));
        act(&mut log, Action::SelectAll);
        assert_eq!(
            log.content.selection().as_deref(),
            Some("line 1\nline 2\nline 3")
        );
        act(&mut log, Action::Move(Motion::DocumentStart));
        act(&mut log, Action::SelectLine);
        assert_eq!(log.content.selection().as_deref(), Some("line 1"));
    }

    #[test]
    fn a_log_follows_the_end_by_default() {
        let mut log = numbered(5);
        assert!(log.is_following());
        assert!(!log.jump_visible());
        log.push_line("line 6");
        assert!(log.is_following());
        assert_eq!(cursor_line(&log), 5);
        assert_eq!(shown(&log), log.full_text());
    }

    #[test]
    fn moving_up_stops_following_and_shows_the_jump_button() {
        let mut log = numbered(5);
        act(&mut log, Action::Move(Motion::Up));
        assert!(!log.is_following());
        assert!(log.jump_visible());
    }

    #[test]
    fn scrolling_up_stops_following() {
        let mut log = numbered(50);
        act(&mut log, Action::Scroll { lines: -3 });
        assert!(log.jump_visible());
        // Scrolling down is not enough until it is all the way back.
        act(&mut log, Action::Scroll { lines: 2 });
        assert!(log.jump_visible());
        act(&mut log, Action::Scroll { lines: 1 });
        assert!(log.is_following());
    }

    #[test]
    fn scrolling_down_past_the_end_follows_again() {
        let mut log = numbered(50);
        act(&mut log, Action::Scroll { lines: -2 });
        act(&mut log, Action::Scroll { lines: 40 });
        assert!(log.is_following());
        assert!(!log.jump_visible());
    }

    #[test]
    fn lines_pushed_while_away_wait_out_of_sight() {
        let mut log = numbered(5);
        act(&mut log, Action::Move(Motion::Up));
        log.push_line("line 6");
        log.push_line("line 7");
        assert_eq!(log.len(), 7);
        assert!(log.full_text().ends_with("line 7"));
        assert_eq!(shown(&log), numbered(5).full_text());
        assert!(!log.is_following());
    }

    #[test]
    fn jumping_resumes_following_and_shows_the_waiting_lines() {
        let mut log = numbered(5);
        act(&mut log, Action::Move(Motion::DocumentStart));
        log.push_line("line 6");
        let (outcome, _task) = update::<()>(&mut log, LogViewEvent::JumpToEnd);
        assert_eq!(outcome, LogViewOutcome::None);
        assert!(log.is_following());
        assert!(!log.jump_visible());
        assert_eq!(shown(&log), log.full_text());
        assert_eq!(cursor_line(&log), 5);
        log.push_line("line 7");
        assert_eq!(shown(&log), log.full_text());
        assert_eq!(cursor_line(&log), 6);
    }

    #[test]
    fn jumping_after_a_wheel_scroll_moves_the_cursor_to_the_end() {
        let mut log = numbered(50);
        act(&mut log, Action::Scroll { lines: -10 });
        let _ = update::<()>(&mut log, LogViewEvent::JumpToEnd);
        assert!(log.is_following());
        assert_eq!(cursor_line(&log), 49);
    }

    #[test]
    fn reaching_the_end_by_hand_resumes_following() {
        let mut log = numbered(5);
        act(&mut log, Action::Move(Motion::DocumentStart));
        assert!(!log.is_following());
        act(&mut log, Action::Move(Motion::Down));
        act(&mut log, Action::Move(Motion::Down));
        act(&mut log, Action::Move(Motion::Down));
        assert!(!log.is_following());
        act(&mut log, Action::Move(Motion::Down));
        assert!(log.is_following());
        act(&mut log, Action::Move(Motion::Up));
        assert!(!log.is_following());
        act(&mut log, Action::Move(Motion::DocumentEnd));
        assert!(log.is_following());
    }

    #[test]
    fn reaching_the_end_by_hand_shows_the_waiting_lines() {
        let mut log = numbered(5);
        act(&mut log, Action::Move(Motion::Up));
        log.push_line("line 6");
        act(&mut log, Action::Move(Motion::DocumentEnd));
        assert!(log.is_following());
        assert_eq!(shown(&log), log.full_text());
    }

    #[test]
    fn a_selection_holds_new_lines_until_it_ends() {
        let mut log = numbered(5);
        act(&mut log, Action::SelectAll);
        log.push_line("line 6");
        assert_eq!(shown(&log), numbered(5).full_text());
        assert_eq!(
            log.content.selection().as_deref(),
            Some("line 1\nline 2\nline 3\nline 4\nline 5")
        );
        act(&mut log, Action::Move(Motion::DocumentEnd));
        assert_eq!(shown(&log), log.full_text());
    }

    #[test]
    fn the_bound_drops_the_oldest_lines() {
        let mut log = LogViewState::new(3);
        log.push_lines((1..=5).map(|n| format!("l{n}")));
        assert_eq!(log.full_text(), "l3\nl4\nl5");
        assert_eq!(shown(&log), "l3\nl4\nl5");
        assert_eq!(log.len(), 3);
        // One line at a time, the editor trimming its top line by line.
        log.push_line("l6");
        log.push_line("l7");
        assert_eq!(log.full_text(), "l5\nl6\nl7");
        assert_eq!(shown(&log), "l5\nl6\nl7");
    }

    #[test]
    fn the_bound_holds_with_many_lines_kept_and_a_few_dropped() {
        let mut log = LogViewState::new(40);
        log.push_lines((1..=40).map(|n| format!("l{n}")));
        for n in 41..=47 {
            log.push_line(format!("l{n}"));
            assert_eq!(shown(&log), log.full_text());
        }
        assert_eq!(log.len(), 40);
        assert!(log.full_text().starts_with("l8\nl9\n"));
        assert_eq!(cursor_line(&log), 39);
    }

    #[test]
    fn the_bound_holds_while_the_reader_is_away() {
        let mut log = LogViewState::new(4);
        log.push_lines(["a", "b", "c", "d"]);
        act(&mut log, Action::Move(Motion::DocumentStart));
        log.push_line("e");
        log.push_line("f");
        // The text under the reader's eyes did not move.
        assert_eq!(shown(&log), "a\nb\nc\nd");
        assert_eq!(log.full_text(), "c\nd\ne\nf");
        let _ = update::<()>(&mut log, LogViewEvent::JumpToEnd);
        assert_eq!(shown(&log), "c\nd\ne\nf");
        // More than the bound arrives while away: nothing old is left.
        act(&mut log, Action::Move(Motion::DocumentStart));
        log.push_lines(["g", "h", "i", "j", "k"]);
        assert_eq!(log.full_text(), "h\ni\nj\nk");
        let _ = update::<()>(&mut log, LogViewEvent::JumpToEnd);
        assert_eq!(shown(&log), "h\ni\nj\nk");
    }

    #[test]
    fn lowering_the_bound_drops_the_oldest_at_once() {
        let mut log = numbered(10);
        log.set_max_lines(4);
        assert_eq!(log.full_text(), "line 7\nline 8\nline 9\nline 10");
        assert_eq!(shown(&log), log.full_text());
        log.set_max_lines(0);
        assert_eq!(log.max_lines(), 1);
        assert_eq!(log.full_text(), "line 10");
    }

    #[test]
    fn lowering_the_bound_a_little_keeps_the_view_at_the_end() {
        let mut log = numbered(10);
        log.set_max_lines(8);
        assert_eq!(shown(&log), log.full_text());
        assert!(log.full_text().starts_with("line 3\n"));
        assert!(log.is_following());
        assert_eq!(cursor_line(&log), 7);
    }

    #[test]
    fn clearing_starts_over() {
        let mut log = numbered(5);
        act(&mut log, Action::Move(Motion::Up));
        log.clear();
        assert!(log.is_empty());
        assert!(log.is_following());
        assert_eq!(shown(&log), "");
        log.push_line("again");
        assert_eq!(shown(&log), "again");
    }

    #[test]
    fn copy_all_yields_the_whole_text() {
        let mut log = numbered(3);
        act(&mut log, Action::Move(Motion::Up));
        log.push_line("line 4");
        let (outcome, task) = update::<()>(&mut log, LogViewEvent::CopyAll);
        assert_eq!(outcome, LogViewOutcome::Copied);
        // One clipboard write, of the whole log, waiting lines included.
        assert_eq!(task.units(), 1);
        assert_eq!(log.full_text(), "line 1\nline 2\nline 3\nline 4");
        let (outcome, task) = update::<()>(&mut log, LogViewEvent::Action(Action::SelectAll));
        assert_eq!((outcome, task.units()), (LogViewOutcome::None, 0));
    }

    #[test]
    fn the_view_builds() {
        let theme = HyprnuxTheme::new(true);
        let mut log = numbered(3);
        let _: Element<'_, LogViewEvent> = log_view(
            &log,
            LogViewLabels::new("Jump to the end", "Copy all"),
            |event| event,
            &theme,
        );
        act(&mut log, Action::Move(Motion::Up));
        let _: Element<'_, LogViewEvent> = log_view(
            &log,
            LogViewLabels::new("Jump to the end", "Copy all").height(Length::Fill),
            |event| event,
            &theme,
        );
    }
}
