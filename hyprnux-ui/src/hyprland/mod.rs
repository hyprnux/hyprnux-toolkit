use std::sync::{Mutex, MutexGuard, PoisonError};

use iced::Task;

use crate::glass::{default_look_name, resolve_look_name, LooksConfig, Slot};

/// Real `hyprctl` dispatch for the window-chrome cluster —
/// `DispatchBackend` detection, `WindowHandle` resolution, and the
/// Lua-repl-vs-classic command construction. See the module doc there for
/// the verified platform facts this is built against.
#[cfg(target_os = "linux")]
pub mod window_control;
#[cfg(not(target_os = "linux"))]
#[path = "window_control_not_linux.rs"]
pub mod window_control;

/// The one bounded way to run `hyprctl` (absolute path, live socket only,
/// killed at the timeout), shared with other Hyprnux apps.
#[cfg(target_os = "linux")]
pub mod hyprctl;
#[cfg(not(target_os = "linux"))]
#[path = "hyprctl_not_linux.rs"]
pub mod hyprctl;
/// The bounded process runner `hyprctl` is built on. Private: its only
/// caller is `hyprctl`, whose public items are the interface.
#[cfg(target_os = "linux")]
mod hyprctl_runner;

#[cfg(target_os = "linux")]
mod glass_state;
#[cfg(not(target_os = "linux"))]
#[path = "glass_state_not_linux.rs"]
mod glass_state;
#[cfg(target_os = "linux")]
mod window_position;
#[cfg(not(target_os = "linux"))]
#[path = "window_position_not_linux.rs"]
mod window_position;

pub use glass_state::compositor_glass;
pub use window_control::own_window_mapped;
use window_control::DispatchBackend;

/// Tags/untags `selector` (an `"address:0x…"`/`"pid:N"` window selector)
/// with a tag expression carrying its own `+`/`-` sign
/// (`"+hyprglass_theme_dark"`, `"-hyprglass_theme_light"`, …), on whichever
/// dispatch dialect [`window_control::backend`] detected for this process.
///
/// The classic `hyprctl dispatch tagwindow -- <tag> <selector>` line only
/// works against a classic `hyprland.conf`; against a **Lua** config
/// provider (`hyprland.lua`) it is silently re-parsed as Lua and does
/// nothing — worse, a tag expression starting with `-` (every *remove*
/// call) hits the `--` Lua comment marker and truncates, so the removal
/// half of a theme switch failed outright while the add half could still
/// look like it worked, leaving a window tagged with both `hyprglass_theme_dark`
/// and `hyprglass_theme_light` after a single toggle. The Lua-side call is
/// `hl.dsp.window.tag({tag = "...", window = "..."})` run through
/// `hyprctl repl` (verified against Hyprland's own
/// `src/config/lua/bindings/LuaBindingsDispatchers.cpp` — `hlWindowTag`/
/// `Internal::pushWindowUpval` accept a `pid:`/`address:` selector string
/// exactly like the classic dispatcher does), matching
/// `window_control::command_for`'s existing per-backend split for the
/// window-chrome cluster.
///
/// `Actions::tag` (the C++ handler both dialects funnel into) is a no-op,
/// not an error, when the selector matches no window — so calling this
/// with a stale/already-applied tag is always safe, which is what makes
/// remove-then-add idempotent rather than order-sensitive.
fn tag_window(tag_expr: &str, selector: &str) {
    let backend = window_control::backend();
    let args = tagwindow_args(backend, tag_expr, selector);

    match hyprctl::run(&args) {
        // `hyprctl repl`/`eval` always exits 0 for a syntactically valid
        // call — a dispatch-level failure surfaces as `"error: ..."` text
        // on stdout instead (see Hyprland's `evalRequest`), so the exit
        // code alone can't be trusted the way it can for classic
        // `dispatch`. Check both rather than discarding either.
        Ok(output) if output.status.success() => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            if stdout.trim_start().starts_with("error") {
                eprintln!(
                    "hyprnux_ui::hyprland: tagwindow {tag_expr:?} ({selector}) via {backend:?} reported: {}",
                    stdout.trim()
                );
            }
        }
        Ok(output) => eprintln!(
            "hyprnux_ui::hyprland: hyprctl {args:?} exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ),
        // hyprctl missing entirely — non-Hyprland environment, stay silent
        // as documented on the public signaling functions below.
        Err(_) => {}
    }
}

