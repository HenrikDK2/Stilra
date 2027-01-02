//! Lives in `wm_commit_pixels`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
use super::{PixelStorage, Rect, State};
#[cfg(feature = "unit-tests")]
use crate::commit::scaled::rescale::ScaledRescaleStateOps as _;
#[cfg(feature = "unit-tests")]
use crate::commit::shm::ShmSurfaceOps as _;
#[cfg(feature = "unit-tests")]
use std::sync::Arc;
#[cfg(feature = "unit-tests")]
use wayland_server::Resource;
#[cfg(feature = "unit-tests")]
use wayland_server::protocol::wl_buffer::WlBuffer;
#[cfg(feature = "unit-tests")]
use wm_buffer::shm::rows;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::shm_restore::ShmRestoreStateOps;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::shm_restore::ShmRestoreSurfaceOps;
#[cfg(feature = "unit-tests")]
mod cap_tests;
#[cfg(feature = "unit-tests")]
mod tests;
#[cfg(feature = "unit-tests")]
use wm_commit_model::shm_source::Attachment;
#[cfg(feature = "unit-tests")]
use wm_commit_pixels::shm_restore::MAX_KEPT_POOL_BYTES;
