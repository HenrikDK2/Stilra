//! In-house PipeWire client codec and client-node state machine.
//!
//! The codec and state machine are independent of I/O. The optional
//! `node-link` feature also drives a node over a daemon socket.
//!
//! Pinned against PipeWire 1.6.11 (see `abi`).
#![forbid(unsafe_code)]

#[cfg(feature = "node-link")]
pub mod link;
pub mod meta;
pub mod node;

pub use stilra_pipewire_codec::{Error, Result, abi, activation, frame, pod, protocol, shm};
