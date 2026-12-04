use iced::widget::text::IntoFragment;
use iced::widget::{button as iced_button, column, container};
use iced::{Element, Length};

use crate::appearance::SecondaryButtonStyle;
use crate::components::focus::{focusable, Focusable};
use crate::components::tooltip::{tooltip, TooltipPosition};
use crate::icons::icon_text;
use crate::primitives::count_badge::{icon_badge, icon_ring, on_icon_corner, IconBadge};
use crate::theme::{ButtonSize, ButtonVariant, HyprnuxTheme, Role, SurfaceLevel};

/// Every focusable button here rings at this radius — `theme.button_style`'s
/// own corner regardless of variant (always
/// `theme.radii_for(SurfaceLevel::Regular)`), so the ring reads as an
/// outline of the button's actual shape.
pub(crate) fn button_ring_radius(theme: &HyprnuxTheme) -> f32 {
    theme.radii_for(SurfaceLevel::Regular)
}

/// The focus ring's radius around an action button of `variant`: the
/// pill's for a raised or glass secondary button, [`button_ring_radius`]
/// otherwise.
pub(crate) fn action_ring_radius(variant: ButtonVariant, theme: &HyprnuxTheme) -> f32 {
    if variant == ButtonVariant::Secondary
        && theme.secondary_button_style() != SecondaryButtonStyle::Flat
    {
        theme.radii().pill
    } else {
        button_ring_radius(theme)
    }
}

/// An action button of `variant` around `content` (already padded and
/// sized): a button in [`HyprnuxTheme::action_button_style`], or, for a
/// secondary button on the compositor's glass
/// ([`HyprnuxTheme::secondary_on_glass`]), that button on a pill of the
/// glass, `width` wide and `height` tall. There its hover and press are drawn inside the
/// glass, which covers whatever is drawn under it. `.padding(0)`: `content`
/// already has the exact height and side padding, and iced's default button
/// padding would otherwise add to it.
pub(crate) fn action_frame<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    variant: ButtonVariant,
    on_press: Option<Message>,
    width: Length,
    height: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    if !theme.secondary_on_glass(variant) {
        return iced_button(content)
            .width(width)
            .padding(0)
            .style(theme.action_button_style(variant))
            .on_press_maybe(on_press)
            .into();
    }
    let colors = *theme.colors();
    let radius = height / 2.0;
    let inner = iced_button(content)
        .width(width)
        .padding(0)
        .style(move |_: &iced::Theme, status| {
            use iced::widget::button::{Status, Style};
            let background = match status {
                Status::Hovered => Some(colors.hover_overlay.into()),
                Status::Pressed => Some(colors.pressed_overlay.into()),
                Status::Active | Status::Disabled => None,
            };
            Style {
                background,
                text_color: if status == Status::Disabled {
                    colors.text_disabled
                } else {
                    colors.text_primary
                },
                border: iced::Border {
                    radius: radius.into(),
                    ..iced::Border::default()
                },
                ..Style::default()
            }
        })
        .on_press_maybe(on_press);
    crate::components::glass_item(
        inner,
        width,
        Length::Fixed(height),
        theme.glass(Role::Item).with_corner_radius(radius),
        "secondary-button",
    )
}

fn text_color_for(variant: ButtonVariant, theme: &HyprnuxTheme, disabled: bool) -> iced::Color {
    if disabled {
        return theme.colors().text_disabled;
    }
    match variant {
        ButtonVariant::Primary | ButtonVariant::Danger => theme.colors().text_on_accent,
        ButtonVariant::Secondary | ButtonVariant::Ghost => theme.colors().text_primary,
    }
}

/// Styled button with variant-driven appearance. Renders at
/// `ButtonSize::Regular` (`sizing.control_height`) — use
/// `button_sized`/`button_small` for the dense-row height.
///
/// Every text label here (`button`, `button_sized`, `button_disabled`,
/// `link_button`) takes any [`IntoFragment`] — a borrowed `&str`, or an
/// owned `String` built in `view` (an interpolated, translated label) that
/// nothing outlives the element to lend.
pub fn button<'a, Message: Clone + 'a>(
    label: impl IntoFragment<'a>,
    variant: ButtonVariant,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    button_sized(label, variant, ButtonSize::Regular, on_press, theme)
}

