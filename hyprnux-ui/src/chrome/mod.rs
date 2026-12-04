//! `chrome::Controller` — the one place that ties the pure-rendering
//! `components::window_chrome` API to real window-system state.
//!
//! Every consumer of this crate's window chrome (showcase, droplet-gui,
//! settings) wires it through this same `Controller` rather than a
//! bespoke per-app copy of the fetch/optimistic-update dance — the
//! "built-in features use the same mechanism as everything else" rule
//! applies to consumers of a shared toolkit exactly as it does to
//! extensions of a single app.

use iced::widget::{container, MouseArea};
use iced::window;
use iced::{Alignment, Element, Length, Padding, Subscription, Task};

use crate::components::window_chrome::{
    zone_inset, ChromeAction, ChromeConfig, ChromeMenuLabels, ChromeState, WindowControlsSide,
};
use crate::components::window_controls_cluster_with_labels;
use crate::hyprland::window_control::{self, ChromeEvent, DispatchBackend, WindowHandle};
use crate::theme::HyprnuxTheme;

/// Message a [`Controller`] emits from its own [`Controller::subscription`]
/// and consumes in [`Controller::update`]. A consumer's own `Message`
/// wraps this one variant (e.g. `Message::Chrome(chrome::Msg)`) and maps
/// the `Task<Msg>` `update` returns back onto it — the same
/// `.map(Message::Whatever)` pattern `appearance::subscription()` already
/// uses elsewhere in this crate.
#[derive(Debug, Clone)]
pub enum Msg {
    /// A chrome button was pressed, or the bar was dragged.
    Action(ChromeAction),
    /// A window event arrived. The `Controller` only reacts to
    /// `Opened`/`Focused` for the window it owns; every other
    /// window and every other event is ignored.
    WindowEvent(window::Id, window::Event),
    /// A Hyprland event-socket line came in — a floating/pin/
    /// fullscreen change made from outside the app (a keybind, `hyprctl`,
    /// another tool) while this window never lost/regained focus, which
    /// `WindowEvent` alone would miss entirely. See
    /// [`Controller::handle_hyprland_event`].
    HyprlandEvent(ChromeEvent),
    /// The one-time PID -> `address:0x…` lookup resolved (or failed —
    /// `hyprctl` unavailable, non-Hyprland session).
    HandleResolved(Option<WindowHandle>),
    /// A `fetch_state` round-trip resolved (or failed — state is left as
    /// whatever it already was, optimistic or last-known).
    StateFetched(Option<ChromeState>),
    /// A dispatch round-trip resolved. `Ok` triggers the single
    /// verification re-fetch; `Err` leaves the optimistic state in place
    /// (there is no consumer-facing error surface for a chrome click
    /// today — a future revision could thread this out via a `Vec<Msg>`
    /// the consumer inspects, but no consumer needs that yet).
    Dispatched(Result<(), String>),
}

/// Owns the live floating/pinned/fullscreen state for one window and the
/// plumbing to keep it honest: a cached [`DispatchBackend`], a lazily
/// resolved [`WindowHandle`], and the state fetch on window open, on
/// focus gain and once after each chrome-button press. Never polls
/// per-frame.
pub struct Controller {
    window_id: window::Id,
    handle: Option<WindowHandle>,
    state: ChromeState,
    /// Whether the pointer is currently over the control cluster — drives
    /// the idle-neutral / hovered-colored+glyph reveal. Local
    /// UI state only, toggled by `ChromeAction::ClusterHover` from the
    /// cluster's own `MouseArea`; never fetched from Hyprland, and never
    /// clobbered by a `StateFetched` round-trip (unlike `state`).
    hovered: bool,
    /// Set once the window's first `Opened`/`Focused` event has been
    /// handled, so the fetch "once immediately after the window is
    /// mapped" fires exactly once rather than on every subsequent event.
    mapped: bool,
    /// The last address known to be Hyprland's focused window, tracked
    /// purely to disambiguate `ChromeEvent::Fullscreen`: Hyprland's
    /// `fullscreen>>` event carries no address of its own, so this is the
    /// only way to tell whether a given occurrence of it describes *this*
    /// window rather than whatever else happened to be focused at the
    /// time.
    ///
    /// Updated from two sources: a live `ChromeEvent::ActiveWindow` off the
    /// socket, and — because that socket event only fires on a *change* of
    /// focus, so a window that was already Hyprland's active window before
    /// this controller's own socket subscription connected would otherwise
    /// never see one — every successful `Msg::StateFetched`, which only
    /// ever runs off a real `Opened`/`Focused` `window::Event` (see
    /// `Self::refresh`) and therefore just as reliably confirms "this
    /// window is focused right now" as the socket event does. Without that
    /// second source, a freshly launched single-window app (the common
    /// case for every consumer of this controller) could permanently miss
    /// the standalone-`fullscreen>>` case this whole mechanism exists for,
    /// until the window happened to lose and regain focus once.
    active_address: Option<String>,
}

