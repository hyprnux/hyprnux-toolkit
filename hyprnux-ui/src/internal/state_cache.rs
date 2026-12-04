//! A canvas `Cache` that also redraws when its program's own state changes.

use std::cell::RefCell;

use iced::widget::canvas::{Cache, Frame, Geometry};
use iced::{Renderer, Size};

/// A `canvas::Cache` keyed on the drawing program's own `State` as well as
/// its size — for a `canvas::Program` whose picture depends on that state
/// (hover, drag, scroll offset, highlighted row).
///
/// A bare `Cache` only redraws when its size changes
/// (`iced_graphics-0.14.0/src/geometry/cache.rs`), and the program's
/// `canvas::Action::request_redraw()` redraws the widget tree already built
/// without rebuilding the view. So a `Cache` created in `view()` keeps
/// serving its first picture until some unrelated message happens to
/// rebuild the view (a scrolled pick_list menu would lag by seconds).
///
/// Drawing uncached instead is not an option: per-frame canvas text is
/// shaped into iced_wgpu's shared text buffer cache and reused for as long
/// as it stays on screen, so a Phosphor glyph first shaped before the font
/// finished loading stays a fallback glyph for good (the showcase's
/// `--open-select` menu, open from the first frame, showed an unrelated
/// icon for its check mark). A `Cache` keeps its text in its own buffers,
/// dropped with the view that built them, so the rebuild after the font
/// loads shapes it again.
pub(crate) struct StateCache<S> {
    cache: Cache,
    drawn_for: RefCell<Option<S>>,
}

impl<S> Default for StateCache<S> {
    fn default() -> Self {
        Self {
            cache: Cache::default(),
            drawn_for: RefCell::new(None),
        }
    }
}

impl<S: Clone + PartialEq> StateCache<S> {
    /// `Cache::draw`, first clearing the cache when `state` differs from
    /// the state the cached picture was drawn for.
    pub(crate) fn draw(
        &self,
        renderer: &Renderer,
        size: Size,
        state: &S,
        draw_fn: impl FnOnce(&mut Frame),
    ) -> Geometry {
        let mut drawn_for = self.drawn_for.borrow_mut();
        if drawn_for.as_ref() != Some(state) {
            self.cache.clear();
            *drawn_for = Some(state.clone());
        }
        self.cache.draw(renderer, size, draw_fn)
    }
}
