//! Minimal D-Bus client and object server over nonblocking Unix sockets.

#![forbid(unsafe_code)]

mod address;
mod bus_endpoint;
mod connection;
mod introspect;
pub mod notification;
#[cfg(feature = "object-manager")]
pub mod object_manager;
mod owner;
mod proxy;
mod realtime;
mod reconnecting_bus;
mod reply_bus;
mod reply_wait;
mod server;
mod service;
mod session_instance;
mod source;

#[cfg(feature = "test-support")]
pub mod testing;

pub use bus_endpoint::BusEndpoint;
pub use connection::Connection;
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
pub use stilra_dbus_wire::{DictSv, Kind, Message, Type, Value};
use stilra_dbus_wire::{invalid, message, types};

use std::io::{Error, ErrorKind};

/// Error for a service whose D-Bus peer is not connected.
pub fn unavailable() -> Error {
    Error::new(ErrorKind::NotConnected, "service unavailable")
}
