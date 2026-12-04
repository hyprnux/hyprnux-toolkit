//! Pure appearance model for Hyprnux: the `Appearance` struct, its
//! `appearance.json` five-tier cascade, day/night theme resolution, and the
//! glass data model — everything `hyprnux-ui` needs to know about
//! desktop-wide appearance that has nothing to do with `iced` or any other
//! UI toolkit.
//!
//! **This crate never touches `iced`, never renders anything, and never
//! depends on a windowing/rendering stack.** It exists so tools other than
//! `hyprnux-ui`'s own GUI consumers — a future portal daemon, a CLI, a
//! headless config validator — can read/write the same `appearance.json`
//! cascade and resolve the same glass looks without pulling in `iced`,
//! `wgpu`, or Wayland client bindings. `hyprnux-ui` depends on this crate by
//! path and re-exports everything below under its own `appearance`/`glass`
//! module paths (see that crate's `src/lib.rs` and `src/appearance.rs`), so
//! its consumers reach them through those paths.
//!
//! ## What `hyprnux-ui` keeps
//!
//! Anything that returns an `iced` type, touches a live subscription, or
//! shells out to another GUI binary lives in `hyprnux-ui` itself:
//! `appearance::watch` (the inotify-driven `iced::Subscription`),
//! `appearance::system_theme` (the day/night `iced::Subscription`, built on
//! this crate's own [`appearance::daynight`]), `appearance::palette` (reads
//! `hyprnux-palette`'s output, `iced::Color`-typed), and
//! `tokens::accent`/`appearance::palette` color math. [`appearance::Appearance`]
//! carries a `palette` slot for exactly that reason: it's generic over the
//! palette type (`Appearance<Palette = ()>`), so this crate never needs to
//! know `hyprnux-ui`'s `iced::Color`-based `Palette` shape at all — see that
//! struct's own doc and [`appearance::Appearance::with_palette`].
//!
//! ## Modules
//!
//! - [`appearance`] — the `Appearance` model, its plain sub-types
//!   (`ThemeMode`, `FontPrefs`, `BackgroundMode`, …), the five enums it
//!   shares with `hyprnux-ui`'s own component/token types
//!   (`NavStyle`/`ShellComposition`/`ChromeStyle`/`ChromeVisibility`/
//!   `TextLegibility`), the [`appearance::cascade`] five-tier merge, and the
//!   pure [`appearance::daynight`] sun/schedule computation.
//! - [`glass`] — the glass data model (`Material`/`Role`/`LooksConfig`) and
//!   its pure resolution of each slot's look, the menu and the dialog into a
//!   `FlatMaterial`.
//! - [`color`] — the plain [`color::Rgba`] color type, the
//!   accent-derivation math ([`color::accent`]), and the generic semantic
//!   color palette + its pure resolution ([`color::semantic`]), plus
//!   [`appearance::palette`]'s data model, so a non-`iced` tool can compute
//!   the exact same colors as `hyprnux-ui`.
//! - [`surface`] — the surface material model (tier alphas, opaque floors,
//!   glass tint, "Solid color" stepping), so third-party themes get the
//!   exact same surfaces as every app; [`radii`] likewise.
//! - [`file_watch`] — the inotify watch over files whose folders may not
//!   exist yet, shared by every reader of these files.
//! - [`fs`] — the atomic file write shared by every writer of these files.
//! - `testing` (feature `test-support`, dev-dependencies only) — a test's
//!   own scratch folder, and writes whose close event can't reach a watch
//!   test late.
//! - `test_data` (feature `test-data`, dev-dependencies only) — the path of
//!   this crate's sources, for other crates' scans of their code.

#![cfg_attr(windows, forbid(unsafe_code))]

pub mod appearance;
pub mod button;
pub mod color;
#[cfg(target_os = "linux")]
pub mod file_watch;
pub mod fs;
pub mod glass;
pub mod radii;
pub mod surface;
#[cfg(feature = "test-data")]
pub mod test_data;
#[cfg(all(any(test, feature = "test-support"), target_os = "linux"))]
pub mod testing;
pub mod xdg;
