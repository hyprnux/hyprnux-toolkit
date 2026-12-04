use std::sync::Arc;

use iced::widget::{button as iced_button, column, container, row};
use iced::{Color, Element, Length};

use crate::icons::{icon_text, IconName};
use crate::primitives;
use crate::theme::{scale_alpha, ButtonVariant, HyprnuxTheme};

/// Color picker with preset swatches and hex input.
/// Displays a row of circular color buttons followed by a hex text field;
/// where the row can't hold both, the swatches wrap onto more lines and
/// the hex field goes under them ([`first_fit`](fn@super::first_fit)).
pub fn color_picker<'a, Message: Clone + 'a>(
    current: &str,
    presets: &'a [String],
    on_change: impl Fn(String) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let on_change: Arc<dyn Fn(String) -> Message + 'a> = Arc::new(on_change);
    let hex_input = |on_change: Arc<dyn Fn(String) -> Message + 'a>| {
        primitives::text_field("#RRGGBB", current, move |s| on_change(s), theme)
    };
    color_picker_layout(
        current,
        presets,
        Some(on_change.clone()),
        [hex_input(on_change.clone()), hex_input(on_change)],
        theme,
    )
}

/// A visually disabled [`color_picker`]: same layout, the swatches inert
/// ([`color_swatch`] with no `on_press`: not Tab stops, dimmed) and the
/// hex field a [`primitives::text_field_disabled`] in the same 120px cell.
pub fn color_picker_disabled<'a, Message: Clone + 'a>(
    current: &str,
    presets: &'a [String],
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let hex_input = || primitives::text_field_disabled("#RRGGBB", current, theme);
    color_picker_layout(current, presets, None, [hex_input(), hex_input()], theme)
}

/// One round preset swatch of [`color_picker`], for a caller laying its
/// own swatches out: `preset` a `#RRGGBB` color, `active` the current one
/// (a 2px ring and a check), `on_press: None` inert and dimmed (fill alpha
/// x0.45, the ring and check at x0.6). An inactive swatch has a 1px
/// `border_subtle` outline, a hairline, not a visible edge: a light swatch
/// on a light card stands at about 1.2:1, so a color close to the card's
/// own barely shows its round. A dimmed one has a stronger line
/// (`DISABLED_OUTLINE_ALPHA`), since its dimmed fill does not help.
pub fn color_swatch<'a, Message: Clone + 'a>(
    preset: &str,
    active: bool,
    on_press: Option<Message>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let disabled = on_press.is_none();
    // A malformed preset (a typo in a manifest) shows mid-gray, never panics.
    let color =
        crate::appearance::parse_hex_color(preset).unwrap_or(crate::tokens::color_picker::FALLBACK);
    let ring_alpha = if disabled { 0.6 } else { 1.0 };
    let fill = if disabled {
        scale_alpha(color, 0.45)
    } else {
        color
    };
    let outline = if disabled {
        scale_alpha(
            theme.colors().text_tertiary,
            crate::tokens::color_picker::DISABLED_OUTLINE_ALPHA,
        )
    } else {
        theme.colors().border_subtle
    };
    let swatch_size = theme.sizing().icon_large;

    let swatch_content: Element<'a, Message> = if active {
        icon_text(IconName::Check, theme.sizing().icon_small)
            .style(theme.text_style(scale_alpha(contrast_color(color), ring_alpha)))
            .into()
    } else {
        iced::widget::Space::new().into()
    };

    let swatch = iced_button(
        container(swatch_content)
            .width(swatch_size)
            .height(swatch_size)
            .center_x(swatch_size)
            .center_y(swatch_size)
            .style(move |_theme: &iced::Theme| container::Style {
                background: Some(fill.into()),
                border: iced::Border {
                    radius: (swatch_size / 2.0).into(),
                    width: if active { 2.0 } else { 1.0 },
                    color: if active {
                        scale_alpha(crate::tokens::color_picker::ACTIVE_RING, ring_alpha)
                    } else {
                        outline
                    },
                },
                ..Default::default()
            }),
    )
    .padding(0)
    .style(
        move |_theme: &iced::Theme, _status| iced::widget::button::Style {
            background: None,
            border: iced::Border::default(),
            shadow: iced::Shadow::default(),
            // The check's own ink (it sets it itself).
            text_color: scale_alpha(contrast_color(color), ring_alpha),
            snap: false,
        },
    )
    .on_press_maybe(on_press.clone());
    // A Tab stop, Enter or Space picks it; a disabled one is none.
    super::focus::focusable(swatch, on_press, swatch_size / 2.0, theme)
}

