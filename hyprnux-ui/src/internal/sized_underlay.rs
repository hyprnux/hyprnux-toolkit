//! Sizes a fixed-size "underlay" element to match a variable-size
//! "content" element's own resolved layout — see
//! [`content_sized_underlay`]'s doc for the mechanism and why a hand-rolled
//! `Widget` isn't needed for it.

use iced::widget::Stack;
use iced::{Element, Length};

/// Composes `underlay` beneath `content`, forcing `underlay` to exactly
/// `content`'s own resolved size instead of sizing it independently, draws
/// `underlay` first and `content` on top, and forwards every event/
/// interaction/operation through `content` first.
///
/// This exists for a glass shader backing content whose height is driven by
/// its own text/wrapping (a dialog's title/message column — see
/// `components::feedback::dialog_panel`, the first consumer) rather than a
/// size the caller already knows ahead of time (`components::menu_button::
/// menu_panel_surface`'s row-count-derived height, `components::action_bar`'s
/// fixed bar height — both still build their own glass-plus-border `Stack`
/// directly, at an already-known `Length::Fixed` size, rather than going
/// through this): `BackdropGlassProgram` needs concrete pixel dimensions to
/// sample/blur, and there is nowhere earlier than `content`'s own layout
/// pass to get them from. Plain `iced_widget::Stack` can't do this on its
/// own — its overall size is dictated by whichever child is its *base*
/// layer, so a glass `underlay` pushed as an ordinary (non-`push_under`)
/// child would have to be the one sized element, with nothing of its own to
/// size *to*.
///
/// Built on `Stack::push`/`push_under`, not a hand-rolled `Widget` impl:
/// `content` pushed first makes it the base layer, so it alone determines
/// the composed element's intrinsic size; `push_under(underlay)` then
/// inserts `underlay` as an *earlier-drawn* layer *without* joining that
/// size dictation. `Stack::layout` (verified against
/// `iced_widget-0.14.2/src/stack.rs`) lays the base out first, resolves the
/// `Stack`'s own final size from it, then lays out every other layer —
/// `underlay` included — against `layout::Limits::new(Size::ZERO, size)`: a
/// fresh window whose *maximum* is pinned to exactly `size` (its minimum
/// stays zero). `underlay` therefore needs `Length::Fill` on both axes (the
/// one `Length` that actually resolves to a `Limits`'s max — see
/// `Limits::resolve`) to occupy the size it's forced into, rather than some
/// independent guess of its own; a `Length::Fixed`/`Shrink` `underlay` would
/// resolve to its own size regardless of what it was handed.
///
/// Draw order (also `Stack`'s own, unrelated to size dictation):
/// `push_under` always inserts *before* every already-pushed layer, so
/// `underlay` draws first (the bottom layer) and `content` — the base —
/// draws on top. Event/operation dispatch is `Stack`'s own too: `update`/
/// `mouse_interaction` walk layers topmost-first and stop at whichever one
/// captures, so `content` — on top — gets first refusal of everything
/// (`underlay`, a non-interactive shader in every caller today, never
/// actually contests this).
///
/// `width`/`height` set the *composed* element's own declared size — passed
/// explicitly (rather than inferred from `content`'s `size_hint`, which
/// `Stack::push` would otherwise use for the very first child) so a
/// caller's already-known intent (e.g. `dialog_panel`'s fixed panel width,
/// `Length::Shrink` height) is unambiguous regardless of exactly how
/// `content` itself is built.
pub(crate) fn content_sized_underlay<'a, Message: 'a>(
    content: Element<'a, Message>,
    underlay: Element<'a, Message>,
    width: Length,
    height: Length,
) -> Element<'a, Message> {
    Stack::new()
        .push(content)
        .push_under(underlay)
        .width(width)
        .height(height)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::Space;

    /// The composed element must declare exactly the `width`/`height` the
    /// caller asked for — not something inferred from `content`'s own
    /// `size_hint` (which `Stack::push` would otherwise fall back to for a
    /// first child) — since a caller like `dialog_panel` relies on this to
    /// get a fixed-width, content-driven-height panel regardless of how
    /// `content` itself happens to be built.
    #[test]
    fn declares_the_caller_given_size_not_an_inferred_one() {
        let content: Element<'_, ()> = Space::new().width(200.0).height(40.0).into();
        let underlay: Element<'_, ()> =
            Space::new().width(Length::Fill).height(Length::Fill).into();

        let composed =
            content_sized_underlay(content, underlay, Length::Fixed(320.0), Length::Shrink);

        let size = composed.as_widget().size();
        assert_eq!(size.width, Length::Fixed(320.0));
        assert_eq!(size.height, Length::Shrink);
    }
}
