//! Pointing devices: decoders and settings live in `wm_input::devices`; their
//! events reach `State` through `apply`; `source` feeds fake devices to flows.

mod apply;
mod lifecycle;
pub(crate) mod source;
pub(crate) mod touch;

pub(crate) use wm_input::devices::*;
