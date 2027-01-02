//! Greeter handoff, scheduling and idle values of the compositor main loop,
//! and the fixed sign-in log messages.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

#![forbid(unsafe_code)]

pub mod greeter;
pub mod idle;
pub mod latency;
pub mod sign_in;
