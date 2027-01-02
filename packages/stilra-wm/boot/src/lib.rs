//! What the compositor does before it has any state: its command line, the one capability it
//! holds while it opens the render device, and the wait for a display.

#![forbid(unsafe_code)]

pub mod args;
pub mod config_load;
pub mod config_source;
pub mod privilege;
pub mod startup;
