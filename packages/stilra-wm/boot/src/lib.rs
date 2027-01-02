//! What the compositor does before it has any state: its command line and the one
//! capability it holds while it opens the render device.

#![forbid(unsafe_code)]

pub mod args;
pub mod privilege;
