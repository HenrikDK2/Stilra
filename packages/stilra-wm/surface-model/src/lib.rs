//! Surface-attached shell values the compositor state stores: toplevel icons and the
//! xdg-foreign registry, the configured-size state and the map log. No `State`.

#![forbid(unsafe_code)]

pub mod foreign;
pub mod icon;
pub mod map_log;
pub mod size_sync;
