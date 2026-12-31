//! PipeWire production of the portal's screen shares: one wm capture session
//! and one client node per ScreenCast session.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

#[doc(hidden)]
pub mod bench_api;
mod stream;
pub mod streams;

pub use stream::{FIRST_TOKEN, resolve};
