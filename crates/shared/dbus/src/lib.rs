#![forbid(unsafe_code)]
mod address;
mod connection;
mod decode;
mod encode;
mod introspect;
mod message;
mod names;
mod server;
mod types;
pub use connection::Connection;
pub use message::{Kind, Message};
pub use server::{Interface, MethodError, ObjectServer};
use std::io::{Error, ErrorKind};
pub use types::{Type, Value};
fn invalid() -> Error {
    Error::new(ErrorKind::InvalidData, "invalid D-Bus message")
}
