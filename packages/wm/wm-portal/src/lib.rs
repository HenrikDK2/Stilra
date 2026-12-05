//! `wm-portal`: xdg-desktop-portal backend for wm (decision 0004).
//!
//! D-Bus side of screen sharing: ScreenCast v6, Screenshot v3,
//! Request and Session objects, caller check, grants, PermissionStore cleanup,
//! session environment push, app scopes and the `--ensure` activation helper.
//! PipeWire production and the picker plug in behind `streams` and `picker`.
#![forbid(unsafe_code)]

mod bus;
pub mod capture;
mod ensure;
mod environment;
mod frontend;
pub mod grants;
pub mod picker;
mod pipewire;
mod portal;
mod protocol;
mod revoke;
pub mod scope;
mod screencast;
mod screenshot;
mod shortcuts;
mod slot;
mod stream;
pub mod streams;
mod systemd;
mod wm;

pub use ensure::ensure;
pub use portal::serve;