/// Pure `hyprctl` argv construction for [`tag_window`], split out so the
/// backend/tag/selector -> argv mapping is unit-testable without spawning
/// a process — mirrors `window_control::command_for`'s same split.
fn tagwindow_args(backend: DispatchBackend, tag_expr: &str, selector: &str) -> Vec<String> {
    match backend {
        DispatchBackend::LuaRepl => vec![
            "repl".to_string(),
            format!(
                "return hl.dispatch(hl.dsp.window.tag({{tag='{tag_expr}', window='{selector}'}}))"
            ),
        ],
        DispatchBackend::Classic => vec![
            "dispatch".to_string(),
            "tagwindow".to_string(),
            "--".to_string(),
            tag_expr.to_string(),
            selector.to_string(),
        ],
    }
}

/// Signal the current theme mode to the Hyprland compositor via window tags.
/// The liquidGlass plugin reads these tags to adjust blur contrast normalization:
/// - `hyprnux:dark`: lift brightness of dark blurred areas for light text readability
/// - `hyprnux:light`: reduce brightness of bright blurred areas for dark text readability
///
/// Falls back silently if hyprctl is unavailable (non-Hyprland
/// environments), or if [`own_window_mapped`] never manages to resolve this
/// window's handle (see its doc — most notably, the very first call of
/// this made right after `iced::window::open`, before Hyprland has mapped
/// the toplevel yet).
///
/// The window always ends with the tag of this process's LATEST call, one
/// tag pair at a time (see `ThemeCalls`): an opening window asks
/// several times before it maps, and every task wakes on that same map.
pub fn signal_theme<Message: Send + 'static>(
    dark_mode: bool,
    on_complete: fn(()) -> Message,
) -> Task<Message> {
    theme_calls().call(dark_mode);
    Task::perform(
        async move {
            // Not a `pid:N` selector: `Actions::tag` silently no-ops
            // against a window Hyprland hasn't mapped yet, which `pid:N`
            // can't distinguish from "mapped but this call ran too early"
            // — `own_window_mapped` is the race-free wait for the latter,
            // resolving to the real `address:0x…` selector once the
            // window genuinely exists.
            let Some(handle) = window_control::own_window_mapped().await else {
                return;
            };
            tag_latest_theme(handle.selector());
        },
        on_complete,
    )
}

/// The `(add, remove)` tag pair that marks a window dark or light.
fn theme_tags(dark: bool) -> (&'static str, &'static str) {
    if dark {
        ("+hyprglass_theme_dark", "-hyprglass_theme_light")
    } else {
        ("+hyprglass_theme_light", "-hyprglass_theme_dark")
    }
}

/// This process's [`signal_theme`] calls, in call order. While its
/// window opens an app asks several times: a startup value (resolved before
/// the day/night answer, so dark for the automatic theme, or a fixed one),
/// the day/night answer, the first appearance reload. Every task waits for
/// the same map event, and each used to tag the value it was called with:
/// their remove/add pairs interleaved, so the window kept whichever came
/// last, a stale dark under a light app or both theme tags at once, after a
/// first frame in the compositor's default theme. Now a task tags the
/// latest call's value, and only if no other task already did.
#[derive(Debug, Default)]
struct ThemeCalls {
    /// How many calls so far.
    count: u64,
    /// The value of the latest call.
    latest: Option<bool>,
    /// The call last tagged, and the window it went on.
    tagged: Option<(u64, String)>,
}

