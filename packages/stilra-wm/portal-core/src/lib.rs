//! What the portal's crates share: the private wm connection and its capture
//! messages, the session bus reply bookkeeping and the state-file format.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod bus;
pub mod capture;
pub mod compositor;
pub mod reply;
pub mod state_file;

pub const OBJECT_PATH: &str = "/org/freedesktop/portal/desktop";
