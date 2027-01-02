//! What every handler crate shares, above `State`: pending-state marking, the dispatch macros, the
//! sandbox listeners that decide who sees the session-wide globals, the output globals and what a
//! change of the output set does.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

#[macro_use]
mod macros;

pub mod output_cycle;
pub mod output_globals;
pub mod pending;
pub mod security_context;
mod user_data {
    crate::user_data!();
}

pub use wm_state::State;
