//! The life of clients, surfaces and the session on the compositor state: cleanup and roles,
//! the work of each loop pass, session lock, the shell roles, the virtual input devices and the
//! workspace and panel requests.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

#[macro_use]
extern crate wm_dispatch_base;

pub mod cleanup;
pub mod hooks;
pub mod input_method;
pub mod layer_shell;
pub mod panel_requests;
pub mod pass;
pub mod role;
pub mod seat;
pub mod session_lock;
pub mod surface;
pub mod virtual_keyboard;
pub mod virtual_pointer;
pub mod workspace;
pub mod xdg_shell;

wm_dispatch_base::user_data!(pub);

/// What every protocol module names.
mod prelude {
    pub(crate) use crate::Data;
    pub(crate) use wayland_protocols::xdg::shell::server::*;
    pub(crate) use wayland_protocols_misc::zwp_virtual_keyboard_v1::server::*;
    pub(crate) use wayland_protocols_wlr::layer_shell::v1::server::*;
    pub(crate) use wayland_server::protocol::*;
    pub(crate) use wayland_server::{
        Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum,
    };
    pub(crate) use wm_state::State;
}
