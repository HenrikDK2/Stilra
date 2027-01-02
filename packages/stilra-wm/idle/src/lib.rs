//! The idle policy over `State`: deadlines of stages and client notifications, what each
//! built-in stage does and power supply events.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
mod battery;
pub mod evaluate;
pub mod stages;
pub mod supply;