impl ThemeCalls {
    const fn new() -> Self {
        Self {
            count: 0,
            latest: None,
            tagged: None,
        }
    }

    fn call(&mut self, dark: bool) {
        self.count += 1;
        self.latest = Some(dark);
    }

    /// The value to tag `selector` with now: the latest call's, once per
    /// call and window. `None` when an earlier task already tagged it.
    fn due(&mut self, selector: &str) -> Option<bool> {
        let dark = self.latest?;
        let count = self.count;
        if self
            .tagged
            .as_ref()
            .is_some_and(|(tagged, window)| *tagged == count && window == selector)
        {
            return None;
        }
        self.tagged = Some((count, selector.to_string()));
        Some(dark)
    }
}

static THEME_CALLS: Mutex<ThemeCalls> = Mutex::new(ThemeCalls::new());

fn theme_calls() -> MutexGuard<'static, ThemeCalls> {
    THEME_CALLS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Tags `selector` with the latest call's theme, one task at a time: no
/// other task's pair runs between this remove and this add. The calls
/// themselves never wait on `hyprctl`, only on [`THEME_CALLS`].
fn tag_latest_theme(selector: &str) {
    static TAGGING: Mutex<()> = Mutex::new(());
    let _one_at_a_time = TAGGING.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(dark) = theme_calls().due(selector) else {
        return;
    };
    let (add_tag, remove_tag) = theme_tags(dark);
    // Remove the stale opposite-theme tag first, then add the current one —
    // both idempotent (see `tag_window`).
    tag_window(remove_tag, selector);
    tag_window(add_tag, selector);
}

/// The dark/light tag last sent for this app's window, so that
/// [`signal_theme`] runs once per change: most appearance reloads change
/// other keys, and each dispatch spawns `hyprctl` and makes Hyprland
/// re-evaluate the window's rules. `Default` has sent nothing yet.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ThemeSignal(SignalState);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum SignalState {
    /// Never signals (a run that must not tag the window).
    Off,
    #[default]
    Unsent,
    Sent(bool),
}

impl ThemeSignal {
    /// After the startup [`signal_theme`] for `dark` has been issued.
    pub fn sent(dark: bool) -> Self {
        Self(SignalState::Sent(dark))
    }

    /// Never signals: for a run that must not tag the window.
    pub fn off() -> Self {
        Self(SignalState::Off)
    }

    /// Whether `dark` must be sent, recording it as sent when it must.
    /// Compared with `latest_call`, this process's latest [`signal_theme`]
    /// call (any caller's, the app's own startup call included), and with
    /// the tag this signal last sent only before any call: a startup call
    /// made after this signal sent the day/night answer would otherwise
    /// hide that answer when it comes again.
    fn take(&mut self, latest_call: Option<bool>, dark: bool) -> bool {
        let last = match self.0 {
            SignalState::Off => return false,
            SignalState::Unsent => latest_call,
            SignalState::Sent(sent) => latest_call.or(Some(sent)),
        };
        if last == Some(dark) {
            return false;
        }
        self.0 = SignalState::Sent(dark);
        true
    }

    /// [`signal_theme`] for `dark` when it differs from the tag last asked
    /// for, else `Task::none()`; always `Task::none()` when [`Self::off`].
    pub fn signal<Message: Send + 'static>(
        &mut self,
        dark: bool,
        on_complete: fn(()) -> Message,
    ) -> Task<Message> {
        let latest_call = theme_calls().latest;
        if self.take(latest_call, dark) {
            signal_theme(dark, on_complete)
        } else {
            Task::none()
        }
    }
}