impl Controller {
    pub fn new(window_id: window::Id) -> Self {
        Self {
            window_id,
            handle: None,
            state: ChromeState::default(),
            hovered: false,
            mapped: false,
            active_address: None,
        }
    }

    /// The live state the chrome cluster should render against.
    pub fn state(&self) -> ChromeState {
        self.state
    }

    /// The resolved window handle, once known — `None` until the first
    /// focus-gain/open round-trip completes.
    pub fn handle(&self) -> Option<&WindowHandle> {
        self.handle.as_ref()
    }

    /// The `hyprctl` dispatch dialect detected for this process (cached
    /// process-wide by `hyprland::window_control::backend`) — exposed so
    /// a consumer can surface it in a diagnostics/showcase page.
    pub fn backend(&self) -> DispatchBackend {
        window_control::backend()
    }

    /// Hands the window's live state to `theme`
    /// ([`HyprnuxTheme::set_window_state`]), so the sidebar's top row
    /// follows it. An app calls it after each [`Self::update`]:
    /// `self.controller.sync_theme(&mut self.theme)`.
    pub fn sync_theme(&self, theme: &mut HyprnuxTheme) {
        theme.set_window_state(self.state);
    }

    /// `theme.chrome_config()` (the `Appearance`-driven `show_title`/
    /// `visibility`/style/side) with this controller's live `state` and
    /// hover merged in — what [`Self::controls_overlay`] renders.
    pub fn config(&self, theme: &HyprnuxTheme) -> ChromeConfig {
        let mut config = theme.chrome_config();
        config.state = self.state;
        config.hovered = self.hovered;
        config
    }

