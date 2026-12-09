//! The external provider protocol, version 1, of the Hyprnux settings
//! standard (spec §8.4, the provider protocol): what Settings
//! and an external provider say to each other on the provider's standard
//! input and output, one JSON object per line.
//!
//! - [`line`]: the framing: one object per line, at most [`MAX_LINE`]
//!   bytes ([`LineReader`], [`write_line`]);
//! - [`message`]: the requests ([`Call`], [`Request`]), the answers
//!   ([`Response`]), the handshake ([`Hello`]) and the results of each
//!   [`Op`], with the shape rules of the schema
//!   `provider-protocol-v1.schema.json`;
//! - [`bytes`]: file content as base64, `null` for a file that does not
//!   exist, at most [`MAX_FILE`] bytes;
//! - [`error`]: the error codes ([`ErrorCode`]), an error answer
//!   ([`WireError`]) and what breaks the protocol itself ([`Fault`]);
//! - [`serve`]: the provider side's loop, for a provider written in Rust;
//! - [`live`]: the minimal server of the live source capability (`live@1`,
//!   the standard's live source document): `hello`, `snapshot` and `invoke`, with
//!   the standard error codes ([`LiveHandler`], [`serve_live`]). It leaves
//!   the version 1 types above as they are.
//!
//! Nothing here starts a process, reads a file or a clock: Settings'
//! launcher (`provider_external`) owns the process, its environment and its
//! time limits, and hands this crate the pipes.

pub mod bytes;
pub mod error;
pub mod line;
pub mod live;
pub mod message;
pub mod serve;

pub use bytes::{decode_bytes, encode_bytes};
pub use error::{ErrorCode, Fault, WireError};
pub use line::{write_line, LineReader};
pub use live::{
    serve_live, Done, Invoke, LiveCode, LiveError, LiveHandler, Offer, Row, RowState, Snapshot,
    Text,
};
pub use message::{
    check_format, check_key, Accepted, Call, Choice, Edit, Hello, HelloRefusal, Incoming, Op,
    Request, Response,
};
pub use serve::{serve, Handler};

/// The protocol version this crate speaks: the `protocol` of a manifest's
/// `providers` entry, of `hello`'s `protocols` and of its result.
pub const PROTOCOL: u32 = 1;

/// The field every engine message carries, with [`PROTOCOL`] as its value.
pub const PROTOCOL_FIELD: &str = "hyprnuxProvider";

/// The longest line, in bytes, its `\n` left out (2 MiB).
pub const MAX_LINE: usize = 2 << 20;

/// The largest file content a message carries (1 MiB): a bigger file is
/// never sent, and a provider's bigger answer is refused.
pub const MAX_FILE: usize = 1 << 20;

/// The longest key, in bytes (spec 8.1).
pub const MAX_KEY: usize = 256;
