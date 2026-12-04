//! In-house PipeWire client codec and client-node state machine.
//!
//! Pure library: no sockets, no file descriptors, no syscalls. Callers own
//! all I/O, receive fds, map memory and signal eventfds; this crate turns
//! decoded daemon messages into commands and encodes replies.
//!
//! Pinned against PipeWire 1.6.11 (see `abi`).
#![forbid(unsafe_code)]

pub mod abi;
pub mod activation;
mod error;
pub mod frame;
pub mod meta;
pub mod node;
pub mod pod;
pub mod protocol;
pub mod shm;

pub use error::{Error, Result};
