//! The compositor's in-process test support that needs no compositor state: a Wayland
//! client on one end of a socket pair and the process's virtual clock. Only test and bench
//! builds of `stilra-wm` link it.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod client;
pub mod clipboard;
pub mod clock;
pub mod wayland;
