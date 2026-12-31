//! Shared desktop paths, atomic writes, private sockets, random bytes, program names and
//! scaled timeouts.

mod atomic;
pub mod base64;
mod hex;
pub mod private_socket;
pub mod programs;
pub mod random;
pub mod sha256;
mod stack_buf;
pub mod time;
pub mod xdg;

pub use atomic::{AtomicWrite, PreparedWrite};
pub use stack_buf::StackBuf;
pub use stilra_sys::device_number;
