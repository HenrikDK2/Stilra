//! Drag and drop, the data devices that start it and set the clipboard, and dragging a toplevel
//! along with its data.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

#![forbid(unsafe_code)]

#[macro_use]
extern crate wm_dispatch_base;

pub mod data_device;
pub mod dnd;
pub mod dnd_grab;
pub mod toplevel_drag;

wm_dispatch_base::user_data!(pub);

/// What the request handlers name.
mod prelude {
    pub(crate) use crate::Data;
    pub(crate) use wayland_server::protocol::*;
    pub(crate) use wayland_server::{DisplayHandle, Resource};
    pub(crate) use wm_state::State;
}
