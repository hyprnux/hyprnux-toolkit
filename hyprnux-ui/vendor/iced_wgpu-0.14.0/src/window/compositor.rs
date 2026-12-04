//! Connect a window with a renderer.
use crate::core::Color;
use crate::graphics::color;
use crate::graphics::compositor;
use crate::graphics::error;
use crate::graphics::{self, Shell, Viewport};
use crate::settings::{self, Settings};
use crate::{Engine, Renderer};

/// A window graphics backend for iced powered by `wgpu`.
pub struct Compositor {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    format: wgpu::TextureFormat,
    alpha_mode: wgpu::CompositeAlphaMode,
    engine: Engine,
    settings: Settings,
}

/// A compositor error.
#[derive(Debug, Clone, thiserror::Error)]
pub enum Error {
    /// The surface creation failed.
    #[error("the surface creation failed: {0}")]
    SurfaceCreationFailed(#[from] wgpu::CreateSurfaceError),
    /// The surface is not compatible.
    #[error("the surface is not compatible")]
    IncompatibleSurface,
    /// No adapter was found for the options requested.
    #[error("no adapter was found for the options requested: {0:?}")]
    NoAdapterFound(String),
    /// No device request succeeded.
    #[error("no device request succeeded: {0:?}")]
    RequestDeviceFailed(Vec<(wgpu::Limits, wgpu::RequestDeviceError)>),
}

impl From<Error> for graphics::Error {
    fn from(error: Error) -> Self {
        Self::GraphicsAdapterNotFound {
            backend: "wgpu",
            reason: error::Reason::RequestFailed(error.to_string()),
        }
    }
}

/// hyprnux patch — see `PATCH.md`, "Surface format modes".
/// `HYPRNUX_SURFACE_FORMAT` override for the main window's swapchain format
/// negotiation below. Read once, at `Compositor::request` time (never
/// per-frame): this is a startup-time WSI negotiation, not something a
/// running renderer could re-do without recreating its surface.
///
/// Background: `color::GAMMA_CORRECTION` is `false` on this build, because
/// `iced`'s `web-colors` feature is one of its own *default* features and
/// `hyprnux-ui`'s `Cargo.toml` never disables default features on its `iced`
/// dependency — every color reaches a shader already sRGB-encoded, never
/// linearized (see `iced_graphics::color`'s two `#[cfg(feature =
/// "web-colors")]` branches). That makes the *unmodified* selection below
/// (`GAMMA_CORRECTION` false ⇒ prefer the first **non-sRGB** format) pick
/// whatever non-sRGB format happens to sort first in the surface's
/// advertised list — on this machine's HDR output (Intel, Hyprland 0.56,
/// `cm dp3` color management, an sRGB `HEADLESS-1`), that is `Rgba16Float`.
/// Hyprland treats an `Rgba16Float` surface as carrying *linear* light, so
/// it applies its own linear→display encode on present — a **second**
/// encode on top of the already-sRGB-encoded values this renderer wrote,
/// which is exactly the "every color reads lighter than its token" bug. The
/// default is therefore an explicit 8-bit UNORM format
/// ([`SurfaceFormatMode::EightBit`]); this env var only exists to compare
/// modes. The *main window's* blit is safe whatever the format — see
/// `BlitMode`'s doc in `lib.rs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SurfaceFormatMode {
    /// `HYPRNUX_SURFACE_FORMAT=fp16` — the upstream selection: the first
    /// format matching `color::GAMMA_CORRECTION`'s sRGB/non-sRGB
    /// preference — a non-sRGB format on this build, per this type's doc,
    /// which is `Rgba16Float` on this machine's HDR output (the washed-out
    /// colors). Kept for QA comparisons only.
    Fp16,
    /// `HYPRNUX_SURFACE_FORMAT` unset, or `8bit` — **the default** (chosen
    /// after a side-by-side comparison of the three modes on the HDR
    /// panel): prefer an 8-bit non-sRGB UNORM format (`Bgra8Unorm`, then
    /// `Rgba8Unorm`), the same preference order
    /// `internal::subsurface::item::Item::create` uses for its own surface,
    /// falling back to the upstream selection (logged) if the surface
    /// offers neither.
    EightBit,
    /// `HYPRNUX_SURFACE_FORMAT=10bit` — prefer a 10-bit, non-float,
    /// non-sRGB format (`Rgb10a2Unorm`; wgpu has no `Bgr10a2Unorm`),
    /// falling back to `EightBit`'s order (logged) if the surface offers
    /// none. Not the default: on the user's HDR panel it rendered with a
    /// warm (brownish) cast next to the 8-bit window.
    TenBit,
}

