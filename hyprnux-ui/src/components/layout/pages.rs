//! Pages: the page frames (wide, with actions, draggable, with an id), the sub-
//! page header, the header bar and the toolbar.

use iced::widget::column;

use super::*;

/// Shared header + scroll frame for every scrolling page form. `title` is the
/// header's leading element: the plain [`page_title`], or that title wrapped
/// in a drag region. `sizing.gutter` (24px) is applied exactly once,
/// as the scrollable content's own padding, so the scrollbar itself renders
/// at the true column edge rather than inset by the gutter. `wide` selects
/// between a `reading_width`-clamped, left-aligned column (`Reading`,
/// forms/settings/dialogs) and the full column width (`Wide`,
/// dashboards/grids/tables).
fn page_frame<'a, Message: 'a>(
    title: Element<'a, Message>,
    actions: Option<Element<'a, Message>>,
    content: Element<'a, Message>,
    wide: bool,
    id: Option<iced::widget::Id>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let mut header = row![container(title).width(Length::Fill)]
        .align_y(iced::Alignment::Center)
        .spacing(theme.spacing().md);
    if let Some(actions) = actions {
        header = header.push(actions);
    }

    let body = column![header, content].spacing(theme.spacing().lg);

    // Reading: clamped + left-aligned (default column alignment is Start),
    // never centered — a long line length hurts scanability more than an
    // off-center block would help it.
    let inner: Element<'a, Message> = if wide {
        body.into()
    } else {
        container(body)
            .width(Length::Fill)
            .max_width(theme.sizing().reading_width)
            .into()
    };

    let padded = container(inner)
        .width(Length::Fill)
        .padding(theme.sizing().gutter);

    match id {
        Some(id) => crate::components::scrollbar::themed_scrollable_with_id(padded, id, theme),
        None => crate::components::scrollbar::themed_scrollable(padded, theme),
    }
}

/// A page's title: plain text, not the canvas-engraved `heading()` — page
/// titles are the one call site the elevation model moves off the engraved
/// treatment (a page title sits on the flat content plane, where an
/// engraving reads as a recess).
fn page_title<'a>(title: &str, theme: &HyprnuxTheme) -> iced::widget::Text<'a> {
    text(title.to_string())
        .font(theme.text_at_weight(theme.typography().weights.semibold))
        .size(theme.typography().heading_large)
        .style(theme.text_style(theme.colors().text_primary))
}

/// A page whose body fills the column below its title instead of
/// scrolling — for content that places itself in the whole space (an
/// empty state centered in the page, a canvas, a list that scrolls on its
/// own). Same title, gutter and full column width as a wide [`page_with`]
/// page.
pub fn page_fill<'a, Message: 'a>(
    title: &str,
    content: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let header = container(page_title(title, theme)).width(Length::Fill);
    page_fill_frame(header.into(), content.into(), theme)
}

/// [`page_fill`] with `actions` at the header's end and the title area as
/// the window's drag surface, like [`page_with`] with `on_drag`.
pub fn page_fill_with_actions_draggable<'a, Message: Clone + 'a>(
    title: &str,
    actions: impl Into<Element<'a, Message>>,
    content: impl Into<Element<'a, Message>>,
    on_drag: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let title_drag =
        crate::components::window_chrome::drag_region(page_title(title, theme), on_drag, theme);
    let header = row![container(title_drag).width(Length::Fill), actions.into()]
        .align_y(iced::Alignment::Center)
        .spacing(theme.spacing().md);
    page_fill_frame(header.into(), content.into(), theme)
}

fn page_fill_frame<'a, Message: 'a>(
    header: Element<'a, Message>,
    content: Element<'a, Message>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let body = column![
        header,
        container(content).width(Length::Fill).height(Length::Fill)
    ]
    .spacing(theme.spacing().lg)
    .height(Length::Fill);
    container(body)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(theme.sizing().gutter)
        .into()
}

/// Standard page layout: heading + scrollable content body, clamped to
/// `sizing.reading_width` and left-aligned. [`page_with`] adds the full
/// column width (for dashboards/grids/tables), title-row actions, a
/// draggable title area and a scrollable id.
pub fn page<'a, Message: 'a>(
    title: &str,
    content: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    page_frame(
        page_title(title, theme).into(),
        None,
        content.into(),
        false,
        None,
        theme,
    )
}

/// What a [`page_with`] page carries beyond its title and content. Every
/// field is off by default, so a caller names only what it uses:
/// `PageOptions { wide: true, ..PageOptions::default() }`.
pub struct PageOptions<'a, Message> {
    /// The full column width instead of the `sizing.reading_width` clamp —
    /// for dashboards, grids and tables where density matters more than
    /// line length.
    pub wide: bool,
    /// Controls at the end of the title row.
    pub actions: Option<Element<'a, Message>>,
    /// `Some`: the title area (the leading side, up to `actions`) is the
    /// window's drag surface and sends this message when pressed — see
    /// [`crate::components::window_chrome::drag_region`]. For a content
    /// column that carries the window-controls cluster as `actions` and has
    /// no other drag surface (`ShellComposition`'s "no separate title strip"
    /// rule).
    pub on_drag: Option<Message>,
    /// The page scrollable's id, for a caller that scrolls a control below
    /// the fold into view later (e.g. a validation error further down a
    /// settings form) — see
    /// [`crate::components::scrollbar::themed_scrollable_with_id`].
    pub id: Option<iced::widget::Id>,
}

impl<Message> Default for PageOptions<'_, Message> {
    fn default() -> Self {
        Self {
            wide: false,
            actions: None,
            on_drag: None,
            id: None,
        }
    }
}

