//! The open panel's row list: the rows resolved for drawing, and the
//! canvas program that draws, scrolls and hit-tests them.

use crate::icons::{IconName, PHOSPHOR_FONT};
use crate::internal::state_cache::StateCache;
use crate::internal::text_fade::{fade_width_for, fill_line_with_fade};
use crate::primitives::form_controls::OptionIcon;
use iced::advanced::text::Alignment as TextAlignment;
use iced::alignment::Vertical;
use iced::keyboard::{self, key};
use iced::widget::canvas::{self, Geometry, Path, Text as CanvasText};
use iced::{border, mouse, touch, window, Color, Event, Font, Point, Rectangle, Size, Theme};
use std::rc::Rc;

use super::model::RowRef;
use super::{OptionPickerConfig, OptionPickerEvent, OptionRowStyle};

const H_PADDING: f32 = 12.0;
const ICON_COLUMN: f32 = 20.0;

// ---------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------

/// One row already resolved for drawing — `T`-free (see [`RowRef`]'s doc),
/// built fresh by [`draw_rows`] on every `view()` call. Every string here
/// is **owned**, not borrowed from `OptionPickerConfig` — deliberately:
/// `option_picker` embeds a `Vec<DrawRow>` inside the `canvas::Program` it
/// returns as part of this function's `Element<'a, Message>`, and `'a` is
/// the caller's own (`OptionPickerState`/`Message`) lifetime, not
/// `OptionPickerConfig`'s — a caller building `groups`/labels fresh, as a
/// local temporary, on every `view()` call (the `menu_button`/`pick_list`
/// convention this component follows — see those functions' own
/// `impl Borrow<[T]>` + `.to_string()` pattern) must be able to hand this
/// component a config that doesn't outlive that one call. Cloning the
/// handful of strings a single frame's visible rows need is cheap; keeping
/// a live borrow into a temporary `groups` vec across frames is not
/// expressible at all.
pub(super) enum DrawRow {
    Header {
        label: String,
        /// Mirrors [`RowRef::CollapsibleGroupHeader`] (`true`) vs
        /// [`RowRef::GroupHeader`] (`false`) — see [`Self::is_activatable`].
        collapsible: bool,
    },
    Status {
        label: String,
    },
    Collapsed {
        label: String,
    },
    Option {
        label: String,
        secondary: Option<String>,
        font: Option<Font>,
        leading: Option<OptionIcon>,
        checked: bool,
    },
}

impl DrawRow {
    fn is_activatable(&self) -> bool {
        match self {
            DrawRow::Option { .. } | DrawRow::Collapsed { .. } => true,
            DrawRow::Header { collapsible, .. } => *collapsible,
            DrawRow::Status { .. } => false,
        }
    }
}

// ---------------------------------------------------------------------
// Right-edge text fade — `OptionRowStyle::Sample`'s label/sample lines
// fade out at the row's right edge on a panel narrower than the line
// (routine for the sample pangram, drawn in whatever font it's showcasing)
// instead of hard-clipping. The fade lives in `crate::internal::text_fade`
// so `primitives::form_controls`'s dropdown trigger reuses the exact same
// fade for a long trigger label running under the chevron — see that
// module's own doc for the mechanics and why this can't be a gradient
// painted over the text.
// ---------------------------------------------------------------------