fn surface_format_mode() -> SurfaceFormatMode {
    match std::env::var("HYPRNUX_SURFACE_FORMAT") {
        Err(_) => SurfaceFormatMode::EightBit,
        Ok(value) => match value.as_str() {
            "fp16" => SurfaceFormatMode::Fp16,
            "8bit" => SurfaceFormatMode::EightBit,
            "10bit" => SurfaceFormatMode::TenBit,
            other => {
                log::warn!(
                    "HYPRNUX_SURFACE_FORMAT={other:?} not recognized (expected \
                     fp16, 8bit or 10bit); using the default 8-bit selection"
                );
                SurfaceFormatMode::EightBit
            }
        },
    }
}

/// The upstream selection logic, unmodified: the first format matching
/// `color::GAMMA_CORRECTION`'s sRGB/non-sRGB preference. Used by
/// [`SurfaceFormatMode::Fp16`], and by
/// [`SurfaceFormatMode::EightBit`]/[`SurfaceFormatMode::TenBit`]'s own
/// fallback when the surface doesn't offer what they asked for.
fn default_format(
    formats: impl Iterator<Item = wgpu::TextureFormat>,
) -> Option<wgpu::TextureFormat> {
    let mut formats = formats;

    if color::GAMMA_CORRECTION {
        formats.find(wgpu::TextureFormat::is_srgb)
    } else {
        formats.find(|format| !wgpu::TextureFormat::is_srgb(format))
    }
}

impl Compositor {
    /// Requests a new [`Compositor`] with the given [`Settings`].
    ///
    /// Returns `None` if no compatible graphics adapter could be found.
    pub async fn request<W: compositor::Window>(
        settings: Settings,
        compatible_window: Option<W>,
        shell: Shell,
    ) -> Result<Self, Error> {
        let instance = wgpu::util::new_instance_with_webgpu_detection(&wgpu::InstanceDescriptor {
            backends: settings.backends,
            flags: if cfg!(feature = "strict-assertions") {
                wgpu::InstanceFlags::debugging()
            } else {
                wgpu::InstanceFlags::empty()
            },
            ..Default::default()
        })
        .await;

        log::info!("{settings:#?}");

        #[cfg(not(target_arch = "wasm32"))]
        if log::max_level() >= log::LevelFilter::Info {
            let available_adapters: Vec<_> = instance
                .enumerate_adapters(settings.backends)
                .iter()
                .map(wgpu::Adapter::get_info)
                .collect();
            log::info!("Available adapters: {available_adapters:#?}");
        }

        #[allow(unsafe_code)]
        let compatible_surface =
            compatible_window.and_then(|window| instance.create_surface(window).ok());

        let adapter_options = wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::from_env()
                .unwrap_or(wgpu::PowerPreference::HighPerformance),
            compatible_surface: compatible_surface.as_ref(),
            force_fallback_adapter: false,
        };

        let adapter = instance
            .request_adapter(&adapter_options)
            .await
            .map_err(|_error| Error::NoAdapterFound(format!("{adapter_options:?}")))?;

        log::info!("Selected: {:#?}", adapter.get_info());

        let surface_format_mode = surface_format_mode();