/// Styled button at an explicit [`ButtonSize`] — `Small` (24px) for dense
/// rows (list actions, toolbars), `Regular` for standalone use. The content
/// is wrapped in a fixed-height, vertically-centered container so the
/// rendered height is exactly `size.height(theme)` regardless of the
/// label's intrinsic text metrics.
///
/// The label never wraps (`Wrapping::None`): a button squeezed narrower
/// than its label's intrinsic width — e.g. a fixed-width `action_bar`
/// `FloatingCapsule` too tight for its content, see that enum's doc — would
/// otherwise break the label onto a second line, which grows the button
/// (and, inside a fixed-height bar, clips or misaligns it) instead of the
/// caller's layout problem staying visible as single-line overflow.
/// `key_value`/`key_value_mono`
/// (`components::data_display`) establish the same "never wrap, overflow
/// or clip instead" convention for fixed-width label-ish text.
pub fn button_sized<'a, Message: Clone + 'a>(
    label: impl IntoFragment<'a>,
    variant: ButtonVariant,
    size: ButtonSize,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let text_color = text_color_for(variant, theme, false);
    let content = container(
        iced::widget::text(label)
            .size(theme.typography().body)
            .font(theme.text_at_weight(theme.typography().weights.medium))
            .style(theme.text_style(text_color))
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .padding([0.0, theme.spacing().md])
    .center_y(Length::Fixed(size.height(theme)));

    let activate = on_press.clone();
    let button = action_frame(
        content,
        variant,
        Some(on_press),
        Length::Shrink,
        size.height(theme),
        theme,
    );
    focusable(
        button,
        Some(activate),
        action_ring_radius(variant, theme),
        theme,
    )
}

/// A visually disabled button — no `on_press`, `text_disabled` label. For
/// demoing/using the `Status::Disabled` styling where a real interactive
/// button can't be pressed.
pub fn button_disabled<'a, Message: Clone + 'a>(
    label: impl IntoFragment<'a>,
    variant: ButtonVariant,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let text_color = text_color_for(variant, theme, true);
    let content = container(
        iced::widget::text(label)
            .size(theme.typography().body)
            .font(theme.text_at_weight(theme.typography().weights.medium))
            .style(theme.text_style(text_color))
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .padding([0.0, theme.spacing().md])
    .center_y(Length::Fixed(ButtonSize::Regular.height(theme)));

    action_frame(
        content,
        variant,
        None,
        Length::Shrink,
        ButtonSize::Regular.height(theme),
        theme,
    )
}

/// Button with a leading Phosphor icon + label. `label` takes
/// `impl Into<String>` (rather than `button`/`button_sized`'s borrowed
/// `&'a str`) so a caller can pass an owned, translated string built at
/// render time — e.g. `editable_list_with_labels`'s add-row button — without
/// fighting the borrow checker over its lifetime; a `&str` literal still
/// works at every existing call site via `Into<String>`.
pub fn button_with_icon<'a, Message: Clone + 'a>(
    icon_name: crate::icons::IconName,
    label: impl Into<String>,
    variant: ButtonVariant,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    icon_button_labelled(icon_name, label.into(), variant, on_press, None, theme).into()
}

/// [`button_with_icon`] with a widget id, so the app can give focus back to
/// it (after a side sheet it opened) with `iced::widget::operation::focus(id)`.
/// The button never takes focus by itself.
pub fn button_with_icon_with_id<'a, Message: Clone + 'a>(
    icon_name: crate::icons::IconName,
    label: impl Into<String>,
    variant: ButtonVariant,
    on_press: Message,
    id: impl Into<iced::widget::Id>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    icon_button_labelled(
        icon_name,
        label.into(),
        variant,
        on_press,
        Some(id.into()),
        theme,
    )
    .into()
}

/// [`button_with_icon`]'s body, shared with [`button_with_icon_with_id`]: the
/// id, when there is one, lands on the [`Focusable`] — the Tab stop that
/// takes the focus.
fn icon_button_labelled<'a, Message: Clone + 'a>(
    icon_name: crate::icons::IconName,
    label: String,
    variant: ButtonVariant,
    on_press: Message,
    id: Option<iced::widget::Id>,
    theme: &HyprnuxTheme,
) -> Focusable<'a, Message> {
    let content = icon_label_content(icon_name, label, variant, false, theme);

    let activate = on_press.clone();
    let height = ButtonSize::Regular.height(theme);
    let button = action_frame(
        content,
        variant,
        Some(on_press),
        Length::Shrink,
        height,
        theme,
    );
    let stop =
        Focusable::new(button, action_ring_radius(variant, theme), theme).on_activate(activate);
    match id {
        Some(id) => stop.id(id),
        None => stop,
    }
}

/// A visually disabled [`button_with_icon`] — same geometry (leading icon +
/// label in the `Regular` height), no `on_press`, `text_disabled` ink on both
/// glyph and label, and — as every disabled control — not a Tab stop (no
/// `focusable` wrapper).
pub fn button_with_icon_disabled<'a, Message: Clone + 'a>(
    icon_name: crate::icons::IconName,
    label: impl Into<String>,
    variant: ButtonVariant,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let content = icon_label_content(icon_name, label.into(), variant, true, theme);

    action_frame(
        content,
        variant,
        None,
        Length::Shrink,
        ButtonSize::Regular.height(theme),
        theme,
    )
}

/// [`button_with_icon`]'s content, shared with [`button_with_icon_disabled`]:
/// the leading icon and label in `variant`'s ink (its disabled ink when
/// `disabled`), padded and centered in the `Regular` button height.
fn icon_label_content<'a, Message: 'a>(
    icon_name: crate::icons::IconName,
    label: String,
    variant: ButtonVariant,
    disabled: bool,
    theme: &HyprnuxTheme,
) -> iced::widget::Container<'a, Message> {
    let text_color = text_color_for(variant, theme, disabled);
    container(
        iced::widget::row![
            icon_text(icon_name, theme.sizing().icon_medium).style(theme.text_style(text_color)),
            iced::widget::text(label)
                .size(theme.typography().body)
                .font(theme.text_at_weight(theme.typography().weights.medium))
                .style(theme.text_style(text_color))
                .wrapping(iced::widget::text::Wrapping::None),
        ]
        .spacing(theme.spacing().xs)
        .align_y(iced::Alignment::Center),
    )
    .padding([0.0, theme.spacing().md])
    .center_y(Length::Fixed(ButtonSize::Regular.height(theme)))
}