pub(super) fn draw_rows<T: PartialEq>(
    config: &OptionPickerConfig<'_, T>,
    refs: &[RowRef],
) -> Vec<DrawRow> {
    refs.iter()
        .map(|row_ref| match *row_ref {
            RowRef::Unavailable => DrawRow::Status {
                label: config.unavailable_label.unwrap_or("").to_string(),
            },
            RowRef::Loading => DrawRow::Status {
                label: config.loading_label.unwrap_or("").to_string(),
            },
            RowRef::NoMatch => DrawRow::Status {
                label: config.no_match_label.to_string(),
            },
            RowRef::GroupHeader(gi) => DrawRow::Header {
                label: config.groups[gi].title.clone(),
                collapsible: false,
            },
            RowRef::CollapsibleGroupHeader(gi) => DrawRow::Header {
                label: config.groups[gi].title.clone(),
                collapsible: true,
            },
            RowRef::CollapsedGroup(gi) => DrawRow::Collapsed {
                label: config.groups[gi]
                    .collapsed_label
                    .clone()
                    .unwrap_or_default(),
            },
            RowRef::Option(gi, oi) => {
                let option = &config.groups[gi].options[oi];
                let checked = config
                    .current
                    .is_some_and(|current| *current == option.value);
                DrawRow::Option {
                    label: option.label.clone(),
                    secondary: option.secondary.clone(),
                    font: option.font,
                    leading: option.leading.clone(),
                    checked,
                }
            }
        })
        .collect()
}

/// Per-instance state this canvas keeps across frames that has no meaning
/// to a caller — only the scroll offset and a "did `highlighted` change
/// since the last frame" marker (it drives the auto-scroll — see
/// `OptionRowList::update`'s `RedrawRequested` arm). Mirrors `menu_button::MenuListState`'s
/// `scroll_offset`; `highlighted` itself is *not* here — it's a field on
/// [`OptionRowList`] instead, sourced from [`OptionPickerState`] — see the
/// `option_picker` module doc's "state lives in the caller" note.
///
/// [`OptionPickerState`]: super::OptionPickerState
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct OptionRowListState {
    scroll_offset: Option<f32>,
    last_highlighted: Option<usize>,
}

/// The row-list canvas program — see the `option_picker` module doc's "Performance" note
/// for why this is a `canvas::Program` and not a `Column` of widgets.
pub(super) struct OptionRowList<'a, Message> {
    pub(super) rows: Vec<DrawRow>,
    /// Parallel to `rows` — each row's own height (headers/status rows are
    /// shorter than option rows, and option rows themselves vary by
    /// `style` — see [`option_picker`](super::option_picker)).
    pub(super) heights: Vec<f32>,
    /// Sourced from [`OptionPickerState::highlighted`] — this program never
    /// mutates it directly; every change goes out as a published
    /// [`OptionPickerEvent`] for the caller's [`update`](super::update) to apply, then
    /// comes back in on the next `view()` call.
    ///
    /// [`OptionPickerState::highlighted`]: super::OptionPickerState::highlighted
    pub(super) highlighted: Option<usize>,
    pub(super) style: OptionRowStyle,
    pub(super) sample_text: String,
    pub(super) ink: Color,
    pub(super) secondary_ink: Color,
    pub(super) header_ink: Color,
    pub(super) disabled_ink: Color,
    pub(super) highlight: Color,
    pub(super) scrollbar_track: Color,
    pub(super) scrollbar_thumb: Color,
    pub(super) label_font: Font,
    pub(super) header_font: Font,
    pub(super) label_size: f32,
    pub(super) caption_size: f32,
    pub(super) icon_size: f32,
    /// Whether any option row has a [`OptionRow::leading`](super::OptionRow::leading) icon, and the
    /// icons' size and the gap after them.
    pub(super) leading_column: bool,
    pub(super) leading_size: f32,
    pub(super) leading_gap: f32,
    pub(super) on_event: Rc<dyn Fn(OptionPickerEvent) -> Message + 'a>,
    pub(super) cache: StateCache<OptionRowListState>,
}

impl<'a, Message> OptionRowList<'a, Message> {
    fn content_height(&self) -> f32 {
        self.heights.iter().sum()
    }

    fn max_scroll(&self, viewport_height: f32) -> f32 {
        (self.content_height() - viewport_height).max(0.0)
    }

    fn row_top(&self, row: usize) -> f32 {
        self.heights[..row].iter().sum()
    }

