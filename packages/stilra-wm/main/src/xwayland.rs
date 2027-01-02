//! Xwayland lives in `wm-xwayland`; this module keeps the old paths and implements the
//! compositor side ([`XwmHost`] on `XwmState`), key and button routing to X windows.

pub use wm_xwayland::*;

pub(crate) mod buttons;
pub(crate) mod finish;
pub(crate) mod host;
pub(crate) mod interactive;
pub(crate) mod reconcile;
mod visibility;

#[cfg(feature = "unit-tests")]
pub use wm_seat_model::peer::Peer;
