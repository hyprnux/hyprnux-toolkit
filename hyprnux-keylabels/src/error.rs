//! The one error type of the crate.

use std::fmt;

use crate::KbNames;

/// Why a [`Keymap`](crate::Keymap) or a [`KbNames`] couldn't be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// `libxkbcommon.so.0` (or `libxkbcommon.so`) couldn't be opened.
    LibraryMissing,
    /// A name holds a NUL byte, which no C string can carry.
    NulInName(String),
    /// libxkbcommon couldn't make a context (out of memory, or no include
    /// path at all).
    Context,
    /// libxkbcommon couldn't compile these names: an unknown layout,
    /// variant, model or option, or xkeyboard-config isn't installed.
    Compile(KbNames),
    /// A `hyprctl getoption <option> -j` answer that isn't JSON with a `str`
    /// field (an unknown option, or one that isn't a string).
    Getoption {
        /// The option the answer was for (`input:kb_layout`).
        option: &'static str,
        /// The answer as given.
        answer: String,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::LibraryMissing => f.write_str("libxkbcommon couldn't be loaded"),
            Error::NulInName(name) => write!(f, "keyboard name {name:?} holds a NUL byte"),
            Error::Context => f.write_str("libxkbcommon couldn't create a context"),
            Error::Compile(names) => write!(
                f,
                "libxkbcommon couldn't compile the keymap (layout {:?}, variant {:?}, model {:?}, options {:?})",
                names.layout, names.variant, names.model, names.options
            ),
            Error::Getoption { option, answer } => {
                write!(f, "unexpected getoption answer for {option}: {answer:?}")
            }
        }
    }
}

impl std::error::Error for Error {}
