//! `subsurface_probe` flags, parsed from `std::env::args()` before iced
//! runs — mirrors `examples/showcase/cli.rs`'s parse-before-run contract
//! (unknown flag/bad value → usage on stderr, `exit(2)`).
//!
//! ```text
//! cargo run --example subsurface_probe -- --animate --light
//! cargo run --example subsurface_probe -- --no-effect
//! ```

#[derive(Debug, Clone, Default)]
pub struct CliArgs {
    /// Drives the capsule back and forth on a slow sine, timed to the
    /// window's own frame subscription — see `main.rs`'s `Message::Frame`.
    pub animate: bool,
    /// Skips `ext_background_effect_v1` entirely, even when the
    /// compositor supports it — the control case, to compare "capsule
    /// chrome with real glass under it" against "capsule chrome alone".
    pub no_effect: bool,
    /// Light theme (dark is the default, matching the C reference
    /// client's `theme_make`).
    pub light: bool,
}

impl CliArgs {
    pub fn usage() -> &'static str {
        "usage: subsurface_probe [--animate] [--no-effect] [--light]"
    }

    /// Parses CLI flags. Returns `Err(message)` — never panics — on an
    /// unknown flag; the caller prints the message plus `usage()` and
    /// exits(2).
    pub fn parse(args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut out = Self::default();

        for flag in args {
            match flag.as_str() {
                "--animate" => out.animate = true,
                "--no-effect" => out.no_effect = true,
                "--light" => out.light = true,
                other => return Err(format!("error: unknown flag '{other}'")),
            }
        }

        Ok(out)
    }
}
