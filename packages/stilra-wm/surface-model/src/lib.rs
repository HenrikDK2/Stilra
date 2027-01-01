//! Surface-attached shell values the compositor state stores: toplevel icons and the
//! xdg-foreign registry, the configured-size state, the map log and the frame-callback cache. No `State`.

#![forbid(unsafe_code)]

pub mod foreign;
pub mod frame_callbacks;
pub mod icon;
pub mod map_log;
pub mod size_sync;
