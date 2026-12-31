//! Which monitors light up and on what hardware ([`heads`]), what is remembered about each
//! ([`persist`]) and the mode arithmetic both sides of planning use ([`mode`]).

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod heads;
pub mod mode;
pub mod persist;
