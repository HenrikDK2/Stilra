//! Xwayland lives in `wm-xwayland`; this module keeps the old paths and implements the
//! compositor side is in `wm-xwayland-ops`.

pub use wm_xwayland::*;

pub(crate) mod buttons;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_xwayland_ops::finish;
pub(crate) use wm_xwayland_ops::host;
mod visibility;

#[cfg(feature = "unit-tests")]
pub use wm_seat_model::peer::Peer;
