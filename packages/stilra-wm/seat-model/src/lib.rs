//! Seat, window-drag, resize-axis, idle, client and cleanup values the compositor keeps. No `State`.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod client;
pub mod coalesce;
pub mod drag;
pub mod drag_press;
pub mod fixed_axis;
pub mod gestures;
pub mod grab;
pub mod handlers;
pub mod idle;
pub mod input_lock;
pub mod mimes;
pub mod peer;
pub mod pointer;
pub mod quiet;
pub mod recorder;
pub mod recovery;
pub mod session_lock;
pub mod session_state;
pub mod sources;
pub mod tablet;