        let (format, alpha_mode) = compatible_surface
            .as_ref()
            .and_then(|surface| {
                let capabilities = surface.get_capabilities(&adapter);

                let formats = capabilities.formats.iter().copied();

                log::info!("Available formats: {formats:#?}");

                let formats: Vec<wgpu::TextureFormat> = formats
                    .filter(|format| format.required_features() == wgpu::Features::empty())
                    .collect();

                // hyprnux patch — see `surface_format_mode`'s
                // doc and `PATCH.md`, "Surface format modes".
                let format = match surface_format_mode {
                    SurfaceFormatMode::Fp16 => default_format(formats.iter().copied()),
                    SurfaceFormatMode::EightBit => formats
                        .iter()
                        .copied()
                        .find(|format| {
                            matches!(
                                format,
                                wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
                            )
                        })
                        .or_else(|| {
                            log::warn!(
                                "8-bit surface format: surface offers no \
                                 Bgra8Unorm/Rgba8Unorm; falling back to the \
                                 upstream format selection"
                            );
                            default_format(formats.iter().copied())
                        }),
                    SurfaceFormatMode::TenBit => formats
                        .iter()
                        .copied()
                        .find(|format| *format == wgpu::TextureFormat::Rgb10a2Unorm)
                        .or_else(|| {
                            log::warn!(
                                "HYPRNUX_SURFACE_FORMAT=10bit: surface offers no \
                                 10-bit non-float, non-sRGB format (Rgb10a2Unorm); \
                                 falling back to an 8-bit non-sRGB format"
                            );
                            formats
                                .iter()
                                .copied()
                                .find(|format| {
                                    matches!(
                                        format,
                                        wgpu::TextureFormat::Bgra8Unorm
                                            | wgpu::TextureFormat::Rgba8Unorm
                                    )
                                })
                                .or_else(|| default_format(formats.iter().copied()))
                        }),
                };

                let format = format.or_else(|| {
                    log::warn!("No format found!");

                    capabilities.formats.first().copied()
                });

                let alpha_modes = capabilities.alpha_modes;

                log::info!("Available alpha modes: {alpha_modes:#?}");

                let preferred_alpha =
                    if alpha_modes.contains(&wgpu::CompositeAlphaMode::PostMultiplied) {
                        wgpu::CompositeAlphaMode::PostMultiplied
                    } else if alpha_modes.contains(&wgpu::CompositeAlphaMode::PreMultiplied) {
                        wgpu::CompositeAlphaMode::PreMultiplied
                    } else {
                        wgpu::CompositeAlphaMode::Auto
                    };

                format.zip(Some(preferred_alpha))
            })
            .ok_or(Error::IncompatibleSurface)?;

        // hyprnux patch: names which `HYPRNUX_SURFACE_FORMAT`
        // mode picked this format — see `surface_format_mode`'s doc.
        log::info!(
            "Selected format: {format:?} with alpha mode: {alpha_mode:?} \
             (surface format mode: {surface_format_mode:?})"
        );

        #[cfg(target_arch = "wasm32")]
        let limits = [wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits())];

        #[cfg(not(target_arch = "wasm32"))]
        let limits = [wgpu::Limits::default(), wgpu::Limits::downlevel_defaults()];

        let limits = limits.into_iter().map(|limits| wgpu::Limits {
            max_bind_groups: 2,
            max_non_sampler_bindings: 2048,
            ..limits
        });

        let mut errors = Vec::new();

        for required_limits in limits {
            let result = adapter
                .request_device(&wgpu::DeviceDescriptor {
                    label: Some("iced_wgpu::window::compositor device descriptor"),
                    required_features: wgpu::Features::empty(),
                    required_limits: required_limits.clone(),
                    memory_hints: wgpu::MemoryHints::MemoryUsage,
                    trace: wgpu::Trace::Off,
                    experimental_features: wgpu::ExperimentalFeatures::disabled(),
                })
                .await;

            match result {
                Ok((device, queue)) => {
                    // hyprnux patch: `Engine::new` now also takes (and
                    // stores) `instance`/`adapter` — cheap `Arc`-backed
                    // clones, not new GPU contexts — see `engine.rs`'s doc
                    // on those fields and `PATCH.md`.
                    let engine = Engine::new(
                        instance.clone(),
                        adapter.clone(),
                        device,
                        queue,
                        format,
                        settings.antialiasing,
                        shell,
                    );

                    return Ok(Compositor {
                        instance,
                        adapter,
                        format,
                        alpha_mode,
                        engine,
                        settings,
                    });
                }
                Err(error) => {
                    errors.push((required_limits, error));
                }
            }
        }

        Err(Error::RequestDeviceFailed(errors))
    }
}

/// Creates a [`Compositor`] with the given [`Settings`] and window.
pub async fn new<W: compositor::Window>(
    settings: Settings,
    compatible_window: W,
    shell: Shell,
) -> Result<Compositor, Error> {
    Compositor::request(settings, Some(compatible_window), shell).await
}

