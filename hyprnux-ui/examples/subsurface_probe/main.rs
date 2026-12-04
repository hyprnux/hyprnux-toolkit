//! Item-glass probe: proves
//! `hyprnux_ui::internal::subsurface`'s `ItemSurfaceHost`/`Item` end to
//! end — one capsule `wl_subsurface` with an `ext-background-effect-v1`
//! blur region, straddling opaque window content and empty space, driven
//! from an iced application.
//!
//! ```text
//! cargo run --example subsurface_probe -- --animate --light
//! cargo run --example subsurface_probe -- --no-effect
//! ```
//!
//! See `cli.rs` for the full flag list. This probe is a bench tool: run it
//! on a test output, not on a desktop in use; the regular test suite
//! only builds it.

mod cli;
mod pipeline;

use std::ffi::c_void;
use std::ptr::NonNull;
use std::time::Instant;

use iced::widget::{column, container, row, text, Space};
use iced::window;
use iced::{Color, Element, Length, Subscription, Task};

use hyprnux_ui::{Item, ItemGeometry, ItemSurfaceHost};

use cli::CliArgs;
use pipeline::{CapsuleParams, CapsulePipeline, Rgba};

/// Logical-pixel geometry of the capsule item — matches the C reference
/// client's item 1 (`item_create(&st->capsule, 300, 36, 260, 52, ...)`):
/// x 300..560 lands 20px inside the violet card's right edge (the card
/// spans 40..320), so the capsule straddles opaque content and the
/// transparent background either side of it, as this probe needs.
const CAPSULE_X: f32 = 300.0;
const CAPSULE_Y: f32 = 36.0;
const CAPSULE_WIDTH: f32 = 260.0;
const CAPSULE_HEIGHT: f32 = 52.0;

/// How far the capsule travels each side of center when `--animate` is
/// passed, logical px — matches the C reference's `LO = 200.0, HI = 520.0`
/// range (same 320px span, recentered around this item's own geometry).
const ANIMATE_RANGE: f32 = 160.0;
const ANIMATE_ANGULAR: f32 = 0.6;

fn main() -> iced::Result {
    hyprnux_ui::allow_compositor();
    let args = match CliArgs::parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}");
            eprintln!("{}", CliArgs::usage());
            std::process::exit(2);
        }
    };

    // Safety: called before any threads are spawned — same contract
    // `examples/showcase/main.rs` relies on for the same call.
    unsafe { std::env::set_var("WAYLAND_APP_ID", "hyprnux-subsurface-probe") };

    iced::daemon(move || App::new(args.clone()), App::update, App::view)
        .title(App::title)
        .subscription(App::subscription)
        // See `examples/showcase/main.rs`'s identical setting for why:
        // `iced_wgpu` 0.14.0's MSAA resolve path drops mesh geometry
        // whenever more than one canvas/shader primitive paints per
        // frame. This probe paints none in-app (the capsule is a
        // Wayland subsurface, entirely outside iced's own render pass),
        // but keeping every example on the same known-good setting avoids
        // relitigating it per binary.
        .antialiasing(false)
        .run()
}

/// Extracted from `&dyn iced::window::Window` inside `window::run`'s
/// closure (see `App::new`) — plain `usize` bit patterns, not
/// `NonNull<c_void>`/`RawWindowHandle`, purely so this can travel through
/// `iced::Task`'s `Send` bound: a raw pointer is `!Send`, an integer isn't.
/// Reconstructed back into `NonNull<c_void>` in `App::update` right before
/// the one `unsafe` call that needs them.
#[derive(Debug, Clone, Copy)]
struct RawHandleBits {
    display: usize,
    surface: usize,
}

