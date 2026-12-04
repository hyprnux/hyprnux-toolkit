//! Dialogs: the panel, its footer actions, and confirmation dialogs.

use iced::widget::column;

use super::*;

/// Just the glass panel `dialog` floats — no full-screen layer, no
/// centering wrapper. It exists so [`modal_overlay`] can use the exact same
/// panel styling for its own centering and veil layer, which it builds
/// itself: wrapping `dialog`'s own already `Length::Fill`-sized
/// return value in `modal_overlay`'s `opaque(..)` click-blocker would
/// capture clicks across the *entire* screen instead of just the panel's
/// own footprint, since `opaque` captures over whatever bounds its content
/// resolves to. `dialog(content, width, theme)` is this plus the
/// full-window centering wrapper.
///
/// Glass is the primary look: in `MaterialMode::Glass` the panel itself is
/// real backdrop-sampling glass — see [`dialog_panel_glass`] — not merely
/// a flat translucent `Thick` tint.
/// `MaterialMode::Opaque` (reduced transparency, no compositor blur) keeps
/// exactly the flat `surface_style` look below, unchanged.
pub fn dialog_panel<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    width: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    dialog_panel_with(content, width, DialogOptions::default(), theme)
}

/// Which glass [`dialog_panel_with`] draws the panel in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DialogMaterial {
    /// The `small` slot's look (`theme.glass(Role::Dialog)`), as [`dialog_panel`] draws it.
    #[default]
    Small,
    /// The fixed dialog material, [`HyprnuxTheme::dialog_glass`]: the small look with optics
    /// sized for a panel and a marked frost, overridden by appearance.json's `glass.dialog`.
    /// Keeps the backdrop's alpha, and always draws through the in-app shader.
    Named,
}

/// How [`dialog_panel_with`] draws the panel. [`Default`] is [`dialog_panel`]'s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DialogOptions {
    pub material: DialogMaterial,
    /// Draws the panel keeping the alpha of the frame under it
    /// ([`crate::GlassPreset::keep_backdrop_alpha`]). [`DialogMaterial::Named`] always keeps
    /// it; this forces it on [`DialogMaterial::Small`] too. It goes with a veil that keeps it
    /// as well ([`crate::components::ModalOptions`]): over a translucent window, a veil that
    /// doesn't paints the page opaque behind the panel.
    pub keep_backdrop_alpha: bool,
}

impl DialogOptions {
    /// The panel in the fixed dialog material, keeping the backdrop's alpha.
    pub fn named() -> Self {
        Self {
            material: DialogMaterial::Named,
            keep_backdrop_alpha: true,
        }
    }

    fn keeps_backdrop_alpha(self) -> bool {
        self.keep_backdrop_alpha || self.material == DialogMaterial::Named
    }
}

/// The glass the panel draws with `options`, at the `Thick` surface radius. Pure.
pub(super) fn panel_preset(options: DialogOptions, theme: &HyprnuxTheme) -> crate::GlassPreset {
    let preset = match options.material {
        DialogMaterial::Small => theme.glass(Role::Dialog),
        DialogMaterial::Named => theme.dialog_glass(),
    };
    preset
        .with_corner_radius(theme.radii_for(SurfaceLevel::Thick))
        .with_keep_backdrop_alpha(options.keeps_backdrop_alpha())
}

/// [`dialog_panel`] with its glass chosen by `options` ([`DialogOptions`]):
/// [`DialogMaterial::Small`] (the default, exactly [`dialog_panel`]) or
/// [`DialogMaterial::Named`]. `MaterialMode::Opaque` draws the same flat panel whatever the
/// options.
pub fn dialog_panel_with<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    width: f32,
    options: DialogOptions,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    if matches!(theme.material_mode(), MaterialMode::Glass(_)) {
        return dialog_panel_glass(content.into(), width, options, theme);
    }

    // Overlay: dialogs/sheets get the largest, softest, darkest shadow —
    // they float furthest above the slab.
    let panel_style = theme.surface_style(SurfaceLevel::Thick, Elevation::Overlay);

    container(content)
        .width(width)
        .padding(theme.spacing().lg)
        .style(panel_style)
        .into()
}

