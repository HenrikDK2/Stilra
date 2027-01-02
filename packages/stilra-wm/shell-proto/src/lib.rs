//! Shell protocols on the compositor state: toplevels and their decorations, dialogs, tags and
//! exported handles, popup placement, and the lists other clients watch and drive windows through.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

#[macro_use]
extern crate wm_dispatch_base;

pub mod activation;
pub mod decoration;
pub mod foreign_toplevel;
pub mod foreign_toplevel_list;
pub mod peek;
pub mod popup;
pub mod positioner;
pub mod toplevel;
pub mod toplevel_tag;
pub mod xdg_dialog;
pub mod xdg_foreign;

wm_dispatch_base::user_data!(pub);

/// What every protocol module names.
mod prelude {
    pub(crate) use crate::Data;
    pub(crate) use wayland_protocols::xdg::decoration::zv1::server::*;
    pub(crate) use wayland_protocols::xdg::shell::server::*;
    pub(crate) use wayland_server::protocol::*;
    pub(crate) use wayland_server::{
        Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
    };
    pub(crate) use wm_state::State;
}
