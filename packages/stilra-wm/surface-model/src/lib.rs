//! Surface-attached shell values the compositor state stores: toplevel icons and the
//! xdg-foreign registry and the configured-size state. No `State`.

#![forbid(unsafe_code)]

pub mod foreign;
pub mod icon;
pub mod size_sync;