/// Presents the given primitives with the given [`Compositor`].
pub fn present(
    renderer: &mut Renderer,
    surface: &mut wgpu::Surface<'static>,
    viewport: &Viewport,
    background_color: Color,
    on_pre_present: impl FnOnce(),
) -> Result<(), compositor::SurfaceError> {
    match surface.get_current_texture() {
        Ok(frame) => {
            let view = &frame
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());

            // hyprnux patch: `Renderer::present` (unchanged signature) now
            // renders into its own offscreen `scene_target` internally
            // (which *can* declare `COPY_SRC`) instead of `view` directly,
            // then blits that onto `view` with an ordinary draw — see
            // `lib.rs`. No change needed here: `view` is still just the
            // final swapchain blit target.
            let _submission = renderer.present(
                Some(background_color),
                frame.texture.format(),
                view,
                viewport,
            );

            // Present the frame
            on_pre_present();
            frame.present();

            Ok(())
        }
        Err(error) => match error {
            wgpu::SurfaceError::Timeout => Err(compositor::SurfaceError::Timeout),
            wgpu::SurfaceError::Outdated => Err(compositor::SurfaceError::Outdated),
            wgpu::SurfaceError::Lost => Err(compositor::SurfaceError::Lost),
            wgpu::SurfaceError::OutOfMemory => Err(compositor::SurfaceError::OutOfMemory),
            wgpu::SurfaceError::Other => Err(compositor::SurfaceError::Other),
        },
    }
}

impl graphics::Compositor for Compositor {
    type Renderer = Renderer;
    type Surface = wgpu::Surface<'static>;

    async fn with_backend(
        settings: graphics::Settings,
        _display: impl compositor::Display,
        compatible_window: impl compositor::Window,
        shell: Shell,
        backend: Option<&str>,
    ) -> Result<Self, graphics::Error> {
        match backend {
            None | Some("wgpu") => {
                let mut settings = Settings::from(settings);

                if let Some(backends) = wgpu::Backends::from_env() {
                    settings.backends = backends;
                }

                if let Some(present_mode) = settings::present_mode_from_env() {
                    settings.present_mode = present_mode;
                }

                Ok(new(settings, compatible_window, shell).await?)
            }
            Some(backend) => Err(graphics::Error::GraphicsAdapterNotFound {
                backend: "wgpu",
                reason: error::Reason::DidNotMatch {
                    preferred_backend: backend.to_owned(),
                },
            }),
        }
    }

    fn create_renderer(&self) -> Self::Renderer {
        Renderer::new(
            self.engine.clone(),
            self.settings.default_font,
            self.settings.default_text_size,
        )
    }

    fn create_surface<W: compositor::Window>(
        &mut self,
        window: W,
        width: u32,
        height: u32,
    ) -> Self::Surface {
        let mut surface = self
            .instance
            .create_surface(window)
            .expect("Create surface");

        if width > 0 && height > 0 {
            self.configure_surface(&mut surface, width, height);
        }

        surface
    }

    fn configure_surface(&mut self, surface: &mut Self::Surface, width: u32, height: u32) {
        // hyprnux patch: earlier draft added `COPY_SRC` here so a custom
        // primitive could copy straight out of the swapchain texture. That
        // is NOT portable — confirmed on this machine's driver, which
        // reports `Surface::configure` capabilities of `COLOR_TARGET` only
        // ("Requested usage TextureUses(COPY_SRC | COLOR_TARGET) is not in
        // the list of supported usages: TextureUses(COLOR_TARGET)"), a hard
        // validation panic, not a soft fallback. The surface stays stock;
        // see `Renderer`'s offscreen `scene_target` + blit pass instead
        // (`lib.rs`), which is the actually-portable version of the same
        // idea — render the whole frame into an app-owned texture that
        // *can* declare `COPY_SRC`, then blit it onto the swapchain with an
        // ordinary textured-quad draw (`RENDER_ATTACHMENT` only, which every
        // backend already grants). See PATCH.md.
        surface.configure(
            &self.engine.device,
            &wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format: self.format,
                present_mode: self.settings.present_mode,
                width,
                height,
                alpha_mode: self.alpha_mode,
                view_formats: vec![],
                desired_maximum_frame_latency: 1,
            },
        );
    }

    fn information(&self) -> compositor::Information {
        let information = self.adapter.get_info();

        compositor::Information {
            adapter: information.name,
            backend: format!("{:?}", information.backend),
        }
    }

    fn present(
        &mut self,
        renderer: &mut Self::Renderer,
        surface: &mut Self::Surface,
        viewport: &Viewport,
        background_color: Color,
        on_pre_present: impl FnOnce(),
    ) -> Result<(), compositor::SurfaceError> {
        present(
            renderer,
            surface,
            viewport,
            background_color,
            on_pre_present,
        )
    }

    fn screenshot(
        &mut self,
        renderer: &mut Self::Renderer,
        viewport: &Viewport,
        background_color: Color,
    ) -> Vec<u8> {
        renderer.screenshot(viewport, background_color)
    }
}
