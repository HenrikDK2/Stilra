//! Lives in `wm_capture_ops::share::picker`; its tests need the whole compositor.
#[cfg(feature = "unit-tests")]
pub(crate) use wm_capture_ops::share::picker::*;

#[cfg(feature = "unit-tests")]
use crate::state::State;
#[cfg(feature = "unit-tests")]
use wayland_server::Resource;

#[cfg(feature = "unit-tests")]
mod tests;
