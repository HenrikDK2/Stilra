//! The lowest behaviour over `State`: diagnostics, storage tracing, idle blanking, the notice
//! banner and the Wayland socket.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod diagnostics {
    pub mod frames;
    pub mod log;
    pub mod mapping;
}
pub mod idle {
    pub mod blank;
    pub mod logind;
    pub mod veil;
}
pub mod profile {
    pub mod motion;
    pub mod pixels;
    pub mod storage;
    pub mod surfaces;
}
pub mod session {
    pub mod notice;
    pub mod socket;
}
pub mod dumps;
pub mod pixels;
pub mod trace;