/// [`dialog_panel`]'s `MaterialMode::Glass` path — a real backdrop-sampling
/// glass panel (`theme.glass(Role::Dialog)`, the `small` slot's look —
/// see `crate::glass::looks`' module doc) under `content`, drawn through
/// [`BackdropGlassProgram`] directly — the same in-app shader
/// [`modal_overlay`]'s glass veil and `components::menu_button::
/// menu_panel_surface`'s menu panel both use — rather than
/// [`crate::primitives::glass_panel`]/[`crate::components::glass_item`]'s
/// compositor-upgrade path — not because compositor sampling wouldn't
/// correctly show the app's own content the dialog floats over (it would),
/// but because hyprglass's compositor items are still capsule-shaped with
/// one global material for every item, wrong for a dialog's own
/// rounded-rect radius and its own `Role::Dialog` material. See
/// [`modal_overlay`]'s doc for the identical reasoning (there: the scrim's
/// own aspect ratio defeats hyprglass's capsule-only per-item shape; here,
/// the same capsule-only limitation is wrong for a dialog's own
/// rounded-rect radius, and its own material doesn't match hyprglass's one
/// global preset either — exactly `components::menu_button::
/// menu_panel_surface`'s doc's reasoning for never letting a menu panel
/// take that path either).
///
/// A dialog's height is content-driven (title/message wrap to however many
/// lines they need) but `BackdropGlassProgram` needs concrete pixel
/// dimensions to sample/blur — solved generically by
/// [`crate::internal::sized_underlay::content_sized_underlay`]: `content`
/// (already padded/width-constrained below) lays out first and dictates
/// the panel's own size; the glass-plus-border `underlay` is then forced to
/// exactly that resolved size. See that function's doc for the mechanism.
///
/// Its glass is labelled `"dialog-panel"` (for logs): like every glass
/// surface, it keys its textures by its own widget instance.
///
/// The `Elevation::Overlay` drop shadow is still drawn — behind the glass —
/// by an outer, otherwise-styleless `container`: `container::draw_background`
/// (verified against `iced_widget-0.14.2/src/container.rs`) fills its
/// shadow quad whenever `style.shadow.color.a > 0.0`, regardless of
/// `background`, so a `None` fill there draws only the shadow, at the outer
/// container's own (shrink-wrapped-to-`panel`) bounds — the panel still
/// floats above the page exactly like the opaque path's `surface_style`
/// shadow did.
///
/// The in-app-shader branch (the non-`Compositor` `panel`) wraps itself in
/// `internal::subsurface::occluder`, so a `glass_item` sitting underneath
/// this dialog falls back to in-app glass while covered — see
/// `glass_item.rs`'s module doc, its occluder section. The `Compositor`
/// branch is untouched: it needs no such fix, since both it and
/// any `glass_item` underneath already share one compositor stacking order.
///
/// [`crate::components::glass_item`]: fn@crate::components::glass_item
fn dialog_panel_glass<'a, Message: 'a>(
    content: Element<'a, Message>,
    width: f32,
    options: DialogOptions,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let content: Element<'a, Message> = container(content)
        .width(width)
        .padding(theme.spacing().lg)
        .into();

    let radius = theme.radii_for(SurfaceLevel::Thick);
    let border_color = theme.colors().border_subtle;
    let preset = panel_preset(options, theme);

    // **Experimental** (`OverlayGlass`'s doc, `tokens::glass`): real
    // compositor glass. `content` is drawn *inside* the item: its subsurface
    // sits above the window's own surface, so anything left in the window
    // surface underneath would be blurred by the glass instead of drawn on
    // it. On its `Length::Shrink` height the item hugs `content` (see
    // `GlassItem::layout`). No border: the item's real shape is hyprglass's
    // capsule while the plugin doesn't honor `set_shape` (see
    // `compositor_glass_active`'s doc; the radius is hinted below). Without a
    // compositor host this falls through to the exact `InApp` construction
    // below.
    let panel: Element<'a, Message> = if options.material == DialogMaterial::Small
        && theme.overlay_glass() == OverlayGlass::Compositor
        && compositor_glass_active()
    {
        // Hints the `small` slot's dialog preset, plus this panel's own corner radius.
        let hints = ItemHints {
            preset: Some(hx_dialog_preset(theme.glass_looks())),
            shape: overlay_hint_shape(OverlayKind::Dialog, radius),
        };
        glass_item_with_hints(
            content,
            Length::Fixed(width),
            Length::Shrink,
            preset,
            "dialog-panel",
            hints,
        )
    } else {
        let glass: Element<'a, Message> =
            Shader::new(BackdropGlassProgram::new(preset, "dialog-panel"))
                .width(Length::Fill)
                .height(Length::Fill)
                .into();

        // Stacked on top of the shader rather than a `container` style
        // wrapping it, so the border survives the shader's own edge
        // antialiasing — the same technique `menu_button::
        // menu_panel_surface`/`action_bar::glass_bar` already use for
        // exactly the same reason.
        let border_overlay = container(Space::new().width(Length::Fill).height(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_theme: &Theme| container::Style {
                border: Border {
                    color: border_color,
                    width: 1.0,
                    radius: radius.into(),
                },
                ..Default::default()
            });

        let underlay: Element<'a, Message> = Stack::new()
            .push(glass)
            .push(border_overlay)
            .width(Length::Fill)
            .height(Length::Fill)
            .into();

        let panel = content_sized_underlay(content, underlay, Length::Fixed(width), Length::Shrink);

        // In-app path only — see `glass_item.rs`'s module doc, its
        // occluder section: marks this dialog panel's own bounds so a
        // `glass_item` sitting underneath it falls back to in-app glass
        // while covered, instead of its subsurface painting straight
        // through the panel.
        occluder(panel)
    };

    let shadow = theme.shadow(Elevation::Overlay);
    container(panel)
        .style(move |_theme: &Theme| container::Style {
            shadow,
            border: Border {
                radius: radius.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

/// Modal overlay with glass_thick panel, centered over the page as it is: no
/// scrim, so the page behind is neither greyed nor darkened.
pub fn dialog<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    width: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    container(dialog_panel(content, width, theme))
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
}

/// Which semantic weight [`dialog_actions`]' primary action carries —
/// `Primary` (accent fill) for a normal confirm, `Destructive` (`danger`
/// fill) for an irreversible action ("Forget Network", "Delete").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogActionKind {
    Primary,
    Destructive,
}

/// Visual layout of [`dialog_actions`]' button row. `RightAligned`
/// (macOS-style — buttons hug the trailing edge, primary outermost) is the
/// default; `FullWidth`
/// (GNOME/mobile-style — both buttons share the row's full width equally)
/// is the explicit alternative, selectable in the showcase via `--variant`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DialogActionsStyle {
    #[default]
    RightAligned,
    FullWidth,
}

/// One footer button — built directly on `action_frame` (rather than
/// composing `primitives::button`, which takes a borrowed `&'a str`) so an
/// owned, translated `label: String` works without fighting the borrow
/// checker, the same reasoning `primitives::button_with_icon`'s `label`
/// documents. It is as tall as every other button (`ButtonSize::Regular`),
/// whatever the secondary style, so the two footer buttons always line up.
/// `fill`: centers the label and stretches the button to `Length::Fill`,
/// for [`DialogActionsStyle::FullWidth`]. `on_press: None`
/// leaves the button with no handler at all, which iced treats as
/// `Status::Disabled` on its own (`button`/`button_disabled`'s existing
/// convention — a disabled button is just one with `on_press` omitted).
/// The label never wraps (`Wrapping::None`; see
/// `primitives::button_sized`'s doc for the failure this avoids: a button
/// squeezed narrower than its label, e.g. inside an `action_bar`
/// `FloatingCapsule` sized too tight for its content, breaking onto a
/// second line and growing past the bar's fixed height instead of just
/// overflowing on one line).
fn dialog_action_button<'a, Message: Clone + 'a>(
    label: String,
    text_color: Color,
    variant: ButtonVariant,
    on_press: Option<Message>,
    fill: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let label_text = text(label)
        .font(theme.fonts().text)
        .size(theme.typography().body)
        .style(theme.text_style(text_color))
        .wrapping(iced::widget::text::Wrapping::None);

    let activate = on_press.clone();
    let ring = action_ring_radius(variant, theme);
    let height = ButtonSize::Regular.height(theme);
    let width = if fill { Length::Fill } else { Length::Shrink };
    let content = container(label_text)
        .padding([0.0, theme.spacing().md])
        .center_x(width)
        .center_y(Length::Fixed(height));
    let button = action_frame(content, variant, on_press, width, height, theme);
    // Tab-reachable like every named button; `None` (disabled) leaves it
    // out of the Tab order.
    focusable(button, activate, ring, theme)
}

/// Standard dialog footer: a secondary (cancel-style) action and a primary
/// (confirm-style) action, the primary colored by `kind`
/// (`Primary`/`Destructive`). `on_primary: None` disables the primary
/// button. `secondary_label`/`primary_label` take `impl Into<String>` so a
/// caller can pass an owned, translated string built at render time (same
/// convention as `primitives::button_with_icon`'s `label`).
///
/// Enter-to-confirm / Escape-to-cancel is **not** wired by this function
/// itself — a plain `Element` has no `Subscription` of its own to attach
/// one to. Pair it with [`escape_pressed`] (mapped to the same message as
/// `on_secondary`) and [`dialog_confirm_pressed`] (mapped to `on_primary`'s
/// message, included only while `on_primary` is actually `Some` — see that
/// function's doc) in the dialog's own `subscription()`: the "wrapper the
/// dialog uses" every real consumer of `escape_pressed` already builds
/// today.
pub fn dialog_actions<'a, Message: Clone + 'a>(
    secondary_label: impl Into<String>,
    on_secondary: Message,
    primary_label: impl Into<String>,
    on_primary: Option<Message>,
    kind: DialogActionKind,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    dialog_actions_styled(
        secondary_label,
        on_secondary,
        primary_label,
        on_primary,
        kind,
        DialogActionsStyle::default(),
        theme,
    )
}

/// [`dialog_actions`] with an explicit [`DialogActionsStyle`].
pub fn dialog_actions_styled<'a, Message: Clone + 'a>(
    secondary_label: impl Into<String>,
    on_secondary: Message,
    primary_label: impl Into<String>,
    on_primary: Option<Message>,
    kind: DialogActionKind,
    style: DialogActionsStyle,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let fill = style == DialogActionsStyle::FullWidth;
    let primary_disabled = on_primary.is_none();

    let secondary_btn = dialog_action_button(
        secondary_label.into(),
        theme.colors().text_primary,
        ButtonVariant::Secondary,
        Some(on_secondary),
        fill,
        theme,
    );

    let primary_variant = match kind {
        DialogActionKind::Primary => ButtonVariant::Primary,
        DialogActionKind::Destructive => ButtonVariant::Danger,
    };
    let primary_text_color = if primary_disabled {
        theme.colors().text_disabled
    } else {
        theme.colors().text_on_accent
    };
    let primary_btn = dialog_action_button(
        primary_label.into(),
        primary_text_color,
        primary_variant,
        on_primary,
        fill,
        theme,
    );

    match style {
        DialogActionsStyle::RightAligned => {
            row![Space::new().width(Length::Fill), secondary_btn, primary_btn,]
                .spacing(theme.spacing().sm)
                .into()
        }
        DialogActionsStyle::FullWidth => row![secondary_btn, primary_btn]
            .spacing(theme.spacing().sm)
            .into(),
    }
}

/// Shared title/message/actions column for
/// `confirmation_dialog`/`confirmation_dialog_panel` — identical between
/// the two except `on_thick_panel`, `true` only for the `_panel` caller (see
/// its doc for why it opts in and `confirmation_dialog` doesn't), which:
///
/// - routes the title and message through [`recessed_legible_text`] — that
///   helper only actually backplates under `TextLegibility::Maximum`;
///   `Standard`/`Enhanced` return the text unchanged, so the panel's
///   title/message read as plain text rather than sitting in a bordered
///   box (the panel is already a `Thick` surface, which gives those two
///   levels plenty of contrast on their own; an unconditional backplate would be
///   redundant debug-outline clutter, only earning its keep at `Maximum`).
/// - strengthens the message ink from `text_secondary` to `text_primary` in
///   light mode: measured WCAG contrast puts the panel's light-mode message
///   at ~2.45:1 against its actual rendered (glass-adjacent, brighter than
///   `text_secondary`'s audited synthetic backdrop —
///   `TextLegibility`'s doc) fill, well under the 4.5:1 AA floor, while the
///   title (already `text_primary`) measures 6.26:1 on the very same panel.
///   `confirmation_dialog` keeps its plain `text_secondary` message, so
///   only the `_panel` path has the swap — dark mode already
///   clears 8.14:1 on `text_secondary` and is left alone. This is targeted
///   at this one call site, not a change to `text_secondary` itself, which
///   stays as `Standard` defines it for every other consumer.
#[allow(clippy::too_many_arguments)]
fn confirmation_dialog_content<'a, Message: Clone + 'a>(
    icon: IconName,
    title: &str,
    message: &str,
    confirm_label: &str,
    cancel_label: &str,
    on_confirm: Message,
    on_cancel: Message,
    on_thick_panel: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let title_text: Element<'a, Message> = text(title.to_string())
        .font(theme.fonts().text)
        .size(theme.typography().heading_small)
        .style(theme.text_style(theme.colors().text_primary))
        .into();
    let title_text = if on_thick_panel {
        recessed_legible_text(title_text, theme)
    } else {
        title_text
    };

    // See this function's doc: `text_primary`, not `text_secondary`, when
    // `on_thick_panel` and light — the panel's light-mode message would
    // otherwise measure below AA contrast.
    let message_color = if on_thick_panel && !theme.is_dark() {
        theme.colors().text_primary
    } else {
        theme.colors().text_secondary
    };
    let message_text: Element<'a, Message> = text(message.to_string())
        .font(theme.fonts().text)
        .size(theme.typography().body)
        .style(theme.text_style(message_color))
        .into();
    let message_text = if on_thick_panel {
        recessed_legible_text(message_text, theme)
    } else {
        message_text
    };

    column![
        row![
            icon_text(icon, theme.sizing().icon_large)
                .style(theme.text_style(theme.colors().text_primary)),
            title_text,
        ]
        .spacing(theme.spacing().sm)
        .align_y(iced::Alignment::Center),
        message_text,
        dialog_actions(
            cancel_label.to_string(),
            on_cancel,
            confirm_label.to_string(),
            Some(on_confirm),
            DialogActionKind::Primary,
            theme,
        ),
    ]
    .spacing(theme.spacing().md)
    .into()
}

/// Standard confirmation dialog with title, message, confirm and cancel
/// buttons — its footer is [`dialog_actions`] (`RightAligned`, `Primary`
/// kind), so it always ships the same macOS-style button row `dialog_actions`
/// defaults to; a caller that needs `Destructive`/`FullWidth`, or a
/// disabled primary while some precondition isn't met, builds its own
/// footer with `dialog_actions_styled` directly instead of using this
/// convenience wrapper.
#[allow(clippy::too_many_arguments)]
pub fn confirmation_dialog<'a, Message: Clone + 'a>(
    icon: IconName,
    title: &str,
    message: &str,
    confirm_label: &str,
    cancel_label: &str,
    on_confirm: Message,
    on_cancel: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let content = confirmation_dialog_content(
        icon,
        title,
        message,
        confirm_label,
        cancel_label,
        on_confirm,
        on_cancel,
        false,
        theme,
    );

    dialog(content, 400.0, theme)
}

/// [`confirmation_dialog`], but returning just the panel ([`dialog_panel`])
/// instead of the full-window centered wrapper — for use as
/// [`modal_overlay`]'s `dialog` argument, which does its own centering and
/// draws its own veil layer, so it needs the bare panel, not another
/// full-screen wrapper around it (see `modal_overlay`'s doc for why that
/// distinction matters for its click-to-dismiss behavior). Title/message
/// text opts into [`recessed_legible_text`] (`confirmation_dialog_content`'s
/// `on_thick_panel` flag), unlike `confirmation_dialog`'s own always-plain
/// text — so it still picks up a backplate under `TextLegibility::Maximum`,
/// the one setting where the panel's own `Thick` contrast
/// genuinely isn't enough on its own. It renders as plain text at
/// `Standard`/`Enhanced`: an unconditional `text_backplate` would draw a
/// bordered box behind the title and message even in the everyday
/// `Standard` case, where the panel (already `Thick`) needs no further legibility
/// help at all — the box would just read as a stray debug outline. The
/// same flag also strengthens the light-mode message ink to `text_primary`
/// (see `confirmation_dialog_content`'s doc for the measured contrast this
/// closes) — `confirmation_dialog` itself is unaffected by either.
#[allow(clippy::too_many_arguments)]
pub fn confirmation_dialog_panel<'a, Message: Clone + 'a>(
    icon: IconName,
    title: &str,
    message: &str,
    confirm_label: &str,
    cancel_label: &str,
    on_confirm: Message,
    on_cancel: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let content = confirmation_dialog_content(
        icon,
        title,
        message,
        confirm_label,
        cancel_label,
        on_confirm,
        on_cancel,
        true,
        theme,
    );

    dialog_panel(content, 400.0, theme)
}

/// [`confirmation_dialog_panel`] with its panel drawn as `options` says
/// ([`dialog_panel_with`]).
#[allow(clippy::too_many_arguments)]
pub fn confirmation_dialog_panel_with<'a, Message: Clone + 'a>(
    icon: IconName,
    title: &str,
    message: &str,
    confirm_label: &str,
    cancel_label: &str,
    on_confirm: Message,
    on_cancel: Message,
    options: DialogOptions,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let content = confirmation_dialog_content(
        icon,
        title,
        message,
        confirm_label,
        cancel_label,
        on_confirm,
        on_cancel,
        true,
        theme,
    );

    dialog_panel_with(content, 400.0, options, theme)
}