/// [`color_picker`]'s layout, shared with [`color_picker_disabled`]
/// (`on_change: None`): the swatches and the hex field on one line, else
/// the swatches wrapped (`xs` apart both ways) with the hex field under
/// them. `hex_inputs` is the hex field built twice, one per layout.
fn color_picker_layout<'a, Message: Clone + 'a>(
    current: &str,
    presets: &'a [String],
    on_change: Option<Arc<dyn Fn(String) -> Message + 'a>>,
    hex_inputs: [Element<'a, Message>; 2],
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let swatches = || {
        presets
            .iter()
            .map(|preset| {
                let on_press = on_change
                    .as_ref()
                    .map(|on_change| on_change(preset.clone()));
                color_swatch(
                    preset,
                    current.eq_ignore_ascii_case(preset),
                    on_press,
                    theme,
                )
            })
            .collect::<Vec<_>>()
    };
    let spacing = theme.spacing().xs;
    let [inline_hex, stacked_hex] = hex_inputs;

    let inline = row![
        row(swatches())
            .spacing(spacing)
            .align_y(iced::Alignment::Center),
        container(inline_hex).width(120),
    ]
    .spacing(theme.spacing().md)
    .align_y(iced::Alignment::Center);
    let stacked = column![
        row(swatches())
            .spacing(spacing)
            .align_y(iced::Alignment::Center)
            .wrap()
            .vertical_spacing(spacing),
        container(stacked_hex).width(120),
    ]
    .spacing(spacing);

    super::first_fit(vec![inline.into(), stacked.into()])
}

/// Localizable copy for [`editable_list`]. `Default` reproduces today's
/// English "Add item" exactly, so `editable_list` (which delegates to
/// [`editable_list_with_labels`]) keeps its English output with zero
/// call-site changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditableListLabels {
    /// Label on the trailing "add a row" button.
    pub add_item: String,
}

impl EditableListLabels {
    pub fn new(add_item: impl Into<String>) -> Self {
        Self {
            add_item: add_item.into(),
        }
    }
}

impl Default for EditableListLabels {
    fn default() -> Self {
        Self::new("Add item")
    }
}

/// Editable list of string items with add/remove controls, in today's
/// English — equivalent to `editable_list_with_labels(items,
/// on_item_changed, on_item_added, on_item_removed,
/// &EditableListLabels::default(), theme)`. Kept as its own function so
/// every existing call site keeps compiling unchanged; see
/// [`editable_list_with_labels`] for the localizable form.
pub fn editable_list<'a, Message: Clone + 'a>(
    items: &[String],
    on_item_changed: Arc<dyn Fn(usize, String) -> Message + 'a>,
    on_item_added: Message,
    on_item_removed: Arc<dyn Fn(usize) -> Message + 'a>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    editable_list_with_labels(
        items,
        on_item_changed,
        on_item_added,
        on_item_removed,
        &EditableListLabels::default(),
        theme,
    )
}

/// Editable list of string items with add/remove controls.
/// Each item is a text field with a remove button. An add button appears at the bottom.
/// `labels` is read once to build the button — its string is cloned into
/// the returned element, so `labels` itself doesn't need to outlive it.
pub fn editable_list_with_labels<'a, Message: Clone + 'a>(
    items: &[String],
    on_item_changed: Arc<dyn Fn(usize, String) -> Message + 'a>,
    on_item_added: Message,
    on_item_removed: Arc<dyn Fn(usize) -> Message + 'a>,
    labels: &EditableListLabels,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    editable_list_with_status(
        items,
        &[],
        on_item_changed,
        on_item_added,
        on_item_removed,
        labels,
        theme,
    )
}

/// What [`editable_list_with_status`] says about one row. The texts are
/// the caller's, already translated.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ListItemStatus {
    #[default]
    Normal,
    /// Kept, but worth a word: a caption with a warning icon under the row.
    Warning(String),
    /// Refused: the field in its error style, and a caption with an error
    /// icon under the row.
    Error(String),
}

