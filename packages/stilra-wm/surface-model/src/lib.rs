//! Surface-attached shell values the compositor state stores: toplevel icons and the
//! xdg-foreign registry, the configured-size state, the map log, the frame-callback cache,
//! the shell roles and how a surface is drawn. No `State`.

#![forbid(unsafe_code)]

pub mod foreign;
pub mod frame_callbacks;
pub mod icon;
pub mod layer_layout;
pub mod lock_surface;
pub mod look;
pub mod map_log;
pub mod regions;
pub mod roles;
pub mod size_sync;
