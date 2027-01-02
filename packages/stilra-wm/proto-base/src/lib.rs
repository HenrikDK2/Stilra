//! Small protocol globals and their requests.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

#[macro_use]
extern crate wm_dispatch_base;

pub mod user_data {
    // Public so the compositor's input method requests can create keyboard grabs.
    wm_dispatch_base::user_data!(pub);
}
pub mod config {
    pub mod notice;
}
pub mod handlers {
    pub(crate) use wayland_protocols::xdg::shell::server::*;
    pub(crate) use wayland_server::protocol::*;
    pub(crate) use wayland_server::{
        Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum,
    };
    pub(crate) use wm_state::State;
    pub mod desktop {
        pub mod panel {
            pub mod flush;
            pub mod icons;
            pub mod keyboard;
            pub mod launch;
            pub mod primary;
            pub mod sketch;
        }
        pub mod trust;
    }
    pub mod output {
        pub mod drm_lease;
        pub mod output_power;
    }
    pub mod seat {
        pub mod cursor_shape;
        pub mod input_lock;
        pub mod input_method;
        pub mod pointer_gestures {
            pub mod protocol;
        }
        pub mod tablet;
    }
    pub mod session {
        pub mod idle_inhibit;
        pub mod idle_notify;
        pub mod lock_presented;
        pub mod system_bell;
    }
    pub mod shell {
        pub mod toplevel_icon;
        pub mod xwayland_shell;
    }
}
