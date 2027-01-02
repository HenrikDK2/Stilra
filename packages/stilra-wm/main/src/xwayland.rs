//! Xwayland lives in `wm-xwayland` and its compositor side in `wm-xwayland-ops`; this
//! module keeps the old paths.

pub use wm_xwayland::*;

pub(crate) use wm_xwayland_ops::host;