    /// The row whose span contains local y-coordinate `y` (already
    /// scroll-adjusted), or `None` past the last row.
    fn row_at(&self, y: f32) -> Option<usize> {
        if y < 0.0 {
            return None;
        }
        let mut acc = 0.0;
        for (i, h) in self.heights.iter().enumerate() {
            if y < acc + h {
                return Some(i);
            }
            acc += h;
        }
        None
    }

    fn is_activatable(&self, row: usize) -> bool {
        self.rows.get(row).is_some_and(DrawRow::is_activatable)
    }

    /// Where this list should sit scrolled to *before* any interaction has
    /// touched it — the checked row, or the top. Same reasoning as
    /// `menu_button::MenuList::initial_scroll`'s own doc (nowhere earlier
    /// to compute this into persisted state).
    fn initial_scroll(&self, viewport_height: f32) -> f32 {
        let max_scroll = self.max_scroll(viewport_height);
        let Some(index) = self
            .rows
            .iter()
            .position(|row| matches!(row, DrawRow::Option { checked: true, .. }))
        else {
            return 0.0;
        };
        let row_bottom = self.row_top(index) + self.heights[index];
        (row_bottom - viewport_height).clamp(0.0, max_scroll)
    }

    fn effective_scroll(&self, state: &OptionRowListState, viewport_height: f32) -> f32 {
        state
            .scroll_offset
            .unwrap_or_else(|| self.initial_scroll(viewport_height))
    }

    fn scroll_into_view(&self, current: f32, row: usize, viewport_height: f32) -> f32 {
        let row_top = self.row_top(row);
        let row_bottom = row_top + self.heights[row];
        let max_scroll = self.max_scroll(viewport_height);
        if row_top < current {
            row_top.clamp(0.0, max_scroll)
        } else if row_bottom > current + viewport_height {
            (row_bottom - viewport_height).clamp(0.0, max_scroll)
        } else {
            current
        }
    }
}

impl<'a, Message: Clone> canvas::Program<Message> for OptionRowList<'a, Message> {
    type State = OptionRowListState;