/// Icon-only compact button, square `control_height x control_height`.
pub fn icon_button<'a, Message: Clone + 'a>(
    icon_name: crate::icons::IconName,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    badged_icon_button(icon_name, IconBadge::None, 0.0, on_press, theme).into()
}

/// [`icon_button`] with a badge on its icon's top-right corner: a
/// dot, a count ("99+" past 99) or a status glyph, drawn over the button
/// without changing its size, so a toolbar does not shift when the badge
/// comes and goes. Still one Tab stop. A [`IconBadge::Dot`] says nothing
/// by itself: give the button a tooltip that does.
pub fn icon_button_with_badge<'a, Message: Clone + 'a>(
    icon_name: crate::icons::IconName,
    badge: IconBadge,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    badged_icon_button(icon_name, badge, 0.0, on_press, theme).into()
}

/// [`icon_button_with_badge`] for an [`IconBadge::Progress`] of unknown
/// extent (`fraction` `None`): its arc turns once per cycle of `phase`
/// (`0.0..1.0`, wrapping), which the caller owns like a skeleton's: it
/// keeps the start instant, passes
/// [`indeterminate_phase`](crate::primitives::indeterminate_phase) of the
/// time since, and redraws from [`spinner_ticks`](crate::primitives::spinner_ticks)
/// only while the ring is on screen. The button holds no state and starts
/// no timer. Other badges, and a known fraction, ignore `phase`;
/// [`icon_button_with_badge`] is this at phase 0, a ring that does not turn.
pub fn icon_button_with_badge_phase<'a, Message: Clone + 'a>(
    icon_name: crate::icons::IconName,
    badge: IconBadge,
    phase: f32,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    badged_icon_button(icon_name, badge, phase, on_press, theme).into()
}

/// [`icon_button_with_badge`] with a widget id, so the app can give focus
/// back to it (after a dialog it opened) with
/// `iced::widget::operation::focus(id)`.
pub fn icon_button_with_badge_id<'a, Message: Clone + 'a>(
    icon_name: crate::icons::IconName,
    badge: IconBadge,
    on_press: Message,
    id: impl Into<iced::widget::Id>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    badged_icon_button(icon_name, badge, 0.0, on_press, theme)
        .id(id)
        .into()
}

