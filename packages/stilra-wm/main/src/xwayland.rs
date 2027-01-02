//! Xwayland lives in `wm-xwayland`; this module keeps the old paths and implements the
//! compositor side is in `wm-xwayland-ops`.

pub use wm_xwayland::*;

pub(crate) use wm_xwayland_ops::host;
