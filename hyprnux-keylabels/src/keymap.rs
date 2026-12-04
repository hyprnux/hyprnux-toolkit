//! [`Keymap`]: a small safe wrapper over the libxkbcommon calls the labels
//! need, through `xkbcommon-dl` (the library is opened at run time).
//!
//! Every pointer handed to libxkbcommon is either one it returned (the
//! context, the keymap, never null once checked) or a `CString` / local that
//! outlives the call. The keymap is immutable once compiled; it is only read.

use std::ffi::CString;
use std::fmt;
use std::ptr::{self, NonNull};

use xkbcommon_dl::{
    xkb_context_flags, xkb_keymap, xkb_keymap_compile_flags, xkb_keysym_flags, xkb_log_level,
    xkb_rule_names, xkbcommon_option, XkbCommon,
};

use crate::keycap::{self, Keycap};
use crate::label::{self, Level};
use crate::{Error, KbNames};

/// The rules every keymap is compiled with, as Hyprland's.
pub const RULES: &str = "evdev";

/// A keymap compiled from [`KbNames`], read at its first layout (group 0),
/// the one Hyprland matches binds against.
///
/// Compiling one takes milliseconds: keep it, keyed by its [`KbNames`], and
/// compile again only when those change, never while drawing.
pub struct Keymap {
    lib: &'static XkbCommon,
    keymap: NonNull<xkb_keymap>,
    names: KbNames,
}

// SAFETY: the keymap holds the only reference to its own private context and
// is never mutated after compiling; libxkbcommon objects may be used from any
// one thread at a time, and moving the owner moves that thread. `Keymap` is
// not `Sync`, so two threads never use it at once.
unsafe impl Send for Keymap {}

impl Keymap {
    /// Compiles the keymap for `names` (rules `evdev`).
    ///
    /// The environment's `XKB_DEFAULT_*` variables are ignored, so an empty
    /// model or variant means libxkbcommon's built-in default, the same on
    /// every computer. libxkbcommon's log is lowered once the context exists,
    /// so a compile failure shows only as the returned error.
    ///
    /// Errors: [`Error::LibraryMissing`] without libxkbcommon,
    /// [`Error::NulInName`], [`Error::Context`], and [`Error::Compile`] for
    /// names xkeyboard-config doesn't know (or when it isn't installed).
    pub fn new(names: &KbNames) -> Result<Keymap, Error> {
        let lib = xkbcommon_option().ok_or(Error::LibraryMissing)?;
        let c_string = |s: &str| CString::new(s).map_err(|_| Error::NulInName(s.to_string()));
        let rules = c_string(RULES)?;
        let model = c_string(&names.model)?;
        let layout = c_string(&names.layout)?;
        let variant = c_string(&names.variant)?;
        let options = c_string(&names.options)?;

        // SAFETY: takes no pointer; the result is checked for null below.
        let context =
            unsafe { (lib.xkb_context_new)(xkb_context_flags::XKB_CONTEXT_NO_ENVIRONMENT_NAMES) };
        if context.is_null() {
            return Err(Error::Context);
        }
        // SAFETY: `context` is the live, non-null context just created.
        unsafe { (lib.xkb_context_set_log_level)(context, xkb_log_level::XKB_LOG_LEVEL_CRITICAL) };

        let rule_names = xkb_rule_names {
            rules: rules.as_ptr(),
            model: model.as_ptr(),
            layout: layout.as_ptr(),
            variant: variant.as_ptr(),
            options: options.as_ptr(),
        };
        // SAFETY: `context` is live; `rule_names` and the five C strings it
        // points to outlive the call, which copies what it keeps.
        let keymap = unsafe {
            (lib.xkb_keymap_new_from_names)(
                context,
                &rule_names,
                xkb_keymap_compile_flags::XKB_KEYMAP_COMPILE_NO_FLAGS,
            )
        };
        // SAFETY: `context` is live and this is our only reference to drop: a
        // compiled keymap holds its own, so the context lives on with it.
        unsafe { (lib.xkb_context_unref)(context) };

        let keymap = NonNull::new(keymap).ok_or_else(|| Error::Compile(names.clone()))?;
        Ok(Keymap {
            lib,
            keymap,
            names: names.clone(),
        })
    }

    /// The names this keymap was compiled from.
    pub fn names(&self) -> &KbNames {
        &self.names
    }