/// [`icon_button_with_badge_phase`] with a widget id, as
/// [`icon_button_with_badge_id`].
pub fn icon_button_with_badge_phase_id<'a, Message: Clone + 'a>(
    icon_name: crate::icons::IconName,
    badge: IconBadge,
    phase: f32,
    on_press: Message,
    id: impl Into<iced::widget::Id>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    badged_icon_button(icon_name, badge, phase, on_press, theme)
        .id(id)
        .into()
}

fn badged_icon_button<'a, Message: Clone + 'a>(
    icon_name: crate::icons::IconName,
    badge: IconBadge,
    phase: f32,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Focusable<'a, Message> {
    let style = theme.button_style(ButtonVariant::Ghost);
    let h = ButtonSize::Regular.height(theme);
    let icon = theme.sizing().icon_medium;
    let content = container(icon_text(icon_name, icon))
        .center_x(Length::Fixed(h))
        .center_y(Length::Fixed(h));
    // The ring lies under the icon in the button's own box: no extra size.
    let content: Element<'a, Message> = match icon_ring(badge, phase, theme) {
        Some(ring) => iced::widget::stack![
            container(ring)
                .center_x(Length::Fixed(h))
                .center_y(Length::Fixed(h)),
            content,
        ]
        .into(),
        None => content.into(),
    };
    let content: Element<'a, Message> = match icon_badge(badge, theme) {
        Some(badge) => {
            let origin = (h - icon) / 2.0;
            on_icon_corner(content, badge, iced::Point::new(origin, origin), icon)
        }
        None => content,
    };

    let activate = on_press.clone();
    let button = iced_button(content)
        .padding(0)
        .style(style)
        .on_press(on_press);
    Focusable::new(button, button_ring_radius(theme), theme).on_activate(activate)
}

/// Icon-only compact button at the 24px dense-row size.
pub fn icon_button_small<'a, Message: Clone + 'a>(
    icon_name: crate::icons::IconName,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let style = theme.button_style(ButtonVariant::Ghost);
    let h = ButtonSize::Small.height(theme);
    let content = container(icon_text(icon_name, theme.sizing().icon_small))
        .center_x(Length::Fixed(h))
        .center_y(Length::Fixed(h));

    let activate = on_press.clone();
    let button = iced_button(content)
        .padding(0)
        .style(style)
        .on_press(on_press);
    focusable(button, Some(activate), button_ring_radius(theme), theme)
}

/// A disabled button that says why: [`button_disabled`], the `reason` on a
/// short line right under it, and the same `reason` as its tooltip. For an
/// action the user can see but not take right now ("Too late to cancel:
/// finishing up"). The line is plain visible text, so it reads without
/// hovering; iced 0.14 has no accessibility tree, so no screen reader
/// announces it yet.
pub fn button_disabled_with_reason<'a, Message: Clone + 'a>(
    label: impl IntoFragment<'a>,
    variant: ButtonVariant,
    reason: impl Into<String>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let reason = reason.into();
    let button = tooltip(
        button_disabled(label, variant, theme),
        reason.clone(),
        TooltipPosition::Top,
        theme,
    );
    // The secondary ink, not a caption's tertiary: the reason is what the
    // user reads instead of pressing.
    let line = iced::widget::text(reason)
        .font(theme.fonts().small)
        .size(theme.typography().caption)
        .style(theme.text_style(theme.colors().text_secondary));
    column![button, line].spacing(theme.spacing().xxs).into()
}

/// A visually disabled icon-only button, for demoing/using the
/// `Status::Disabled` styling.
pub fn icon_button_disabled<'a, Message: Clone + 'a>(
    icon_name: crate::icons::IconName,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let style = theme.button_style(ButtonVariant::Ghost);
    let h = ButtonSize::Regular.height(theme);
    let content = container(
        icon_text(icon_name, theme.sizing().icon_medium)
            .style(theme.text_style(theme.colors().text_disabled)),
    )
    .center_x(Length::Fixed(h))
    .center_y(Length::Fixed(h));

    iced_button(content).padding(0).style(style).into()
}

/// Text-only link-style button.
pub fn link_button<'a, Message: Clone + 'a>(
    label: impl IntoFragment<'a>,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let activate = on_press.clone();
    let button = link_frame(label, theme.accent_text(), theme).on_press(on_press);
    focusable(button, Some(activate), button_ring_radius(theme), theme)
}

