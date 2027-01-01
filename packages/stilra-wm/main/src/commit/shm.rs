//! Lives in `wm_commit_pixels`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
use super::{Rect, State};
#[cfg(feature = "unit-tests")]
use wayland_server::Resource;
#[cfg(feature = "unit-tests")]
use wm_buffer::shm::Buffer;
#[cfg(feature = "unit-tests")]
use wm_commit_model::direct::DirectPresent;
pub(crate) use wm_commit_pixels::shm::ShmStateOps;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::shm::ShmSurfaceOps;
pub(crate) use wm_commit_pixels::shm::holds;
#[cfg(feature = "unit-tests")]
mod tests;
#[cfg(feature = "unit-tests")]
use wm_commit_pixels::shm::{LARGE_DISCARD_BYTES, LARGE_DISCARD_COOLDOWN_NS};
