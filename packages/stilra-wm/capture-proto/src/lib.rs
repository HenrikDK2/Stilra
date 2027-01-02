//! Screen capture protocols on the compositor state: ext image capture, wlr screencopy and the
//! portal's private share protocol.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

#[macro_use]
extern crate wm_dispatch_base;

pub mod image_capture_source;
pub mod image_copy_capture;
pub mod share;
pub mod share_launcher;
pub mod wlr_screencopy;

wm_dispatch_base::user_data!(pub);

/// What every protocol module names.
mod prelude {
    pub(crate) use crate::Data;
    pub(crate) use wayland_server::protocol::*;
    pub(crate) use wayland_server::{
        Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum,
    };
    pub(crate) use wm_state::State;
}

/// Creates the capture globals.
pub fn register(display: &wayland_server::DisplayHandle) {
    image_capture_source::register(display);
    image_copy_capture::register(display);
    wlr_screencopy::register(display);
    share::register(display);
    share_launcher::register(display);
}
