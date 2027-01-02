//! Lives in `wm_gpu_frame`; tests that need the whole compositor stay here.

#[cfg(feature = "unit-tests")]
use super::State;
#[cfg(feature = "unit-tests")]
use wayland_server::Resource;
#[cfg(feature = "unit-tests")]
use wayland_server::protocol::wl_buffer::WlBuffer;
#[cfg(feature = "unit-tests")]
use wm_buffer::shm::Buffer;
#[cfg(feature = "unit-tests")]
use wm_compose::plane_scene::PlanesSceneState as _;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_gpu_frame::direct::*;

#[cfg(feature = "unit-tests")]
mod tests;
