//! Shared desktop paths, atomic writes, private sockets, random bytes and scaled timeouts.

mod atomic;
pub mod private_socket;
pub mod random;
pub mod time;
pub mod xdg;

pub use atomic::{AtomicWrite, PreparedWrite};
