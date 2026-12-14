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

/// Array elements one message may decode. Each element is a 32-byte `Value`, so
/// this bounds decoded memory (about 64 MiB) whatever the wire size; it admits
/// a 2 MiB `ay` such as an icon or notification image.
const MAX_DECODED_ITEMS: usize = 1 << 21;

/// Largest whole message in bytes the D-Bus specification allows (128 MiB).
const MAX_MESSAGE_SIZE: usize = 1 << 27;

/// Longest bus name, interface, member, or signature in bytes.
const MAX_NAME_LENGTH: usize = 255;

fn invalid() -> Error {
    Error::new(ErrorKind::InvalidData, "invalid D-Bus message")
}