/// Tags the current window with a hyprglass preset, mirroring
/// `signal_theme`'s tag-based signaling. hyprglass presets are named
/// bundles of shader parameters (see `hyprglass.preset(...)` in
/// `~/.config/hypr/custom/general.lua` — `"window"`, `"app"`, `"ui"`, …).
/// Quickshell layer-shell surfaces pick theirs via `hyprglass.layer(name, {
/// preset = ... })`, keyed on the layer's namespace; a regular toplevel
/// window — every consumer of this crate — has no layer namespace to match
/// against, so without this call hyprglass falls back to whatever
/// `hyprglass.config({ default_preset = ... })` is configured to (currently
/// `"window"`, which is why this still matters even for consumers that
/// happen to want that default: it makes the choice explicit and
/// independent of the user's plugin config, rather than an accident of
/// whatever they left `default_preset` set to).
///
/// Every `components::app_shell_composed` consumer in this workspace calls this once
/// at startup with `"window"` (see `examples/showcase/main.rs`); a future
/// consumer that wants a different preset (e.g. a lighter `"app"` preset
/// for a small utility window) passes that name instead.
///
/// Falls back silently if hyprctl is unavailable (non-Hyprland
/// environments) or the window handle never resolves, exactly like
/// `signal_theme` — see its doc for why this waits on
/// [`own_window_mapped`] rather than tagging a bare `pid:N` selector.
/// The window tag hyprglass reads a toplevel's preset from:
/// `hyprglass_preset_<name>`, with an UNDERSCORE — the plugin matches that
/// exact prefix (`TAG_PRESET_PREFIX` in its `PluginConfig.hpp`). A colon
/// form (`hyprglass_preset:<name>`) never matches, so the window would
/// silently fall back to `default_preset`.
fn glass_preset_tag(preset: &str) -> String {
    format!("hyprglass_preset_{preset}")
}

/// The look segment of an `hx-<look>-<role>` preset name: the look itself, or `hyprnux` when
/// it is the slot's default look (the shell's generator reserves that name for the default, so
/// `hyprnux-apps`, `hyprnux-shell` and `hyprnux-small` never appear in a preset name).
fn hx_look_segment(slot: Slot, look: String) -> String {
    if look == default_look_name(slot) {
        "hyprnux".to_string()
    } else {
        look
    }
}

/// The compositor preset of this app's window: `hx-<look>-window`, `<look>` being the `apps`
/// slot's look for `app_id` (`glass.apps[app_id]`, then `glass.slots.apps`, then the
/// default). The shell's generated `glass.lua` defines one `hyprglass.preset("hx-<look>-window",
/// {...})` per look the apps slot uses.
pub fn hx_window_preset(looks: &LooksConfig, app_id: &str) -> String {
    let app_id = (!app_id.is_empty()).then_some(app_id);
    let look = resolve_look_name(looks, Slot::Apps, app_id, None);
    format!("hx-{}-window", hx_look_segment(Slot::Apps, look))
}

/// The compositor preset of a menu panel's glass item: always this one, since menus use one
/// fixed material that no setting changes.
pub const HX_MENU_PRESET: &str = "hx-hyprnux-menu";

/// The compositor preset of a dialog panel's glass item: `hx-<look>-dialog`, `<look>` being
/// the `small` slot's look (no per-app look applies to it).
pub fn hx_dialog_preset(looks: &LooksConfig) -> String {
    hx_small_preset(looks, "dialog")
}

/// The compositor preset of a modal's veil: `hx-<look>-scrim`, `<look>` being the `small`
/// slot's look, like [`hx_dialog_preset`].
pub fn hx_scrim_preset(looks: &LooksConfig) -> String {
    hx_small_preset(looks, "scrim")
}

fn hx_small_preset(looks: &LooksConfig, role: &str) -> String {
    let look = resolve_look_name(looks, Slot::Small, None, None);
    format!("hx-{}-{role}", hx_look_segment(Slot::Small, look))
}