/// [`page`] with [`PageOptions`]: wide, title-row actions, a draggable title
/// area and an explicit scrollable id, in any combination.
pub fn page_with<'a, Message: Clone + 'a>(
    title: &str,
    content: impl Into<Element<'a, Message>>,
    options: PageOptions<'a, Message>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let PageOptions {
        wide,
        actions,
        on_drag,
        id,
    } = options;
    let heading = page_title(title, theme);
    let title = match on_drag {
        Some(on_drag) => crate::components::window_chrome::drag_region(heading, on_drag, theme),
        None => heading.into(),
    };
    page_frame(title, actions, content.into(), wide, id, theme)
}

/// Visual layout of [`sub_page_header`]. `Stacked` (the default): a small
/// back row above a large title
/// line — macOS/GNOME System Settings' own drill-in convention. `Inline`:
/// back control and title share one row ("‹ Wi-Fi   Home-5G").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SubPageHeaderStyle {
    Inline,
    #[default]
    Stacked,
}

/// Drill-in sub-page header: a back control (`CaretLeft` + `back_label`,
/// `accent`-colored, ghost button) and the sub-page's own `title`.
///
/// This is **content**, not window chrome — a caller places it as the
/// first child of its page's own body (e.g. the `content` passed to
/// `page`/`page_with`), well below whatever the shell's
/// window-controls cluster occupies in that page's header. Nothing here
/// reads chrome state or reserves space for it, so it coexists with every
/// `ChromeStyle`/`ShellComposition` combination without special-casing —
/// the two elements simply never share the same row.
pub fn sub_page_header<'a, Message: Clone + 'a>(
    back_label: impl Into<String>,
    title: impl Into<String>,
    on_back: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    sub_page_header_styled(
        back_label,
        title,
        on_back,
        SubPageHeaderStyle::default(),
        theme,
    )
}

/// [`sub_page_header`] with an explicit [`SubPageHeaderStyle`].
pub fn sub_page_header_styled<'a, Message: Clone + 'a>(
    back_label: impl Into<String>,
    title: impl Into<String>,
    on_back: Message,
    style: SubPageHeaderStyle,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let back_label = back_label.into();
    let title = title.into();
    // A text label: the accent as text (4.5:1), its caret alike.
    let accent = theme.accent_text();

    let back_row = button(
        row![
            icon_text(IconName::CaretLeft, theme.sizing().icon_small)
                .style(theme.text_style(accent)),
            text(back_label)
                .font(theme.fonts().text)
                .size(theme.typography().body)
                .style(theme.text_style(accent)),
        ]
        .spacing(theme.spacing().xxs)
        .align_y(iced::Alignment::Center),
    )
    .padding([theme.spacing().xxs, 0.0])
    .style(theme.button_style(ButtonVariant::Ghost))
    .on_press(on_back);

    match style {
        SubPageHeaderStyle::Inline => row![
            back_row,
            text(title)
                .font(theme.text_at_weight(theme.typography().weights.semibold))
                .size(theme.typography().heading_small)
                .style(theme.text_style(theme.colors().text_primary)),
        ]
        .spacing(theme.spacing().sm)
        .align_y(iced::Alignment::Center)
        .into(),
        SubPageHeaderStyle::Stacked => column![
            back_row,
            text(title)
                .font(theme.text_at_weight(theme.typography().weights.semibold))
                .size(theme.typography().heading_large)
                .style(theme.text_style(theme.colors().text_primary)),
        ]
        .spacing(theme.spacing().xs)
        .into(),
    }
}

/// Top bar with optional avatar, title, center content, and right actions.
/// `Regular` + `Flat` — a card-like bar in the content plane, distinct from
/// the `Thin` window-chrome title strip in `window_chrome.rs`.
pub fn header_bar<'a, Message: 'a>(
    avatar: Option<Element<'a, Message>>,
    title: &str,
    center_content: Option<Element<'a, Message>>,
    right_actions: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let style = theme.surface_style(SurfaceLevel::Regular, Elevation::Flat);

    let mut left = row![]
        .spacing(theme.spacing().sm)
        .align_y(iced::Alignment::Center);
    if let Some(av) = avatar {
        left = left.push(av);
    }
    left = left.push(
        text(title.to_string())
            .font(theme.fonts().text)
            .size(theme.typography().heading_small)
            .style(theme.text_style(theme.colors().text_primary)),
    );

    let mut bar = row![container(left).width(Length::Shrink)]
        .spacing(theme.spacing().md)
        .align_y(iced::Alignment::Center);

    if let Some(center) = center_content {
        bar = bar.push(container(center).width(Length::Fill).center_x(Length::Fill));
    } else {
        bar = bar.push(iced::widget::Space::new().width(Length::Fill));
    }

    bar = bar.push(right_actions.into());

    container(bar)
        .padding([theme.spacing().xs, theme.spacing().md])
        .width(Length::Fill)
        .height(theme.sizing().title_bar_height)
        .align_y(iced::Alignment::Center)
        .style(style)
        .into()
}

/// Floating pill toolbar: `Raised` glass over content (`use raised()`) —
/// this is the only in-flow layout component that ever draws a shadow, per
/// the elevation model's "shadows are reserved for `Raised`/`Overlay`" rule.
pub fn toolbar<'a, Message: 'a>(
    items: Vec<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let mut toolbar_row = row![]
        .spacing(theme.spacing().xs)
        .align_y(iced::Alignment::Center);
    for item in items {
        toolbar_row = toolbar_row.push(item);
    }

    raised(toolbar_row, theme.radii().pill, theme)
}