/// Reads the host window's raw Wayland handles synchronously, on whatever
/// thread `iced::window::run` invokes this closure on (the same thread
/// winit's own event loop runs on — that thread affinity is exactly what
/// makes the rest of this module's Wayland calls safe).
/// `None` on any non-Wayland backend (X11, etc.) — this probe only ever
/// targets Hyprland.
fn extract_wayland_handles(window: &dyn window::Window) -> Option<RawHandleBits> {
    use raw_window_handle::{RawDisplayHandle, RawWindowHandle};

    let RawWindowHandle::Wayland(window_handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    let RawDisplayHandle::Wayland(display_handle) = window.display_handle().ok()?.as_raw() else {
        return None;
    };

    Some(RawHandleBits {
        display: display_handle.display.as_ptr() as usize,
        surface: window_handle.surface.as_ptr() as usize,
    })
}

/// Everything created once the host window's handles (and scale factor)
/// are known: the private Wayland/wgpu context, the one capsule item, and
/// its content pipeline.
struct Glass {
    // Kept alive so the private Wayland connection/globals it owns
    // outlive `item` (an `Item` only clones what it needs from the host
    // at creation time, but there is no reason to drop the host early and
    // every reason to keep this bundle's lifetime obviously tied together)
    // — and, since `host.supports_blur()` can flip after item creation
    // (a live hyprglass reload/unload — see
    // `ItemSurfaceHost::pump`'s doc), `title()` reads it live from here on
    // every render instead of a cached snapshot.
    host: ItemSurfaceHost,
    item: Item,
    pipeline: CapsulePipeline,
    /// Cached from `item.supports_translucency()` at creation — see the
    /// `eprintln!` in `create_glass` and this struct's use in `title()`.
    /// Unlike `host.supports_blur()`, this never changes after creation:
    /// it comes from the item's own negotiated wgpu composite alpha mode,
    /// fixed for the item's lifetime.
    supports_translucency: bool,
}

struct App {
    args: CliArgs,
    window_id: window::Id,
    scale_factor: f32,
    /// Set by `Message::HostReady`; consumed by `Message::Frame` once
    /// `hyprnux_ui::subsurface::engine()` also has an answer (see that
    /// arm's doc) — `ItemSurfaceHost::connect` needs both a live window
    /// handle *and* an `iced_wgpu::Engine` before it can run.
    pending_handles: Option<RawHandleBits>,
    /// `Some` once `ItemSurfaceHost::connect` has succeeded but before its
    /// core globals are all bound (`ItemSurfaceHost::is_ready`) — connecting
    /// does not block until they are (see
    /// `hyprnux_ui::internal::subsurface::host`'s "Never blocks" section),
    /// so `Message::Frame` keeps pumping this every frame and only moves it
    /// into `glass` (via `create_glass`) once it's ready.
    pending_host: Option<ItemSurfaceHost>,
    glass: Option<Glass>,
    start: Instant,
}

#[derive(Debug, Clone)]
enum Message {
    /// `window::run` + `window::scale_factor`, chained (see `App::new`).
    /// `None` means the raw handles weren't Wayland handles at all — this
    /// probe has nothing useful to do then.
    HostReady(Option<RawHandleBits>, f32),
    /// `iced::window::frames()` — see its doc for why subscribing to this
    /// is also what keeps the *parent* window committing every frame,
    /// which is what promotes the item's cached `sync`-mode subsurface
    /// state (see `Item::render`'s doc). Also what polls
    /// `hyprnux_ui::subsurface::engine()` until it's available — see
    /// `App::update`'s `Message::Frame` arm.
    Frame,
    /// Startup housekeeping tasks (`hyprland::signal_theme`/
    /// `signal_glass_preset`) — nothing to react to.
    Noop,
    /// `iced::window::close_events()` fired for `id` — see
    /// `examples/showcase/main.rs`'s identical variant for why this is
    /// needed at all: `iced::daemon` mode has no implicit exit when its
    /// last window closes, so without this the process outlives the window
    /// closed via chrome or `hyprctl dispatch closewindow`.
    WindowClosed(window::Id),
}

impl App {
    fn new(args: CliArgs) -> (Self, Task<Message>) {
        let (window_id, open) = window::open(window::Settings {
            size: iced::Size::new(900.0, 600.0),
            min_size: Some(iced::Size::new(900.0, 600.0)),
            decorations: false,
            transparent: true,
            ..Default::default()
        });

        let app = Self {
            args,
            window_id,
            scale_factor: 1.0,
            pending_handles: None,
            pending_host: None,
            glass: None,
            start: Instant::now(),
        };

        // Chained on `open`'s own completion, *not* batched alongside it:
        // `window::run(window_id, ...)` is silently dropped by `iced_winit`
        // if `window_id` isn't in its `WindowManager` yet, which a
        // concurrent `Task::batch` doesn't guarantee against (same race
        // fixed in `examples/showcase/main.rs` — see its doc for the full
        // trace). `Task::then` guarantees the window exists first.
        let host_ready = open.then(move |_id| {
            window::run(window_id, extract_wayland_handles)
                .then(move |handles| {
                    window::scale_factor(window_id).map(move |scale| (handles, scale))
                })
                .map(|(handles, scale)| Message::HostReady(handles, scale))
        });

        let tasks = vec![
            hyprnux_ui::hyprland::signal_theme(!app.args.light, |_| Message::Noop),
            hyprnux_ui::hyprland::signal_glass_preset("window", |_| Message::Noop),
            host_ready,
        ];

        (app, Task::batch(tasks))
    }

    fn title(&self, _id: window::Id) -> String {
        // Window title must start with "Hyprnux " for the compositor's
        // window-title-matched rules (blur, tag-based theme signaling:
        // iced leaves the Wayland `app_id` empty, so Hyprland rules match
        // on the title). The
        // suffix is a cheap, always-visible readout for the bench step:
        // whether the compositor actually advertised blur, and whether
        // this run asked for it at all (`--no-effect`).
        let status = match self.glass.as_ref() {
            None => "connecting…",
            Some(glass) if !glass.supports_translucency => "opaque compositing only",
            Some(_) if self.args.no_effect => "no-effect control",
            // Read live, not cached: `supports_blur()` can flip after item
            // creation too — see `Glass`'s doc.
            Some(glass) if glass.host.supports_blur() => "blur active",
            Some(_) => "no compositor blur",
        };
        format!("Hyprnux Subsurface Probe — {status}")
    }

    fn subscription(&self) -> Subscription<Message> {
        // Always-on, not just under `--animate`: a `sync`-mode
        // subsurface's cached state (including its very first buffer)
        // only becomes visible on the *parent's* next commit, and without
        // this subscription an idle window with no other animation would
        // never commit again after its initial paint — see
        // `internal::subsurface::item::Item::render`'s doc: something must
        // make the parent commit (request an iced redraw).
        // Accepting a steady redraw loop for as long as this probe window
        // is open is a deliberate simplification here, not something a
        // real integration should copy verbatim.
        Subscription::batch([
            window::frames().map(|_at| Message::Frame),
            // See `Message::WindowClosed`'s doc — without this, closing
            // the window leaves the process running with nothing left to
            // show for it.
            window::close_events().map(Message::WindowClosed),
        ])
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Noop => {}
            Message::HostReady(handles, scale) => {
                self.scale_factor = scale;
                let Some(handles) = handles else {
                    eprintln!(
                        "subsurface_probe: window handle was not a Wayland handle — \
                         nothing to probe on this platform"
                    );
                    return Task::none();
                };
                self.pending_handles = Some(handles);
            }
            Message::Frame => {
                // `ItemSurfaceHost::connect` needs an
                // `iced_wgpu::Engine`, only observable once some widget has
                // drawn at least one frame against the real `wgpu` renderer
                // — `view()` places `hyprnux_ui::subsurface::engine_probe()`
                // for exactly this. Until then, keep polling every frame;
                // once both a window handle and an engine are in hand,
                // connect exactly once.
                //
                // Connecting does not block until every core global is
                // bound (see
                // `hyprnux_ui::internal::subsurface::host`'s "Never blocks"
                // section), so this probe must keep pumping
                // `pending_host` every frame itself and only create the
                // capsule item once `ItemSurfaceHost::is_ready()` — the
                // same "keep calling `pump`, then act once ready" shape
                // `registry.rs`'s own `Handle::visible` uses internally for
                // every real `glass_item`.
                if let Some(host) = self.pending_host.as_mut() {
                    host.pump();
                }
                if self.glass.is_none() {
                    if self.pending_host.is_none() {
                        if let (Some(handles), Some(engine)) =
                            (self.pending_handles, hyprnux_ui::subsurface::engine())
                        {
                            self.connect_host(handles, &engine);
                        }
                    }
                    if self
                        .pending_host
                        .as_ref()
                        .is_some_and(ItemSurfaceHost::is_ready)
                    {
                        self.create_glass();
                    }
                }

                if let Some(glass) = self.glass.as_mut() {
                    // Keep pumping after creation too — otherwise a live
                    // hyprglass reload/unload would never be observed and
                    // `title()`'s live `host.supports_blur()` readout would
                    // go stale (see `Glass`'s doc and
                    // `ItemSurfaceHost::pump`'s doc).
                    glass.host.pump();
                    if self.args.animate {
                        let t = self.start.elapsed().as_secs_f32();
                        let x = CAPSULE_X + ANIMATE_RANGE * (t * ANIMATE_ANGULAR).sin();
                        // Logical coordinates — `set_position` forwards
                        // these straight to `wl_subsurface.set_position`,
                        // which takes parent-surface-local *logical* pixels
                        // (see `ItemGeometry`'s doc); scaling here would
                        // double-apply the output scale on top of
                        // `physical_size()`'s own multiply.
                        if let Err(error) = glass
                            .item
                            .set_position(x.round() as i32, CAPSULE_Y.round() as i32)
                        {
                            eprintln!("subsurface_probe: set_position failed: {error}");
                        }
                    }
                    self.render_glass();
                }
            }
            Message::WindowClosed(id) => {
                if id == self.window_id {
                    // See this variant's doc. `Item`'s `Drop` impl
                    // (`item.rs`) only sends buffered Wayland destroy
                    // requests and a non-blocking `flush()` — nothing
                    // there can stall this exit. `ItemSurfaceHost` has no
                    // `Drop` impl of its own (its fields, including the
                    // private `Connection`, just drop ordinarily).
                    return iced::exit();
                }
            }
        }

        Task::none()
    }

    /// Connects `ItemSurfaceHost` and stashes it in `pending_host` —
    /// `Message::Frame` keeps pumping it every frame afterwards and calls
    /// `create_glass` once it reports `is_ready()` (see `pending_host`'s
    /// doc for why this takes two steps: connecting does not block until
    /// every core global is bound).
    fn connect_host(&mut self, handles: RawHandleBits, engine: &iced_wgpu::Engine) {
        let display = NonNull::new(handles.display as *mut c_void)
            .expect("iced::window::run handed back a null wl_display pointer");
        let surface = NonNull::new(handles.surface as *mut c_void)
            .expect("iced::window::run handed back a null wl_surface pointer");

        // Safety: both pointers were just extracted from the live host
        // window via `iced::window::run` (see `extract_wayland_handles`),
        // which only ever runs while that window exists; this probe never
        // outlives it (`Message::WindowClosed` exits the process the
        // moment that window closes).
        match unsafe { ItemSurfaceHost::connect(display, surface, engine) } {
            Ok(host) => self.pending_host = Some(host),
            Err(error) => {
                eprintln!("subsurface_probe: failed to connect subsurface host: {error}");
            }
        }
    }

    /// Creates the one capsule item, once `self.pending_host` reports
    /// `is_ready()` — see `connect_host`'s doc.
    fn create_glass(&mut self) {
        let host = self
            .pending_host
            .take()
            .expect("create_glass is only called once pending_host.is_ready()");

        // Logical coordinates/size — mirrors `ItemGeometry`'s own doc
        // comment (`item.rs`): `x`/`y`/`width`/`height` are parent-surface-
        // local logical pixels, fed straight into `set_position`/
        // `set_destination`. `scale` alone drives `physical_size()`'s
        // multiply for the backing wgpu texture; pre-multiplying here too
        // would double-scale (positions off by, and textures oversized by,
        // the output's scale factor).
        let geometry = ItemGeometry {
            x: CAPSULE_X.round() as i32,
            y: CAPSULE_Y.round() as i32,
            width: CAPSULE_WIDTH.round() as u32,
            height: CAPSULE_HEIGHT.round() as u32,
            scale: self.scale_factor as f64,
        };

        // This probe never scrolls or clips its single capsule, so it
        // always creates uncropped — see `internal::subsurface::item::ItemCrop`.
        let item = match host.create_item(geometry, None, !self.args.no_effect) {
            Ok(item) => item,
            Err(error) => {
                eprintln!("subsurface_probe: failed to create item: {error}");
                return;
            }
        };

        let supports_translucency = item.supports_translucency();
        if !supports_translucency {
            eprintln!(
                "subsurface_probe: negotiated composite alpha mode is {:?} — this GPU/driver's \
                 Wayland presentation offers no real alpha blending at all, so the capsule will \
                 look fully opaque no matter what hyprglass does or how this probe paints alpha \
                 (distinct from --no-effect / missing blur capability — see \
                 Item::supports_translucency)",
                item.alpha_mode(),
            );
        }

        // Checked once, here, purely as an at-a-glance log — `title()`'s
        // status suffix is the authoritative, always-live readout (see
        // `Glass`'s doc): `ext_background_effect_manager_v1`'s
        // `capabilities` event can still be a frame or two behind even
        // though `is_ready()` (core globals bound) is already true, so a
        // `false` right here isn't necessarily final.
        if !host.supports_blur() {
            eprintln!(
                "subsurface_probe: compositor does not (yet, per this frame's check) report \
                 ext-background-effect-v1 blur capability — the capsule will render with no \
                 real glass under it (check hyprglass is loaded; this is expected with \
                 --no-effect); see the window title for the live readout"
            );
        }

        let pipeline = CapsulePipeline::new(host.device(), item.format());

        self.glass = Some(Glass {
            host,
            item,
            pipeline,
            supports_translucency,
        });

        self.render_glass();
    }

    fn render_glass(&self) {
        let Some(glass) = self.glass.as_ref() else {
            return;
        };

        let is_dark = !self.args.light;
        let (fg, fill_a) = if is_dark {
            (Rgba(0.96, 0.96, 0.97, 1.0), 0.07)
        } else {
            (Rgba(0.09, 0.09, 0.10, 1.0), 0.25)
        };
        let border = Rgba(1.0, 1.0, 1.0, 0.28);
        let fill = Rgba(1.0, 1.0, 1.0, fill_a);

        let scale = self.scale_factor;
        let spacing = 70.0 * scale;
        let icon_radius = 6.0 * scale;

        let premultiplied = glass.item.premultiply_output();
        let pipeline = &glass.pipeline;
        if let Err(error) = glass.item.render(|device, queue, view, size_px| {
            pipeline.draw(
                device,
                queue,
                view,
                CapsuleParams {
                    size_px: (size_px.0 as f32, size_px.1 as f32),
                    fill,
                    border,
                    icon: fg,
                    icon_layout: [-spacing, 0.0, spacing, icon_radius],
                    premultiplied,
                },
            );
        }) {
            eprintln!("subsurface_probe: item render failed: {error}");
        }
    }

    fn view(&self, id: window::Id) -> Element<'_, Message> {
        if id != self.window_id {
            return Space::new().into();
        }

        let is_dark = !self.args.light;
        let fg = if is_dark {
            Color::from_rgba(0.96, 0.96, 0.97, 1.0)
        } else {
            Color::from_rgba(0.09, 0.09, 0.10, 1.0)
        };
        let fg_muted = Color { a: 0.55, ..fg };
        let border = if is_dark {
            Color::from_rgba(1.0, 1.0, 1.0, 0.14)
        } else {
            Color::from_rgba(0.0, 0.0, 0.0, 0.14)
        };

        let card = |label: &'static str, color: Color, width: f32| {
            // font-scan-allow: standalone debug probe, no `HyprnuxTheme` in scope — see the module doc.
            container(text(label).size(18).color(Color::WHITE).font(iced::Font {
                weight: iced::font::Weight::Bold,
                ..iced::Font::DEFAULT
            }))
            .width(Length::Fixed(width))
            .height(Length::Fixed(110.0))
            .padding(iced::Padding {
                top: 0.0,
                right: 0.0,
                bottom: 14.0,
                left: 18.0,
            })
            .align_y(iced::alignment::Vertical::Bottom)
            .style(move |_theme| container::Style {
                background: Some(iced::Background::Color(color)),
                border: iced::Border {
                    radius: 14.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            })
        };

        // Card x-spans match the C reference client's layout (see
        // `main.rs`'s `CAPSULE_X` doc): violet 40..320, orange 460..660,
        // teal 700..860 — expressed here as fixed widths plus the two
        // gaps between them, inside a uniform 40px outer padding.
        let cards_row = row![
            card("Violet", Color::from_rgb8(0x6b, 0x29, 0x9e), 280.0),
            Space::new().width(140.0),
            card("Orange", Color::from_rgb8(0xeb, 0x7a, 0x1a), 200.0),
            Space::new().width(40.0),
            card("Teal", Color::from_rgb8(0x0f, 0x8c, 0x85), 160.0),
        ];

        let mut list = column![];
        for i in 0..12u32 {
            let row_line = row![
                container(Space::new().width(6.0).height(6.0)).style(move |_theme| {
                    container::Style {
                        background: Some(iced::Background::Color(fg_muted)),
                        border: iced::Border {
                            radius: 3.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }
                }),
                text(format!("Row {:02} — subsurface probe list entry", i + 1))
                    .font(iced::Font::DEFAULT)
                    .size(14)
                    .color(fg),
            ]
            .spacing(14)
            .align_y(iced::Alignment::Center);

            list = list.push(
                container(row_line)
                    .height(Length::Fixed(30.0))
                    .align_y(iced::alignment::Vertical::Center)
                    .style(move |_theme| container::Style {
                        border: iced::Border {
                            color: Color { a: 0.06, ..fg },
                            width: 1.0,
                            radius: 0.0.into(),
                        },
                        ..Default::default()
                    }),
            );
        }

        let board = container(
            column![cards_row, Space::new().height(20.0), list]
                .padding(40.0)
                .width(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_theme| container::Style {
            border: iced::Border {
                color: border,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        });

        // Draws nothing — see `App::update`'s `Message::Frame` doc and
        // `hyprnux_ui::subsurface::engine_probe`'s own doc for why this
        // probe needs it at all (`ItemSurfaceHost::connect` needs
        // an `iced_wgpu::Engine`, only observable from inside a widget's
        // `draw()`).
        iced::widget::stack![hyprnux_ui::subsurface::engine_probe(), board].into()
    }
}