/// [`link_button`] with nothing to do: the same label in `text_disabled`,
/// not pressable and not a Tab stop.
pub fn link_button_disabled<'a, Message: Clone + 'a>(
    label: impl IntoFragment<'a>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    link_frame(label, theme.colors().text_disabled, theme).into()
}

/// A link button's label and frame, in `ink`, with no press yet.
fn link_frame<'a, Message: 'a>(
    label: impl IntoFragment<'a>,
    ink: iced::Color,
    theme: &HyprnuxTheme,
) -> iced::widget::Button<'a, Message> {
    iced_button(
        iced::widget::text(label)
            .size(theme.typography().body)
            .font(theme.text_at_weight(theme.typography().weights.medium))
            .style(theme.text_style(ink))
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .padding([theme.spacing().xxs, theme.spacing().xs])
    .style(theme.button_style(ButtonVariant::Ghost))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size_of(element: &mut Element<'_, ()>) -> iced::Size {
        let mut tree = iced::advanced::widget::Tree::new(&*element);
        let renderer = crate::internal::test_support::renderer();
        element
            .as_widget_mut()
            .layout(
                &mut tree,
                &renderer,
                &iced::advanced::layout::Limits::new(
                    iced::Size::ZERO,
                    iced::Size::new(400.0, 400.0),
                ),
            )
            .size()
    }

    /// A progress ring and its count pill are drawn over the button's own
    /// box: the size is the plain button's, whatever the fraction, the
    /// count or the phase.
    #[test]
    fn a_progress_ring_keeps_the_button_size() {
        use crate::icons::IconName;
        let theme = HyprnuxTheme::new(true);
        let mut plain = icon_button::<()>(IconName::DownloadSimple, (), &theme);
        let plain = size_of(&mut plain);
        let cases = [
            (Some(0.4), Some(3)),
            (Some(1.0), None),
            (None, Some(120)),
            (None, None),
        ];
        for (fraction, count) in cases {
            for phase in [0.0, 0.3, 0.99] {
                let badge = IconBadge::Progress { fraction, count };
                let mut button = icon_button_with_badge_phase::<()>(
                    IconName::DownloadSimple,
                    badge,
                    phase,
                    (),
                    &theme,
                );
                assert_eq!(
                    size_of(&mut button),
                    plain,
                    "{fraction:?} {count:?} {phase}"
                );
            }
            let badge = IconBadge::Progress { fraction, count };
            let mut still =
                icon_button_with_badge::<()>(IconName::DownloadSimple, badge, (), &theme);
            assert_eq!(size_of(&mut still), plain);
        }
    }

    /// A label built in `view` (an interpolated translation) is an owned
    /// `String` nothing else keeps alive — it must be accepted as is, next
    /// to the borrowed `&str` every existing caller passes.
    #[test]
    fn text_buttons_take_owned_and_borrowed_labels() {
        let theme = HyprnuxTheme::new(true);
        let name = "Wi-Fi";
        let _: Element<'_, ()> = button(
            format!("Forget {name}"),
            ButtonVariant::Secondary,
            (),
            &theme,
        );
        let _: Element<'_, ()> = button("Forget", ButtonVariant::Secondary, (), &theme);
        let _: Element<'_, ()> = button_sized(
            format!("Forget {name}"),
            ButtonVariant::Primary,
            ButtonSize::Small,
            (),
            &theme,
        );
        let _: Element<'_, ()> =
            button_disabled(format!("Forget {name}"), ButtonVariant::Secondary, &theme);
        let _: Element<'_, ()> = link_button(format!("Forget {name}"), (), &theme);
    }

    /// The tree and layout of `element`, for running operations on it.
    fn laid_out(
        element: &mut Element<'static, ()>,
        renderer: &iced::Renderer,
    ) -> (iced::advanced::widget::Tree, iced::advanced::layout::Node) {
        let mut tree = iced::advanced::widget::Tree::new(&*element);
        let node = element.as_widget_mut().layout(
            &mut tree,
            renderer,
            &iced::advanced::layout::Limits::new(iced::Size::ZERO, iced::Size::new(800.0, 600.0)),
        );
        (tree, node)
    }

    /// The ids the Tab stops of `element` report, in order.
    fn stop_ids(
        element: &mut Element<'static, ()>,
        renderer: &iced::Renderer,
    ) -> Vec<Option<iced::widget::Id>> {
        use iced::advanced::widget::{operation, Operation};

        struct Ids(Vec<Option<iced::widget::Id>>);
        impl Operation for Ids {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
                operate(self);
            }

            fn focusable(
                &mut self,
                id: Option<&iced::widget::Id>,
                _bounds: iced::Rectangle,
                _state: &mut dyn operation::Focusable,
            ) {
                self.0.push(id.cloned());
            }
        }

        let (mut tree, node) = laid_out(element, renderer);
        let mut ids = Ids(Vec::new());
        element.as_widget_mut().operate(
            &mut tree,
            iced::advanced::Layout::new(&node),
            renderer,
            &mut ids,
        );
        ids.0
    }

    /// The id of the focused Tab stop of `element` once `operation` has run
    /// on it, `None` when nothing is focused.
    fn focused_after(
        element: &mut Element<'static, ()>,
        renderer: &iced::Renderer,
        operation: Option<&mut dyn iced::advanced::widget::Operation>,
    ) -> Option<iced::widget::Id> {
        use crate::components::focus::FindFocusSlot;

        let (mut tree, node) = laid_out(element, renderer);
        let layout = iced::advanced::Layout::new(&node);
        if let Some(operation) = operation {
            element
                .as_widget_mut()
                .operate(&mut tree, layout, renderer, operation);
        }
        let mut find = FindFocusSlot::default();
        element
            .as_widget_mut()
            .operate(&mut tree, layout, renderer, &mut find);
        find.found.and_then(|slot| slot.id)
    }

    /// Two buttons with ids, side by side.
    fn id_buttons(theme: &HyprnuxTheme) -> Element<'static, ()> {
        iced::widget::row![
            button_with_icon_with_id(
                crate::icons::IconName::Plus,
                "Add",
                ButtonVariant::Primary,
                (),
                "add-button",
                theme,
            ),
            button_with_icon_with_id(
                crate::icons::IconName::Trash,
                "Delete",
                ButtonVariant::Danger,
                (),
                "delete-button",
                theme,
            ),
        ]
        .into()
    }

    /// The id lands on the Tab stop of each button, where a focus operation
    /// finds it.
    #[test]
    fn button_with_icon_with_id_reports_its_id_on_its_tab_stop() {
        let theme = HyprnuxTheme::new(true);
        let renderer = crate::internal::test_support::renderer();
        let mut buttons = id_buttons(&theme);
        assert_eq!(
            stop_ids(&mut buttons, &renderer),
            vec![
                Some(iced::widget::Id::new("add-button")),
                Some(iced::widget::Id::new("delete-button")),
            ]
        );
    }

    /// `operation::focus(id)` gives the focus to the button with that id
    /// and to no other; the buttons never take it by themselves.
    #[test]
    fn focus_by_id_focuses_the_button() {
        let theme = HyprnuxTheme::new(true);
        let renderer = crate::internal::test_support::renderer();

        let mut idle = id_buttons(&theme);
        assert_eq!(focused_after(&mut idle, &renderer, None), None);

        let mut page = id_buttons(&theme);
        assert_eq!(
            focused_after(
                &mut page,
                &renderer,
                Some(&mut iced::advanced::widget::operation::focusable::focus(
                    iced::widget::Id::new("delete-button")
                )),
            ),
            Some(iced::widget::Id::new("delete-button"))
        );
    }

    /// The plain button is still one Tab stop, without an id, and the same
    /// size as the one with an id.
    #[test]
    fn button_with_icon_has_no_id_and_the_same_size() {
        let theme = HyprnuxTheme::new(true);
        let renderer = crate::internal::test_support::renderer();
        let mut plain: Element<'static, ()> = button_with_icon(
            crate::icons::IconName::Plus,
            "Add",
            ButtonVariant::Secondary,
            (),
            &theme,
        );
        let mut with_id: Element<'static, ()> = button_with_icon_with_id(
            crate::icons::IconName::Plus,
            "Add",
            ButtonVariant::Secondary,
            (),
            "add-button",
            &theme,
        );
        assert_eq!(stop_ids(&mut plain, &renderer), vec![None]);
        let (_, plain_node) = laid_out(&mut plain, &renderer);
        let (_, id_node) = laid_out(&mut with_id, &renderer);
        assert_eq!(plain_node.size(), id_node.size());
    }
}