    /// The window controls, placed: the overlay layer
    /// `components::layout::app_shell_composed` stacks over the whole
    /// window (the left corner) or the content pane (the right corner and
    /// the centered handle), the only place any consumer renders them.
    /// `None` when they don't show ([`ChromeConfig::controls_shown`]:
    /// `windowControls`, or
    /// [`ChromeStyle::None`](crate::components::ChromeStyle::None)).
    ///
    /// The layer spans that width and the `chrome_band` height; the
    /// controls' own zone sits in it per [`ChromeConfig::placement`] (in a
    /// corner, see `window_chrome::zone_inset`; or centered for the
    /// handle), and only that zone takes the pointer, so what's underneath
    /// stays fully interactive. Renders
    /// [`ChromeStyle::Menu`](crate::components::ChromeStyle::Menu)'s popover
    /// in today's English; see [`Self::controls_overlay_with_labels`].
    pub fn controls_overlay<'a, M: Clone + 'a>(
        &self,
        theme: &HyprnuxTheme,
        on_action: impl Fn(ChromeAction) -> M + 'a,
    ) -> Option<Element<'a, M>> {
        self.controls_overlay_with_labels(theme, &ChromeMenuLabels::default(), on_action)
    }

    /// [`Self::controls_overlay`] with caller-supplied copy for the `Menu`
    /// style's popover — see [`ChromeMenuLabels`].
    pub fn controls_overlay_with_labels<'a, M: Clone + 'a>(
        &self,
        theme: &HyprnuxTheme,
        labels: &ChromeMenuLabels,
        on_action: impl Fn(ChromeAction) -> M + 'a,
    ) -> Option<Element<'a, M>> {
        let config = self.config(theme);
        if !config.controls_shown() {
            return None;
        }
        let band = theme.sizing().chrome_band;
        let placement = config.placement();
        let zone = MouseArea::new(window_controls_cluster_with_labels(
            config.state,
            config.hovered,
            config.style,
            band,
            placement,
            labels,
            theme,
            &on_action,
        ))
        .on_enter(on_action(ChromeAction::ClusterHover(true)))
        .on_exit(on_action(ChromeAction::ClusterHover(false)));

        let (align, padding) = match placement {
            WindowControlsSide::Left => (
                Alignment::Start,
                Padding {
                    left: zone_inset(theme, config.style, placement),
                    ..Padding::ZERO
                },
            ),
            WindowControlsSide::Right => (
                Alignment::End,
                Padding {
                    right: zone_inset(theme, config.style, placement),
                    ..Padding::ZERO
                },
            ),
            WindowControlsSide::Center => (Alignment::Center, Padding::ZERO),
        };
        Some(
            container(zone)
                .width(Length::Fill)
                .height(band)
                .padding(padding)
                .align_x(align)
                .align_y(Alignment::Center)
                .into(),
        )
    }

    /// Window events (the fetch on window open and focus gain) plus Hyprland's own
    /// event socket (state changes no window event carries) — no timer, no
    /// per-frame poll either way. The socket half is `Subscription::none()`
    /// off Hyprland, so there only the open/focus fetch remains.
    pub fn subscription(&self) -> Subscription<Msg> {
        Subscription::batch([
            window::events().map(|(id, event)| Msg::WindowEvent(id, event)),
            window_control::events().map(Msg::HyprlandEvent),
        ])
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Action(action) => self.handle_action(action),
            Msg::WindowEvent(id, event) => {
                if id == self.window_id {
                    self.handle_window_event(event)
                } else {
                    Task::none()
                }
            }
            Msg::HyprlandEvent(event) => self.handle_hyprland_event(event),
            Msg::HandleResolved(handle) => {
                self.handle = handle.clone();
                match handle {
                    Some(handle) => window_control::fetch_state(handle).map(Msg::StateFetched),
                    None => Task::none(),
                }
            }
            Msg::StateFetched(Some(state)) => {
                self.state = state;
                // See `active_address`'s own doc: a successful fetch only
                // ever happens off a real Opened/Focused event, so it's
                // just as trustworthy a "this window is focused" signal as
                // the socket's own `ActiveWindow` event — and, unlike that
                // event, it can't be missed by a subscription that
                // connected after Hyprland already considered this window
                // active.
                if let Some(handle) = &self.handle {
                    self.active_address = Some(handle.bare().to_string());
                }
                Task::none()
            }
            Msg::StateFetched(None) => Task::none(),
            Msg::Dispatched(Ok(())) => self.refresh(),
            Msg::Dispatched(Err(_)) => Task::none(),
        }
    }

    fn handle_window_event(&mut self, event: window::Event) -> Task<Msg> {
        match event {
            window::Event::Focused => self.refresh(),
            window::Event::Opened { .. } if !self.mapped => {
                self.mapped = true;
                self.refresh()
            }
            _ => Task::none(),
        }
    }

    /// Applies a Hyprland event-socket line to `state` directly,
    /// with no `fetch_state` round-trip needed — every variant here
    /// already carries the fact it describes (`window_control::ChromeEvent`'s
    /// own doc has the per-event-kind reasoning for why each one is safe
    /// to trust unfiltered/once address-matched). No-ops entirely before
    /// `self.handle` is resolved (nothing to compare an event's address
    /// against yet); the first `Opened`/`Focused` round-trip's
    /// [`Self::refresh`] still catches up on whatever happened in that
    /// window.
    fn handle_hyprland_event(&mut self, event: ChromeEvent) -> Task<Msg> {
        match event {
            ChromeEvent::ActiveWindow { address } => {
                self.active_address = address;
            }
            ChromeEvent::FloatingMode { address, floating } => {
                if self.is_own_address(&address) {
                    self.state.floating = floating;
                }
            }
            ChromeEvent::Pin { address, pinned } => {
                if self.is_own_address(&address) {
                    self.state.pinned = pinned;
                }
            }
            ChromeEvent::Fullscreen { fullscreen } => {
                // No address on this event at all (see `ChromeEvent`'s
                // doc) — only apply it once `active_address` confirms
                // *this* window was the one whose fullscreen state just
                // changed.
                let is_active = self
                    .active_address
                    .as_deref()
                    .is_some_and(|address| self.is_own_address(address));
                if is_active {
                    self.state.fullscreen = fullscreen;
                }
            }
        }
        Task::none()
    }

    /// Whether `address` (from a [`ChromeEvent`]) names this controller's
    /// own window — `false`, never a guess, before [`Self::handle`] is
    /// resolved.
    fn is_own_address(&self, address: &str) -> bool {
        self.handle
            .as_ref()
            .is_some_and(|handle| window_control::event_matches_handle(handle, address))
    }

    /// Resolves the handle if it isn't known yet, otherwise re-fetches
    /// state through the already-known handle — the one path both
    /// "window mapped" and "focus gained" go through.
    ///
    /// The unresolved branch waits on [`window_control::own_window_mapped`]
    /// rather than a single `resolve_handle` snapshot: this runs on the
    /// window's very first `Opened` event (see `handle_window_event`),
    /// which — like `hyprland::signal_theme`'s own startup call — fires as
    /// soon as `iced`/winit have the window, strictly before Hyprland has
    /// necessarily mapped its toplevel yet. A plain snapshot there would race.
    fn refresh(&mut self) -> Task<Msg> {
        self.mapped = true;
        match self.handle.clone() {
            Some(handle) => window_control::fetch_state(handle).map(Msg::StateFetched),
            None => Task::perform(window_control::own_window_mapped(), std::convert::identity)
                .map(Msg::HandleResolved),
        }
    }

    /// Optimistic update + single verification round-trip, never a poll:
    /// flips the relevant `state` field immediately so the button
    /// re-renders filled/hollow before the async `hyprctl` round-trip
    /// resolves, dispatches the real action, and re-fetches once that
    /// completes (`Msg::Dispatched(Ok(()))` -> `refresh`).
    fn handle_action(&mut self, action: ChromeAction) -> Task<Msg> {
        // `ClusterHover` is pure local UI state — never a Hyprland dispatch
        // — so it's handled and returned before either of the two
        // dispatch-oriented matches below need to know about it.
        if let ChromeAction::ClusterHover(hovered) = action {
            self.hovered = hovered;
            return Task::none();
        }

        match action {
            ChromeAction::ToggleFloating => self.state.floating = !self.state.floating,
            ChromeAction::TogglePin => self.state.pinned = !self.state.pinned,
            ChromeAction::ToggleFullscreen => self.state.fullscreen = !self.state.fullscreen,
            ChromeAction::Close | ChromeAction::Drag => {}
            ChromeAction::ClusterHover(_) => unreachable!("returned above"),
        }

        match action {
            ChromeAction::Close => window::close(self.window_id),
            ChromeAction::Drag => {
                // The window moves with no Hyprland event.
                crate::hyprland::invalidate_window_position();
                window::drag(self.window_id)
            }
            ChromeAction::ToggleFloating
            | ChromeAction::TogglePin
            | ChromeAction::ToggleFullscreen => match self.handle.clone() {
                Some(handle) => window_control::dispatch(action, handle).map(Msg::Dispatched),
                // Same `own_window_mapped` reasoning as `refresh` above —
                // a user can in principle click a chrome button before the
                // first `Opened`/`Focused` round-trip has resolved a
                // handle yet.
                None => Task::perform(window_control::own_window_mapped(), std::convert::identity)
                    .map(Msg::HandleResolved),
            },
            ChromeAction::ClusterHover(_) => unreachable!("returned above"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `active_address` must be seedable from a
    /// focus-driven `StateFetched`, not only from a live `ActiveWindow`
    /// socket event — otherwise a window that was already Hyprland's
    /// active window before this controller's own event-socket
    /// subscription connected would never see a standalone `fullscreen>>`
    /// event applied, for the rest of the process's life (see
    /// `active_address`'s own doc).
    #[test]
    fn state_fetched_seeds_active_address_from_handle() {
        let mut controller = Controller::new(window::Id::unique());
        controller.handle = Some(WindowHandle::for_test("deadbeef"));
        assert_eq!(controller.active_address, None);

        let _ = controller.update(Msg::StateFetched(Some(ChromeState::default())));
        assert_eq!(controller.active_address.as_deref(), Some("deadbeef"));
    }

    /// The seeded `active_address` is exactly as usable as one that came
    /// from a live `ActiveWindow` event: once it names this window, a
    /// bare `Fullscreen` event (no address of its own) applies.
    #[test]
    fn fullscreen_event_applies_once_state_fetch_seeded_active_address() {
        let mut controller = Controller::new(window::Id::unique());
        controller.handle = Some(WindowHandle::for_test("deadbeef"));
        let _ = controller.update(Msg::StateFetched(Some(ChromeState::default())));

        assert!(!controller.state().fullscreen);
        let _ = controller.update(Msg::HyprlandEvent(ChromeEvent::Fullscreen {
            fullscreen: true,
        }));
        assert!(controller.state().fullscreen);
    }

    /// Without ever having resolved a handle, a `StateFetched` never fires
    /// in practice (nothing to fetch against) — but if it somehow did,
    /// `active_address` must stay `None` rather than panic or fabricate an
    /// address.
    #[test]
    fn state_fetched_without_handle_leaves_active_address_unset() {
        let mut controller = Controller::new(window::Id::unique());
        assert!(controller.handle.is_none());

        let _ = controller.update(Msg::StateFetched(Some(ChromeState::default())));
        assert_eq!(controller.active_address, None);
    }
}