    fn update(
        &self,
        state: &mut OptionRowListState,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let len = self.rows.len();
        if len == 0 {
            return None;
        }
        let viewport_height = bounds.height;

        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let position = cursor.position_in(bounds)?;
                let scroll = self.effective_scroll(state, viewport_height);
                let row = self.row_at(position.y + scroll)?;
                if self.is_activatable(row) && self.highlighted != Some(row) {
                    Some(canvas::Action::publish((self.on_event)(
                        OptionPickerEvent::Highlight(Some(row)),
                    )))
                } else {
                    None
                }
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                if !cursor.is_over(bounds) {
                    return None;
                }
                let max_scroll = self.max_scroll(viewport_height);
                if max_scroll <= 0.0 {
                    return None;
                }
                let dy = match *delta {
                    mouse::ScrollDelta::Lines { y, .. } => -y * 60.0,
                    mouse::ScrollDelta::Pixels { y, .. } => -y,
                };
                let current = self.effective_scroll(state, viewport_height);
                state.scroll_offset = Some((current + dy).clamp(0.0, max_scroll));
                Some(canvas::Action::request_redraw().and_capture())
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. }) => {
                let position = match event {
                    Event::Touch(touch::Event::FingerPressed { position, .. }) => bounds
                        .contains(*position)
                        .then(|| Point::new(position.x - bounds.x, position.y - bounds.y)),
                    _ => cursor.position_in(bounds),
                };
                position.and_then(|position| {
                    let scroll = self.effective_scroll(state, viewport_height);
                    let row = self.row_at(position.y + scroll)?;
                    Some(if self.is_activatable(row) {
                        canvas::Action::publish((self.on_event)(OptionPickerEvent::Pick(row)))
                            .and_capture()
                    } else {
                        canvas::Action::capture()
                    })
                })
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, .. }) => match key {
                key::Key::Named(key::Named::ArrowDown) => Some(canvas::Action::publish((self
                    .on_event)(
                    OptionPickerEvent::HighlightNext,
                ))),
                key::Key::Named(key::Named::ArrowUp) => Some(canvas::Action::publish((self
                    .on_event)(
                    OptionPickerEvent::HighlightPrev,
                ))),
                key::Key::Named(key::Named::Enter) => self.highlighted.map(|row| {
                    canvas::Action::publish((self.on_event)(OptionPickerEvent::Pick(row)))
                        .and_capture()
                }),
                _ => None,
            },
            Event::Window(window::Event::RedrawRequested(_)) => {
                if state.last_highlighted == self.highlighted {
                    return None;
                }
                state.last_highlighted = self.highlighted;
                let row = self.highlighted?;
                let current = self.effective_scroll(state, viewport_height);
                state.scroll_offset = Some(self.scroll_into_view(current, row, viewport_height));
                Some(canvas::Action::request_redraw())
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &OptionRowListState,
        renderer: &iced::Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let scroll = self.effective_scroll(state, bounds.height);
        let content_height = self.content_height();
        let scrollable = content_height > bounds.height + 0.5;

        // `scroll_offset` changes without a view rebuild, so the cache is
        // keyed on `state` (see `StateCache`).
        let geometry = self.cache.draw(renderer, bounds.size(), state, |frame| {
            let mut y = -scroll;
            for (i, row) in self.rows.iter().enumerate() {
                let h = self.heights[i];
                if y + h < 0.0 {
                    y += h;
                    continue;
                }
                if y > bounds.height {
                    break;
                }

                if self.highlighted == Some(i) && self.is_activatable(i) {
                    frame.fill(
                        &Path::rounded_rectangle(
                            Point::new(4.0, y + 2.0),
                            Size::new(bounds.width - 8.0, h - 4.0),
                            border::radius(6.0),
                        ),
                        self.highlight,
                    );
                }

                match row {
                    DrawRow::Header { label, .. } => {
                        frame.fill_text(CanvasText {
                            content: label.to_uppercase(),
                            position: Point::new(H_PADDING, y + h / 2.0),
                            size: self.caption_size.into(),
                            color: self.header_ink,
                            font: self.header_font,
                            align_y: Vertical::Center,
                            ..CanvasText::default()
                        });
                    }
                    DrawRow::Status { label } => {
                        frame.fill_text(CanvasText {
                            content: (*label).to_string(),
                            position: Point::new(H_PADDING, y + h / 2.0),
                            size: self.label_size.into(),
                            color: self.disabled_ink,
                            font: self.header_font,
                            align_y: Vertical::Center,
                            ..CanvasText::default()
                        });
                    }
                    DrawRow::Collapsed { label } => {
                        frame.fill_text(CanvasText {
                            content: (*label).to_string(),
                            position: Point::new(H_PADDING, y + h / 2.0),
                            size: self.label_size.into(),
                            color: self.ink,
                            font: self.label_font,
                            align_y: Vertical::Center,
                            ..CanvasText::default()
                        });
                    }
                    DrawRow::Option {
                        label,
                        secondary,
                        font,
                        leading,
                        checked,
                    } => {
                        let own_font = font.unwrap_or(self.label_font);
                        let mut x = H_PADDING;
                        if *checked {
                            frame.fill_text(CanvasText {
                                content: IconName::Check.codepoint().to_string(),
                                position: Point::new(x, y + h / 2.0),
                                size: self.icon_size.into(),
                                color: self.ink,
                                font: PHOSPHOR_FONT,
                                align_y: Vertical::Center,
                                ..CanvasText::default()
                            });
                        }
                        x += ICON_COLUMN;
                        // Once any row has an icon, every row keeps
                        // its room, so the labels line up.
                        if self.leading_column {
                            if let Some(icon) = leading {
                                icon.draw(
                                    frame,
                                    Point::new(x + self.leading_size / 2.0, y + h / 2.0),
                                    self.leading_size,
                                    self.ink,
                                    1.0,
                                );
                            }
                            x += self.leading_size + self.leading_gap;
                        }

                        match self.style {
                            OptionRowStyle::Name => {
                                frame.fill_text(CanvasText {
                                    content: (*label).to_string(),
                                    position: Point::new(x, y + h / 2.0),
                                    size: self.label_size.into(),
                                    color: self.ink,
                                    font: own_font,
                                    align_y: Vertical::Center,
                                    ..CanvasText::default()
                                });
                                if let Some(secondary) = secondary {
                                    frame.fill_text(CanvasText {
                                        content: (*secondary).to_string(),
                                        position: Point::new(bounds.width - H_PADDING, y + h / 2.0),
                                        size: self.caption_size.into(),
                                        color: self.secondary_ink,
                                        font: self.header_font,
                                        align_x: TextAlignment::Right,
                                        align_y: Vertical::Center,
                                        ..CanvasText::default()
                                    });
                                }
                            }
                            OptionRowStyle::Sample => {
                                // A narrow panel routinely can't fit
                                // either line (the label in the UI font, or
                                // — the common case — the sample pangram in
                                // whatever font it's showcasing). Rather
                                // than hard-clip at the row's right edge,
                                // `fill_line_with_fade` fades the tail
                                // instead, only when it actually overflows —
                                // see that function's doc for why this
                                // can't be a gradient drawn on top of the
                                // text.
                                let row = Rectangle::new(
                                    Point::new(0.0, y),
                                    Size::new(bounds.width - H_PADDING, h),
                                );
                                fill_line_with_fade(
                                    frame,
                                    row,
                                    CanvasText {
                                        content: (*label).to_string(),
                                        position: Point::new(x, y + h * 0.32),
                                        size: self.caption_size.into(),
                                        color: self.secondary_ink,
                                        font: self.label_font,
                                        align_y: Vertical::Center,
                                        ..CanvasText::default()
                                    },
                                    fade_width_for(self.caption_size),
                                );
                                fill_line_with_fade(
                                    frame,
                                    row,
                                    CanvasText {
                                        content: self.sample_text.to_string(),
                                        position: Point::new(x, y + h * 0.72),
                                        size: self.label_size.into(),
                                        color: self.ink,
                                        font: own_font,
                                        align_y: Vertical::Center,
                                        ..CanvasText::default()
                                    },
                                    fade_width_for(self.label_size),
                                );
                            }
                        }
                    }
                }

                y += h;
            }

            if scrollable {
                const TRACK_WIDTH: f32 = 3.0;
                const TRACK_INSET: f32 = 3.0;
                let track_x = bounds.width - TRACK_INSET - TRACK_WIDTH;
                frame.fill(
                    &Path::rectangle(
                        Point::new(track_x, 0.0),
                        Size::new(TRACK_WIDTH, bounds.height),
                    ),
                    self.scrollbar_track,
                );

                let max_scroll = self.max_scroll(bounds.height).max(1.0);
                let thumb_height =
                    (bounds.height * bounds.height / content_height).clamp(24.0, bounds.height);
                let thumb_y = (scroll / max_scroll) * (bounds.height - thumb_height);
                frame.fill(
                    &Path::rounded_rectangle(
                        Point::new(track_x, thumb_y),
                        Size::new(TRACK_WIDTH, thumb_height),
                        border::radius(TRACK_WIDTH / 2.0),
                    ),
                    self.scrollbar_thumb,
                );
            }
        });

        vec![geometry]
    }

    fn mouse_interaction(
        &self,
        _state: &OptionRowListState,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        let over_activatable = self.highlighted.is_some_and(|i| self.is_activatable(i));
        if cursor.is_over(bounds) && over_activatable {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
}