/// The tag operations that bring a window from its `current` tags to the
/// preset tag `target`: `-` every `hyprglass_preset_*` tag that
/// isn't the target (the dead `hyprglass_preset_window` included), then
/// `+` the target if it's missing. Nothing when already right. Pure, so the
/// plan is unit-tested without a compositor.
fn preset_tag_plan(current: &[String], target: &str) -> Vec<String> {
    let prefix = glass_preset_tag("");
    let mut plan: Vec<String> = current
        .iter()
        .filter(|tag| tag.starts_with(&prefix) && tag.as_str() != target)
        .map(|tag| format!("-{tag}"))
        .collect();
    if !current.iter().any(|tag| tag == target) {
        plan.push(format!("+{target}"));
    }
    plan
}

/// Tags this app's window with the hyprglass preset its appearance asks for.
/// Call it once the window exists and again after every appearance change:
/// it re-reads the window's tags each time and only dispatches what
/// changed, so an unchanged appearance costs one `hyprctl clients -j`.
///
/// The target is `hyprglass_preset_<preset>`, `<preset>` being [`hx_window_preset`] for the
/// theme's glass looks and app id: `hx-hyprnux-window` while the `apps` slot is on its default
/// look, `hx-<look>-window` for another look (`glass.slots.apps` or this app's
/// `glass.apps[app_id]`). Any other preset tag is removed, including a
/// `hyprglass_preset_window` tag (what [`signal_glass_preset`] sets when called with
/// `"window"`): that preset exists only in a hand-written user config, so a window tagged
/// with it would have no glass at all and ignore the Hyprglass settings. Dark/light stays
/// [`signal_theme`]'s tag; the `hx-*` presets carry both variants.
///
/// Silent off Hyprland, like [`signal_theme`].
pub fn signal_app_glass_preset<Message: Send + 'static>(
    theme: &crate::theme::HyprnuxTheme,
    on_complete: fn(()) -> Message,
) -> Task<Message> {
    let target = glass_preset_tag(&hx_window_preset(theme.glass_looks(), theme.app_id()));
    Task::perform(
        async move {
            let Some(handle) = window_control::own_window_mapped().await else {
                return;
            };
            let current = window_control::window_tags(&handle).unwrap_or_default();
            for tag_expr in preset_tag_plan(&current, &target) {
                tag_window(&tag_expr, handle.selector());
            }
        },
        on_complete,
    )
}

/// **Superseded by [`signal_app_glass_preset`]** for app windows:
/// tagging a fixed preset name only works while that preset exists in the
/// running plugin config (the base config does not define `"window"`, for
/// instance). Kept for a caller that deliberately targets a preset it
/// knows is defined.
pub fn signal_glass_preset<Message: Send + 'static>(
    preset: &'static str,
    on_complete: fn(()) -> Message,
) -> Task<Message> {
    Task::perform(
        async move {
            let Some(handle) = window_control::own_window_mapped().await else {
                return;
            };
            let add_tag = format!("+{}", glass_preset_tag(preset));
            tag_window(&add_tag, handle.selector());
        },
        on_complete,
    )
}

/// Whether hyprglass draws its glass behind this app's windows, as far as
/// it can be known before a window is mapped: the plugin is loaded and
/// `plugin:hyprglass:enabled` is on. `false` off Hyprland
/// (`HYPRLAND_INSTANCE_SIGNATURE` unset) and on any failed `hyprctl` read:
/// a window that believes in glass that is not there is near-transparent,
/// while one that falls back to solid surfaces is merely plain. A window's
/// own `hyprglass_disabled`/`hyprglass_enabled` tags, and any later change,
/// come from [`compositor_glass`].
pub fn has_compositor_blur() -> bool {
    if std::env::var("HYPRLAND_INSTANCE_SIGNATURE").is_err() {
        return false;
    }
    glass_state::current(None)
}

