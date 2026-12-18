//! Minimal D-Bus client and object server over nonblocking Unix sockets.

#![forbid(unsafe_code)]

mod address;
mod bus_endpoint;
mod connection;
mod decode;
mod encode;
mod introspect;
mod message;
mod names;
pub mod notification;
#[cfg(feature = "object-manager")]
pub mod object_manager;
mod owner;
mod proxy;
mod realtime;
mod reconnecting_bus;
mod reply_bus;
mod reply_wait;
mod sensitive;
mod server;
mod service;
mod session_instance;
mod source;
mod types;

#[cfg(feature = "test-support")]
pub mod testing;

pub use bus_endpoint::BusEndpoint;
pub use connection::Connection;
pub use message::{Kind, Message};
pub use owner::{ALLOW_REPLACEMENT, DO_NOT_QUEUE, REPLACE_EXISTING};
pub use owner::{NameWatch, OwnedName, OwnerChange, Ownership};
pub use owner::{own_name, owner_changed_rule};
pub use proxy::Proxy;
pub use realtime::LatencyPriority;
pub use reconnecting_bus::{BusReady, ReconnectingBus};
pub use reply_bus::{ReplyBus, ReplyTracker};
pub use reply_wait::wait_reply;
pub use server::{Interface, MethodError, ObjectServer};
pub use service::{ConnectService, Service, ServiceBus, ServiceSource};
pub use session_instance::{SessionInstance, SessionLaunch};
pub use source::BusSource;
pub use types::{DictSv, Type, Value};

use std::io::{Error, ErrorKind};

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

/// Error for a service whose D-Bus peer is not connected.
pub fn unavailable() -> Error {
    Error::new(ErrorKind::NotConnected, "service unavailable")
}

fn invalid() -> Error {
    Error::new(ErrorKind::InvalidData, "invalid D-Bus message")
}
