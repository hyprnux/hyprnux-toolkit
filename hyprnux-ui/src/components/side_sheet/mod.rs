//! `side_sheet` — a modal panel that slides in from the right edge over the
//! main content (a settings sub-page opens as a sliding sheet over its page
//! instead of a side-by-side master-detail).
//!
//! ```ignore
//! components::side_sheet(
//!     page,                 // `base`: always rendered, inert while the sheet is open
//!     self.sheet_open,      // controlled: the caller owns the flag
//!     sheet_content,        // the caller's whole sheet (header, scrolling body, footer)
//!     Message::CloseSheet,  // Escape / backdrop click
//!     SideSheetOptions { scrim: true, ..Default::default() },
//!     theme,
//! )
//! ```
//!
//! Callers always build [`SideSheetOptions`] with `..Default::default()` so a
//! new option never breaks a call site.
//!
//! **Placement:** wrap the whole content area (a page frame: header plus its
//! scrollable, right of the sidebar), never a page's inner column inside its
//! scrollable. The sheet needs a bounded height; an unbounded axis falls
//! back to the base's own size (a panel as tall as the scrolled content,
//! which scrolls away with it).
//!
//! **Escape with a focused control:** a focused `Focusable` inside the sheet
//! captures the first Escape to drop its own focus ring (the crate-wide
//! rule, see `components::focus`); the next Escape reaches this widget and
//! publishes `on_close`.
//!
//! # What the component owns, and what the caller owns
//!
//! The component provides the *surface* (fill, radius, diffused shadow), the
//! optional scrim, the slide animation, the input routing and the focus
//! trap. The **caller builds the sheet's content**: its header (title,
//! subtitle, a × button publishing the same message as `on_close`), its
//! scrollable body and its sticky footer. The panel adds no padding of its
//! own; the caller pads its content. The sheet never closes itself: `open`
//! is a controlled prop and Escape / a backdrop click only *publish*
//! `on_close`.
//!
//! # One widget, a constant tree shape
//!
//! [`SideSheetWidget`] owns exactly two children, always in this order and
//! always present, open or closed, whatever the [`SheetStyle`]: `base`
//! (child 0) and the panel (child 1).
//! The tree shape never changes between open and closed, so the base keeps
//! its scroll offset and focus state across an open/close cycle (swapping
//! the tree shape would reset the page's scroll).
//!
//! # Animation (self-driven)
//!
//! Progress `p` in `0.0..=1.0` lives in the widget's tree state, with the
//! last seen `open` flag and the animation start `Instant`. It advances on
//! `Event::Window(RedrawRequested(now))` and requests the next frame while
//! unfinished, so the app needs no subscription. Opening takes 220 ms
//! (ease-out cubic), closing 180 ms (ease-in cubic). When `open` flips the
//! animation restarts from the *current* `p`, so a quick reopen never
//! jumps. Only an `open` flip touches it: rebuilding the sheet with other
//! content while open never restarts it. `theme.reduce_motion()` makes `p`
//! jump straight to 0/1. [`SheetStyle`]s other than Flush open in 280 ms
//! (ease-out quint) and close in 200 ms (`timing`). `on_closed` is
//! published once when `p` reaches 0.
//!
//! **First frame rule:** the state is created from the first `open` it sees,
//! so a sheet whose very first frame has `open == true` starts at `p == 1`
//! (no slide-in at startup); `--open-side-sheet` in the showcase relies on it.
//!
//! # Input routing
//!
//! * closed (`p == 0` and `!open`): every event goes to the base only.
//! * open or animating: the base gets no mouse / touch / keyboard event
//!   (and a cursor-less draw so its hover styling clears); `Window` events
//!   still reach both children so the base keeps resizing/animating.
//! * animating (`0 < p < 1`): the panel gets no input either.
//! * fully open: input goes to the panel. What it leaves uncaptured is
//!   handled here: a left press / touch outside the panel publishes
//!   `on_close` (captured), Escape publishes `on_close` (captured), and
//!   Tab / Shift+Tab is captured and moves focus among the panel's own
//!   focusable widgets only, wrapping around.
//!
//! # Focus trap
//!
//! The app-level `focus::navigation()` only acts on a Tab press that reached
//! the app *uncaptured*; this widget captures Tab, so the app never sees it.
//! It runs `focusable::focus_next()` / `focus_previous()` directly on the
//! panel subtree from `update` (`self.panel.operate(..)`), following
//! `Operation::finish()` -> `Outcome::Chain` until done (the runtime does
//! the same for a `Task`; here there is no runtime in between). iced's
//! operation unfocuses at the end of the list instead of wrapping, so a
//! `focusable::count()` pass follows and, if nothing is focused, the
//! operation runs once more to land on the first (or last) widget.
//! `operate` on the whole widget targets the panel only while open, so a
//! `focus_next` `Task` can never land in the hidden base either.
//!
//! # Materials
//!
//! [`SheetMaterial::Opaque`] (default): `surface_style(Thick, Flat)` fill
//! (Flush), the elevated fill (Inspector).
//! [`SheetMaterial::Glass`]: `primitives::app_glass_panel` with the `Dialog`
//! role, for Flush and Inspector (Drawer stays opaque). **An opt-in
//! experiment**: glass on top of the glass window may look bad (the sheet
//! blurs the page it slides over, itself often glass). The glass corner
//! radius is uniform (the shader takes one radius);
//! only the opaque panel is square on its right edge.
//!
//! # Known limitation
//!
//! Focus is not returned to the control that opened the sheet when it
//! closes.

