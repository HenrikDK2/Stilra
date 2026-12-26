//! Shared desktop paths, atomic writes, private sockets, random bytes and scaled timeouts.

mod atomic;
pub mod base64;
mod hex;
pub mod private_socket;
pub mod random;
pub mod sha256;
pub mod time;
pub mod xdg;

pub use atomic::{AtomicWrite, PreparedWrite};
pub use stilra_sys::device_number;