/// [`editable_list_with_labels`] with a status per row: `status[i]` is
/// row `i`'s, and a row past the end of `status` is
/// [`ListItemStatus::Normal`]. A normal row is exactly the row
/// `editable_list_with_labels` draws; a warning or an error adds its
/// caption under the row, lined up with the field's text.
pub fn editable_list_with_status<'a, Message: Clone + 'a>(
    items: &[String],
    status: &[ListItemStatus],
    on_item_changed: Arc<dyn Fn(usize, String) -> Message + 'a>,
    on_item_added: Message,
    on_item_removed: Arc<dyn Fn(usize) -> Message + 'a>,
    labels: &EditableListLabels,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let mut list_col = column![].spacing(theme.spacing().xs);

    for (i, item) in items.iter().enumerate() {
        let on_changed = on_item_changed.clone();
        let on_change = move |s: String| on_changed(i, s);
        let item_status = status.get(i).unwrap_or(&ListItemStatus::Normal);

        let input = match item_status {
            ListItemStatus::Error(_) => {
                primitives::text_field_validated("", item, on_change, None, true, theme)
            }
            ListItemStatus::Normal | ListItemStatus::Warning(_) => {
                primitives::text_field("", item, on_change, theme)
            }
        };
        let remove_btn = primitives::icon_button(IconName::X, on_item_removed(i), theme);

        let item_row = row![container(input).width(Length::Fill), remove_btn,]
            .spacing(theme.spacing().xs)
            .align_y(iced::Alignment::Center);

        list_col = match item_status_caption(item_status, theme) {
            Some(caption) => list_col.push(column![item_row, caption].spacing(theme.spacing().xxs)),
            None => list_col.push(item_row),
        };
    }

    // Add button
    let add_btn = primitives::button_with_icon(
        IconName::Plus,
        labels.add_item.clone(),
        ButtonVariant::Ghost,
        on_item_added,
        theme,
    );

    list_col = list_col.push(add_btn);

    list_col.into()
}

/// A warning's or an error's caption: its icon in the token colour, its
/// text in `text_secondary` (legible on every surface, as an alert's),
/// indented by the field's inner padding so it lines up with the text.
fn item_status_caption<'a, Message: 'a>(
    status: &ListItemStatus,
    theme: &HyprnuxTheme,
) -> Option<Element<'a, Message>> {
    let (icon, color, message) = match status {
        ListItemStatus::Normal => return None,
        ListItemStatus::Warning(message) => (IconName::Warning, theme.colors().warning, message),
        ListItemStatus::Error(message) => (IconName::WarningCircle, theme.colors().danger, message),
    };
    let caption = row![
        icon_text(icon, theme.sizing().icon_small).style(theme.text_style(color)),
        primitives::caption_secondary(message, theme),
    ]
    .spacing(theme.spacing().xxs)
    .align_y(iced::Alignment::Center);
    Some(container(caption).padding([0.0, theme.spacing().xs]).into())
}

/// A visually disabled [`editable_list_with_labels`]: the same column, each
/// row a [`primitives::text_field_disabled`] with a disabled remove
/// ([`primitives::icon_button_disabled`]) and the add row a disabled
/// [`primitives::button_with_icon_disabled`]. Nothing is a Tab stop.
pub fn editable_list_disabled<'a, Message: Clone + 'a>(
    items: &[String],
    labels: &EditableListLabels,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let mut list_col = column![].spacing(theme.spacing().xs);

    for item in items {
        let input = primitives::text_field_disabled("", item, theme);
        let remove_btn = primitives::icon_button_disabled(IconName::X, theme);

        list_col = list_col.push(
            row![container(input).width(Length::Fill), remove_btn,]
                .spacing(theme.spacing().xs)
                .align_y(iced::Alignment::Center),
        );
    }

    list_col
        .push(primitives::button_with_icon_disabled(
            IconName::Plus,
            labels.add_item.clone(),
            ButtonVariant::Ghost,
            theme,
        ))
        .into()
}