    /// What to show for the physical key `code` (an xkb keycode, the `NN` of
    /// a `code:NN` bind: the evdev code + 8). See the crate docs for the
    /// rule; never empty, `code:NN` as the last resort.
    pub fn label(&self, code: u32) -> String {
        label::choose(code, self.level(code, 0), self.level(code, 1))
    }

    /// What the physical key `code` prints alone and with Shift, in layout
    /// 0, as a keycap shows it ([`Keycap`]): unlike [`Self::label`], no
    /// digit rule (AZERTY's first key is `&` with `1` shifted) and a letter
    /// once, in upper case.
    pub fn keycap(&self, code: u32) -> Keycap {
        keycap::choose(self.level(code, 0), self.level(code, 1))
    }

    /// The name of the keysym `code` gives at level 1 of layout 0, as a
    /// Hyprland bind spells its key (`slash`, `1`, `v`, `dead_circumflex`):
    /// the name a bind written with a key name needs, in this layout, to
    /// fire on this physical key. Hyprland compares names case-insensitively,
    /// so `v` here is the key of `SUPER + V`.
    ///
    /// Unlike [`Self::label`] there is no digit rule, no upper case and no
    /// dead-key spacing character: on AZERTY, code 10 is `ampersand`.
    /// `None` when the key has no keysym at level 1.
    pub fn level1_keysym_name(&self, code: u32) -> Option<String> {
        let keysym = self.level(code, 0)?.keysym;
        // The longest keysym name libxkbcommon knows is under 40 bytes.
        let mut buffer = [0u8; 64];
        // SAFETY: a pure function of the keysym value that writes at most
        // `buffer.len()` bytes, NUL included, into the live local buffer.
        let written = unsafe {
            (self.lib.xkb_keysym_get_name)(keysym, buffer.as_mut_ptr().cast(), buffer.len())
        };
        // Negative: no such keysym. `buffer.len()` or more: the name was cut.
        let written = usize::try_from(written)
            .ok()
            .filter(|&n| n < buffer.len())?;
        std::str::from_utf8(&buffer[..written])
            .ok()
            .filter(|name| !name.is_empty())
            .map(str::to_string)
    }

    /// The first keysym of `code` at `level` (0-based) of layout 0, with the
    /// character it types, if any.
    fn level(&self, code: u32, level: u32) -> Option<Level> {
        let mut syms: *const u32 = ptr::null();
        // SAFETY: the keymap is live; `syms` is a valid out-pointer, which
        // libxkbcommon points at an array of the returned length that lives
        // as long as the keymap.
        let count = unsafe {
            (self.lib.xkb_keymap_key_get_syms_by_level)(
                self.keymap.as_ptr(),
                code,
                0,
                level,
                &mut syms,
            )
        };
        if count < 1 || syms.is_null() {
            return None;
        }
        // SAFETY: `syms` holds `count` ≥ 1 keysyms (checked just above).
        let keysym = unsafe { *syms };
        // SAFETY: a pure function of the keysym value.
        let utf32 = unsafe { (self.lib.xkb_keysym_to_utf32)(keysym) };
        Some(Level {
            keysym,
            ch: char::from_u32(utf32).filter(|_| utf32 != 0),
        })
    }
}

/// The keysym a bind's key name stands for, read as Hyprland reads it
/// (`xkb_keysym_from_name`, case-insensitive): `quoteright` and
/// `apostrophe` are one keysym, and so are `V` and `v`. `None` without
/// libxkbcommon, for a name with a NUL, and for one xkb doesn't know.
pub fn keysym_from_name(name: &str) -> Option<u32> {
    let lib = xkbcommon_option()?;
    let name = CString::new(name).ok()?;
    // SAFETY: a pure lookup that reads the NUL-terminated `name`, which
    // outlives the call.
    let keysym = unsafe {
        (lib.xkb_keysym_from_name)(name.as_ptr(), xkb_keysym_flags::XKB_KEYSYM_CASE_INSENSITIVE)
    };
    // 0 is `XKB_KEY_NoSymbol`: no such name.
    (keysym != 0).then_some(keysym)
}

impl Drop for Keymap {
    fn drop(&mut self) {
        // SAFETY: the keymap is live and this is the reference `new` got.
        unsafe { (self.lib.xkb_keymap_unref)(self.keymap.as_ptr()) };
    }
}

impl fmt::Debug for Keymap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Keymap")
            .field("names", &self.names)
            .finish_non_exhaustive()
    }
}