/// The real Hyprland window corner radius (`decoration:rounding`, logical
/// px), queried once via `hyprctl getoption decoration:rounding -j` and
/// cached in a `OnceLock` — never re-probed per frame/per-render, matching
/// `has_compositor_blur`'s one-shot-probe convention. `None` off-Hyprland
/// (`HYPRLAND_INSTANCE_SIGNATURE` unset, checked first so this never spawns
/// `hyprctl` in a plain-X11/no-compositor environment), if `hyprctl` itself
/// is unavailable or fails, or on any parse failure/negative value — the
/// caller (`components::layout`'s `window_radius`) falls back to
/// `theme.radii().large` in that case, so a composed shell's card corners
/// are still roundness-scaled and reasonable even without a live Hyprland
/// session to read the real value from.
///
/// Verified live output shape (`hyprctl getoption decoration:rounding -j`):
/// `{"option": "decoration:rounding", "int": 16, "set": true}` — this reads
/// the `int` field.
pub fn window_rounding() -> Option<f32> {
    use std::sync::OnceLock;

    static ROUNDING: OnceLock<Option<f32>> = OnceLock::new();
    *ROUNDING.get_or_init(|| {
        if std::env::var("HYPRLAND_INSTANCE_SIGNATURE").is_err() {
            return None;
        }
        let output = hyprctl::run(["getoption", "decoration:rounding", "-j"]).ok()?;
        if !output.status.success() {
            return None;
        }
        let value: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
        let rounding = value.get("int")?.as_i64()?;
        if rounding < 0 {
            return None;
        }
        Some(rounding as f32)
    })
}

/// The absolute screen position of our window, in logical pixels, matched
/// by PID so it works regardless of focus; `None` if unavailable. A tiled
/// window's is asked of `hyprctl clients -j` only when a Hyprland event (or
/// [`invalidate_window_position`]) says it may have changed; a floating
/// window's, which moves with no event, on every call.
pub fn get_window_position() -> Option<(i32, i32)> {
    window_position::window_position()
}

/// Makes the next [`get_window_position`] ask Hyprland again, for a change
/// no Hyprland event reports: the window resized, our own drag, the
/// pointer entering or leaving. A floating window is asked on every call
/// anyway.
pub fn invalidate_window_position() {
    window_position::invalidate();
}

#[cfg(test)]
mod tests {
    use super::{ThemeCalls, ThemeSignal};

    /// Whether `signal` sends for each of `modes`, in order, `calls` being
    /// the process's own record (never the shared one, so tests running in
    /// parallel never see each other's). No task runs, no `hyprctl`.
    fn sends(calls: &mut ThemeCalls, signal: &mut ThemeSignal, modes: &[bool]) -> Vec<bool> {
        modes
            .iter()
            .map(|&dark| {
                let send = signal.take(calls.latest, dark);
                if send {
                    calls.call(dark);
                }
                send
            })
            .collect()
    }

    #[test]
    fn the_theme_is_signaled_once_per_change() {
        let mut signal = ThemeSignal::default();
        assert_eq!(
            sends(
                &mut ThemeCalls::default(),
                &mut signal,
                &[true, true, false, false, true]
            ),
            [true, false, true, false, true]
        );
    }

    #[test]
    fn the_startup_signal_counts_as_sent() {
        let mut signal = ThemeSignal::sent(true);
        assert_eq!(
            sends(
                &mut ThemeCalls::default(),
                &mut signal,
                &[true, false, false]
            ),
            [false, true, false]
        );
    }

    #[test]
    fn an_off_signal_never_sends() {
        let mut signal = ThemeSignal::off();
        assert_eq!(
            sends(
                &mut ThemeCalls::default(),
                &mut signal,
                &[true, false, true, false]
            ),
            [false, false, false, false]
        );
        assert_eq!(signal.signal(true, |_| ()).units(), 0);
        assert_eq!(signal, ThemeSignal::off());
    }