/// Returns black or white depending on which has better contrast.
fn contrast_color(bg: Color) -> Color {
    let luminance = 0.299 * bg.r + 0.587 * bg.g + 0.114 * bg.b;
    if luminance > 0.5 {
        Color::BLACK
    } else {
        Color::WHITE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::internal::test_support::{key, Harness};
    use iced::keyboard::key::Named;

    type Msg = String;

    /// A swatch is a Tab stop, and Enter on it picks its color; a
    /// disabled one is no stop at all.
    #[test]
    fn a_swatch_is_picked_from_the_keyboard() {
        let theme = HyprnuxTheme::new(true);
        let mut swatch = Harness::new(color_swatch(
            "#E5484D",
            false,
            Some("#E5484D".to_string()),
            &theme,
        ));
        assert_eq!(swatch.stops(), 1);
        swatch.operate(&mut crate::components::focus::FocusIndex::new(0));
        assert_eq!(swatch.press(key(Named::Enter)), ["#E5484D"]);

        let mut disabled = Harness::<Msg>::new(color_swatch("#E5484D", false, None, &theme));
        assert_eq!(disabled.stops(), 0);
    }

    /// The disabled forms build with a `Message` that is not `Clone`-driven
    /// by any callback, and (for the color picker) with an active preset.
    #[test]
    fn disabled_forms_build() {
        let theme = HyprnuxTheme::new(true);
        let presets = vec!["#4D8FEB".to_string(), "#E5484D".to_string()];
        let _: Element<'_, ()> = color_picker_disabled("#4d8feb", &presets, &theme);
        let _: Element<'_, ()> = color_picker_disabled("", &presets, &theme);
        let items = vec!["a".to_string(), "b".to_string()];
        let _: Element<'_, ()> =
            editable_list_disabled(&items, &EditableListLabels::default(), &theme);
    }

    /// The size `element` takes in 600 px of width.
    fn size_of(mut element: Element<'static, Msg>) -> iced::Size {
        let mut tree = iced::advanced::widget::Tree::new(&element);
        let limits = iced::advanced::layout::Limits::new(
            iced::Size::ZERO,
            iced::Size::new(600.0, f32::INFINITY),
        );
        element
            .as_widget_mut()
            .layout(
                &mut tree,
                &crate::internal::test_support::renderer(),
                &limits,
            )
            .size()
    }

    fn items() -> Vec<String> {
        ["firefox", "kitty", ".*"].map(String::from).to_vec()
    }

    fn list(items: &[String], status: &[ListItemStatus]) -> Element<'static, Msg> {
        editable_list_with_status(
            items,
            status,
            Arc::new(|i, s| format!("{i}:{s}")),
            "add".to_string(),
            Arc::new(|i| format!("remove {i}")),
            &EditableListLabels::default(),
            &HyprnuxTheme::new(true),
        )
    }

    fn warning() -> ListItemStatus {
        ListItemStatus::Warning("Too broad".to_string())
    }

    fn error() -> ListItemStatus {
        ListItemStatus::Error("Refused".to_string())
    }

    /// A list without status, or with only normal rows, is the list
    /// `editable_list_with_labels` draws.
    #[test]
    fn a_list_without_status_is_the_plain_list() {
        let theme = HyprnuxTheme::new(true);
        let items = items();
        let plain = size_of(editable_list_with_labels(
            &items,
            Arc::new(|i, s| format!("{i}:{s}")),
            "add".to_string(),
            Arc::new(|i| format!("remove {i}")),
            &EditableListLabels::default(),
            &theme,
        ));
        assert_eq!(size_of(list(&items, &[])), plain);
        assert_eq!(
            size_of(list(&items, &vec![ListItemStatus::Normal; 3])),
            plain
        );
    }

    /// The caption of a warning or an error sits under its row, so the
    /// list is taller by it, the same for both.
    #[test]
    fn a_warning_and_an_error_add_a_caption_under_the_row() {
        let items = items();
        let plain = size_of(list(&items, &[]));
        let warned = size_of(list(&items, &[ListItemStatus::Normal, warning()]));
        let refused = size_of(list(&items, &[ListItemStatus::Normal, error()]));
        assert!(warned.height > plain.height, "{warned:?} {plain:?}");
        assert!(refused.height > plain.height, "{refused:?} {plain:?}");
        assert_eq!(warned, refused);
        assert_eq!(warned.width, plain.width);
    }

    /// The caption shows the caller's text; a normal row shows none.
    #[test]
    fn the_caption_shows_its_text() {
        let items = items();
        let show = |status: &[ListItemStatus], text: &str| {
            let mut ui = iced_test::Simulator::with_size(
                iced::Settings::default(),
                iced::Size::new(600.0, 400.0),
                list(&items, status),
            );
            ui.find(text).is_ok()
        };
        assert!(show(&[ListItemStatus::Normal, warning()], "Too broad"));
        assert!(show(&[ListItemStatus::Normal, error()], "Refused"));
        assert!(!show(&[], "Too broad"));
        assert!(!show(&[ListItemStatus::Normal, warning()], "Refused"));
    }

    /// A `status` shorter than the items leaves the rest normal; a longer
    /// one is ignored past the last item.
    #[test]
    fn status_is_by_index_and_the_rest_is_normal() {
        let items = items();
        let first = size_of(list(&items, &[warning()]));
        let first_padded = size_of(list(
            &items,
            &[warning(), ListItemStatus::Normal, ListItemStatus::Normal],
        ));
        assert_eq!(first, first_padded);
        assert!(first.height > size_of(list(&items, &[])).height);

        let longer = [
            ListItemStatus::Normal,
            ListItemStatus::Normal,
            ListItemStatus::Normal,
            error(),
            error(),
        ];
        assert_eq!(size_of(list(&items, &longer)), size_of(list(&items, &[])));

        let two = [warning(), error()];
        assert!(size_of(list(&items, &two)).height > first.height);
    }
}
