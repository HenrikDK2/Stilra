//! D-Bus value types, message framing, encoding and decoding.
#![forbid(unsafe_code)]
use std::io::{Error, ErrorKind};

mod decode;
mod encode;
pub mod message;
mod names;
mod sensitive;
pub mod types;

pub use message::{Kind, Message};
pub use types::{DictSv, Type, Value};

/// Upper bound on container nesting while encoding or decoding a value.
const MAX_VALUE_DEPTH: usize = 64;

/// Largest array payload in bytes the D-Bus specification allows (64 MiB).
const MAX_ARRAY_SIZE: usize = 1 << 26;

/// Decode budget of one message in units of about one decoded `Value` (48
/// bytes). Every decoded value costs one unit and every array its element
/// type's node count, so this bounds decoded memory (about 48 MiB, with growth
/// slack under 100 MiB) whatever the wire size. A packed byte array costs one
/// unit per `PACKED_BYTES_PER_UNIT` bytes: up to 32 MiB of `ay`, such as an icon
/// or notification image. An unpacked one costs a unit per byte (1 MiB).
const MAX_DECODED_ITEMS: usize = 1 << 20;

/// Budget for each header field, which is dropped before the next is read.
const MAX_HEADER_FIELD_ITEMS: usize = 1 << 12;

/// Packed `ay` bytes charged as one decode unit.
const PACKED_BYTES_PER_UNIT: usize = 32;

/// Largest whole message in bytes the D-Bus specification allows (128 MiB).
const MAX_MESSAGE_SIZE: usize = 1 << 27;

/// Longest bus name, interface, member, or signature in bytes.
const MAX_NAME_LENGTH: usize = 255;

pub fn invalid() -> Error {
    Error::new(ErrorKind::InvalidData, "invalid D-Bus message")
}
