//! Seat, window-drag, resize-axis, idle, client and cleanup values the compositor keeps. No `State`.

#![forbid(unsafe_code)]

pub mod client;
pub mod coalesce;
pub mod drag;
pub mod fixed_axis;
pub mod idle;
pub mod input_lock;
pub mod mimes;
pub mod peer;
pub mod quiet;
pub mod recovery;
pub mod session_lock;
pub mod session_state;