    /// The droplet GUI's opening as measured on a headless
    /// Hyprland: a hardcoded dark, a reload resolved before the day/night
    /// answer (dark), then the answer twice (light). Their four tasks woke
    /// on the same map and each tagged its own value, interleaved: the
    /// window ended dark under a light app (both theme tags with the light
    /// theme). Now the first task tags the latest call, the others nothing.
    #[test]
    fn an_opening_window_gets_the_latest_call_once() {
        let window = "address:0x55eda043a8e0";
        let mut calls = ThemeCalls::default();
        assert_eq!(calls.due(window), None, "nothing asked yet");
        for dark in [true, true, false, false] {
            calls.call(dark);
        }
        assert_eq!(
            [window; 4].map(|w| calls.due(w)),
            [Some(false), None, None, None]
        );
        // A later change (the window's own theme toggled) tags once more.
        calls.call(true);
        assert_eq!([window; 2].map(|w| calls.due(w)), [Some(true), None]);
        // The same value asked again is tagged again: the shell may have
        // retagged the window in between.
        calls.call(true);
        assert_eq!(calls.due(window), Some(true));
        // Another window of the process gets the latest value too.
        assert_eq!(calls.due("address:0x1"), Some(true));
    }

    /// The Settings app's opening: its startup `signal_theme`
    /// carries the value resolved before the day/night answer (dark for the
    /// automatic theme). When the answer (light) is sent first, that
    /// startup call comes after it, and the answer's second delivery used
    /// to be dropped as "already sent", leaving dark the latest call. The
    /// signal now compares with the latest call of the process, so the
    /// answer goes again and wins.
    #[test]
    fn a_startup_call_after_the_answer_does_not_hide_it() {
        let window = "address:0x55eda043a8e0";
        let mut calls = ThemeCalls::default();
        let mut signal = ThemeSignal::sent(true);
        assert_eq!(sends(&mut calls, &mut signal, &[false]), [true]);
        calls.call(true); // the startup call, made directly
        assert_eq!(
            sends(&mut calls, &mut signal, &[false, false]),
            [true, false]
        );
        assert_eq!(calls.due(window), Some(false));
    }

    /// Stale preset tags go, the target comes, nothing when right.
    #[test]
    fn preset_tag_plan_replaces_stale_preset_tags() {
        let tags = |list: &[&str]| list.iter().map(|t| t.to_string()).collect::<Vec<_>>();
        let target = "hyprglass_preset_hx-frosted-window";
        assert_eq!(
            super::preset_tag_plan(
                &tags(&["hyprglass_theme_dark", "hyprglass_preset_window"]),
                target
            ),
            vec!["-hyprglass_preset_window".to_string(), format!("+{target}")]
        );
        assert!(
            super::preset_tag_plan(&tags(&["hyprglass_theme_dark", target]), target).is_empty()
        );
        assert_eq!(
            super::preset_tag_plan(&tags(&["hyprglass_theme_light"]), target),
            vec![format!("+{target}")]
        );
    }

    use super::*;

    #[test]
    fn lua_repl_add_tag_uses_hl_dsp_window_tag() {
        let args = tagwindow_args(
            DispatchBackend::LuaRepl,
            "+hyprglass_theme_dark",
            "pid:12345",
        );
        assert_eq!(
            args,
            vec![
                "repl".to_string(),
                "return hl.dispatch(hl.dsp.window.tag({tag='+hyprglass_theme_dark', window='pid:12345'}))"
                    .to_string(),
            ]
        );
    }

    /// The remove case is the one the classic-form command breaks on under
    /// a Lua config: the tag expression's leading `-` would land right after
    /// Lua's `--` comment marker in a naive classic-to-Lua translation. The
    /// `hl.dsp.window.tag` table call has no such ambiguity — the `-` is
    /// just a character inside a Lua string literal.
    #[test]
    fn lua_repl_remove_tag_leading_dash_is_not_a_lua_comment() {
        let args = tagwindow_args(
            DispatchBackend::LuaRepl,
            "-hyprglass_theme_light",
            "pid:12345",
        );
        assert_eq!(
            args,
            vec![
                "repl".to_string(),
                "return hl.dispatch(hl.dsp.window.tag({tag='-hyprglass_theme_light', window='pid:12345'}))"
                    .to_string(),
            ]
        );
    }