use iced::widget::{column, container, text};
use iced::{Alignment, Background, Border, Element, Length, Theme};

use crate::components::focus::focusable;
use crate::icons::{icon_text, IconName};
use crate::theme::{scale_alpha, HyprnuxTheme};
use crate::tokens::side_sheet as side_sheet_tokens;

mod layout;
mod motion;
mod panel;
#[cfg(test)]
mod tests;
mod widget;

use panel::{elevated_fill, floating_panel, flush_panel, left_radius};
pub use widget::SideSheetWidget;

/// Drawer: leading-corner radius (Material 3 large sheet).
const DRAWER_RADIUS: f32 = 28.0;

/// The header's circular close button.
const CLOSE_BUTTON_SIZE: f32 = 28.0;

/// How wide the sheet is: `clamp(area_width * fraction, min, max)`, never
/// more than the area itself. Default `{ 0.42, 440.0, 720.0 }`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SheetWidth {
    pub fraction: f32,
    pub min: f32,
    pub max: f32,
}

impl Default for SheetWidth {
    fn default() -> Self {
        Self {
            fraction: 0.42,
            min: 440.0,
            max: 720.0,
        }
    }
}

/// The sheet's fill. See the module doc's "Materials" section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SheetMaterial {
    /// `surface_style(Thick, Flat)`: the shipped look.
    #[default]
    Opaque,
    /// `app_glass_panel` (`Dialog` role): an A/B experiment.
    Glass,
}

/// The sheet's overall look (geometry, depth cues, backdrop and motion).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SheetStyle {
    /// The shipped look: glued to the right edge, full height, no scrim
    /// unless `options.scrim`.
    #[default]
    Flush,
    /// macOS-like: a floating card inset from the top, right and bottom
    /// edges, rounded all round, hairline edge, two stacked shadows.
    Inspector,
    /// Material-3-like: attached to the edge, large leading radius, always
    /// a dim scrim (`options.scrim` is ignored), deep shadow.
    Drawer,
}

impl SheetStyle {
    /// A floating card (inset from the area's edges, rounded all round).
    fn floating(self) -> bool {
        matches!(self, Self::Inspector)
    }
}

/// Options for [`side_sheet`]. Build with `..Default::default()`.
pub struct SideSheetOptions<'a, Message> {
    /// Width rule for the sheet, see [`SheetWidth`].
    pub width: SheetWidth,
    /// Area width under which the sheet takes the whole area width
    /// (a phone-like layout). `None` disables it. Default `Some(800.0)`.
    pub full_width_below: Option<f32>,
    /// A light dimming layer over the base while open. Default `false`
    /// (shadow only).
    pub scrim: bool,
    /// The panel's fill, see [`SheetMaterial`].
    pub material: SheetMaterial,
    /// The overall look, see [`SheetStyle`]. Default [`SheetStyle::Flush`].
    pub style: SheetStyle,
    /// Published once when the slide-out animation has finished (or at
    /// once under reduced motion).
    pub on_closed: Option<Message>,
    /// Each opening puts the keyboard focus in the sheet's first text
    /// field (a sheet that asks for a name, say), so typing goes straight
    /// in without a click; a focus the sheet already has when it opens (an
    /// app's own `focus` task) is left alone, and closing it clears the
    /// focus inside. Default `false`: the focus stays where it was.
    pub focus_first_field: bool,
    #[doc(hidden)]
    pub _lifetime: std::marker::PhantomData<&'a ()>,
}

