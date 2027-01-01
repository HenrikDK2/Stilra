//! Xwayland lives in `wm-xwayland`; this module keeps the old paths and implements the
//! compositor side ([`XwmHost`] on `XwmState`), key and button routing to X windows.

pub use wm_xwayland::*;

pub(crate) mod buttons;
mod host;
#[cfg(feature = "testing")]
pub(crate) use host::GLAMOR_STUB;
pub(crate) mod interactive;
pub(crate) mod keys;
pub(crate) mod reconcile;
mod visibility;

pub(crate) use host::XwmState;
pub use host::launch;
pub use wm_seat_model::peer::Peer;