    #[test]
    fn classic_tagwindow_uses_double_dash_separator() {
        let args = tagwindow_args(
            DispatchBackend::Classic,
            "-hyprglass_theme_light",
            "pid:12345",
        );
        assert_eq!(
            args,
            vec![
                "dispatch".to_string(),
                "tagwindow".to_string(),
                "--".to_string(),
                "-hyprglass_theme_light".to_string(),
                "pid:12345".to_string(),
            ]
        );
    }

    fn looks(json: serde_json::Value) -> LooksConfig {
        LooksConfig::from_json(&json)
    }

    /// The shell's naming: `hyprnux` stands for each slot's default look, the menu preset is
    /// fixed, dialog and scrim follow the `small` slot.
    #[test]
    fn hx_presets_name_each_slot_default_hyprnux() {
        let config = looks(serde_json::json!({"slots": {"shell": "clear", "small": "frosted"}}));
        assert_eq!(hx_window_preset(&config, "foot"), "hx-hyprnux-window");
        assert_eq!(HX_MENU_PRESET, "hx-hyprnux-menu");
        assert_eq!(hx_scrim_preset(&config), "hx-frosted-scrim");
        assert_eq!(hx_dialog_preset(&config), "hx-frosted-dialog");
        assert_eq!(
            glass_preset_tag(&hx_window_preset(&config, "foot")),
            "hyprglass_preset_hx-hyprnux-window"
        );

        let empty = LooksConfig::default();
        assert_eq!(hx_window_preset(&empty, ""), "hx-hyprnux-window");
        assert_eq!(hx_scrim_preset(&empty), "hx-hyprnux-scrim");
        assert_eq!(hx_dialog_preset(&empty), "hx-hyprnux-dialog");
    }

    /// An app's own look names its window preset; other apps keep the slot's, and the small
    /// presets take no per-app look.
    #[test]
    fn hx_window_preset_follows_the_apps_own_look() {
        let config = looks(serde_json::json!({
            "apps": {"hyprnux-settings": "mine"},
            "looks": {"mine": {"inherits": "frosted", "blur_strength": 2.0}}
        }));
        assert_eq!(
            hx_window_preset(&config, "hyprnux-settings"),
            "hx-mine-window"
        );
        assert_eq!(hx_window_preset(&config, "foot"), "hx-hyprnux-window");
        assert_eq!(hx_dialog_preset(&config), "hx-hyprnux-dialog");

        let slot = looks(serde_json::json!({"slots": {"apps": "clear"}}));
        assert_eq!(hx_window_preset(&slot, "foot"), "hx-clear-window");
        // The default look named explicitly is still the reserved `hyprnux`.
        let explicit = looks(serde_json::json!({"slots": {"apps": "hyprnux-apps"}}));
        assert_eq!(hx_window_preset(&explicit, "foot"), "hx-hyprnux-window");
    }

    /// An unmigrated (preset-model) section names its tags through the in-memory migration.
    #[test]
    fn hx_presets_read_an_old_section_through_the_migration() {
        let config = looks(serde_json::json!({"preset": "frosted", "apps": {"foot": "clear"}}));
        assert_eq!(hx_window_preset(&config, "foot"), "hx-clear-window");
        assert_eq!(hx_window_preset(&config, "kitty"), "hx-frosted-window");
        assert_eq!(hx_scrim_preset(&config), "hx-frosted-scrim");
    }

    #[test]
    fn glass_preset_tag_expression_round_trips_through_lua_args() {
        let tag = format!("+{}", glass_preset_tag("window"));
        let args = tagwindow_args(DispatchBackend::LuaRepl, &tag, "pid:99");
        assert_eq!(
            args,
            vec![
                "repl".to_string(),
                "return hl.dispatch(hl.dsp.window.tag({tag='+hyprglass_preset_window', window='pid:99'}))"
                    .to_string(),
            ]
        );
    }
}
