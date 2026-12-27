//! PipeWire native messages, activation clocks and shared I/O buffers.
#![forbid(unsafe_code)]
mod error;
pub use error::{Error, Result};
pub mod abi;
pub mod activation;
pub mod frame;
pub mod meta;
pub mod pod;
pub mod protocol;
pub mod shm;