impl<Message> Default for SideSheetOptions<'_, Message> {
    fn default() -> Self {
        Self {
            width: SheetWidth::default(),
            full_width_below: Some(800.0),
            scrim: false,
            material: SheetMaterial::default(),
            style: SheetStyle::default(),
            on_closed: None,
            focus_first_field: false,
            _lifetime: std::marker::PhantomData,
        }
    }
}

/// See the module doc. `base` is the page underneath (always rendered),
/// `open` the controlled flag, `sheet` the caller's whole sheet content
/// (header, scrolling body, footer), `on_close` what Escape and a backdrop
/// click publish.
pub fn side_sheet<'a, Message: Clone + 'a>(
    base: impl Into<Element<'a, Message>>,
    open: bool,
    sheet: impl Into<Element<'a, Message>>,
    on_close: Message,
    options: SideSheetOptions<'a, Message>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let sheet = sheet.into();
    let style = options.style;
    let dark = theme.is_dark();

    let panel: Element<'a, Message> = match style {
        SheetStyle::Flush => flush_panel(sheet, options.material, theme),
        SheetStyle::Inspector => floating_panel(sheet, options.material, theme),
        SheetStyle::Drawer => {
            let fill = elevated_fill(theme);
            let shadow = side_sheet_tokens::drawer_shadow(dark);
            container(sheet)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_t: &Theme| container::Style {
                    background: Some(Background::Color(fill)),
                    border: Border {
                        radius: left_radius(DRAWER_RADIUS),
                        ..Border::default()
                    },
                    shadow,
                    ..Default::default()
                })
                .into()
        }
    };

    Element::new(SideSheetWidget {
        base: base.into(),
        panel,
        open,
        on_close,
        on_closed: options.on_closed,
        width: options.width,
        full_width_below: options.full_width_below,
        scrim: options.scrim,
        style,
        margin: if style.floating() {
            theme.spacing().md
        } else {
            0.0
        },
        focus_margin: theme.spacing().sm,
        focus_first_field: options.focus_first_field,
        reduce_motion: theme.reduce_motion(),
    })
}

/// The refined header every [`SheetStyle`] shares: a semibold title, an
/// optional quiet subtitle (a breadcrumb, say) and a trailing circular soft
/// close button publishing `on_close`. Put it at the top of the `sheet`; it
/// pads itself `[lg, lg, md, lg]` (top, right, bottom, left).
pub fn side_sheet_header<'a, Message: Clone + 'a>(
    title: &str,
    subtitle: Option<&str>,
    on_close: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let sp = theme.spacing();
    let colors = theme.colors();

    let mut titles = column![text(title.to_string())
        .font(theme.text_at_weight(theme.typography().weights.semibold))
        .size(theme.typography().heading_small)
        .style(theme.text_style(colors.text_primary))]
    .spacing(sp.xxs)
    .width(Length::Fill);
    if let Some(subtitle) = subtitle {
        titles = titles.push(
            text(subtitle.to_string())
                .font(theme.fonts().small)
                .size(theme.typography().caption)
                .style(theme.text_style(colors.text_secondary)),
        );
    }

    let (idle, hover, pressed) = (
        scale_alpha(colors.hover_overlay, 0.7),
        colors.hover_overlay,
        colors.pressed_overlay,
    );
    let close = iced::widget::button(
        container(
            icon_text(IconName::X, theme.sizing().icon_small)
                .style(theme.text_style(colors.text_secondary)),
        )
        .center(Length::Fill),
    )
    .width(CLOSE_BUTTON_SIZE)
    .height(CLOSE_BUTTON_SIZE)
    .padding(0)
    .on_press(on_close.clone())
    .style(move |_t: &Theme, status| {
        use iced::widget::button::Status;
        let fill = match status {
            Status::Active | Status::Disabled => idle,
            Status::Hovered => hover,
            Status::Pressed => pressed,
        };
        iced::widget::button::Style {
            background: Some(Background::Color(fill)),
            border: Border {
                radius: (CLOSE_BUTTON_SIZE / 2.0).into(),
                ..Border::default()
            },
            ..Default::default()
        }
    });

    iced::widget::row![
        titles,
        focusable(close, Some(on_close), CLOSE_BUTTON_SIZE / 2.0, theme)
    ]
    .align_y(Alignment::Center)
    .spacing(sp.sm)
    .padding(iced::Padding {
        top: sp.lg,
        right: sp.lg,
        bottom: sp.md,
        left: sp.lg,
    })
    .into()
}
