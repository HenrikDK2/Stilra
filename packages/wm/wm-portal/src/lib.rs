//! `wm-portal`: xdg-desktop-portal backend for wm (decision 0004).
//!
//! D-Bus side of screen sharing: ScreenCast v6, Screenshot v3,
//! Request and Session objects, caller check, grants, PermissionStore cleanup,
//! session environment push, app scopes and the `--ensure` activation helper.
//! PipeWire production and the picker plug in behind `streams` and `picker`.
#![forbid(unsafe_code)]

#[path = "dbus/bus.rs"]
mod bus;
#[path = "capture/messages.rs"]
pub mod capture;
#[path = "session/ensure.rs"]
mod ensure;
#[path = "session/environment.rs"]
mod environment;
#[path = "dbus/frontend.rs"]
mod frontend;
#[path = "permissions/grants.rs"]
pub mod grants;
pub mod picker;
#[path = "capture/pipewire/mod.rs"]
mod pipewire;
#[path = "dbus/portal.rs"]
mod portal;
#[path = "compositor/protocol.rs"]
mod protocol;
#[path = "permissions/revoke.rs"]
mod revoke;
#[path = "session/scope.rs"]
pub mod scope;
mod screencast;
mod screenshot;
mod shortcuts;
#[path = "capture/slot.rs"]
mod slot;
#[path = "capture/stream/mod.rs"]
mod stream;
#[path = "capture/streams.rs"]
pub mod streams;
#[path = "session/systemd.rs"]
mod systemd;
#[path = "compositor/wm.rs"]
mod wm;

pub use ensure::ensure;
pub use portal::serve;
