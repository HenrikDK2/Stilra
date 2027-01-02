#[cfg(feature = "unit-tests")]
use wayland_server::Resource;
#[cfg(feature = "unit-tests")]
use wm_core::pixels::PixelStorage;
pub(crate) use wm_lifecycle::cleanup::*;
#[cfg(feature = "unit-tests")]
use wm_state::State;

#[cfg(feature = "unit-tests")]
mod lifecycle_tests;
pub(crate) mod quiet;
#[cfg(feature = "unit-tests")]
mod tests;
