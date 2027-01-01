//! Lives in `wm_commit_pixels`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
use super::{PixelStorage, Rect, State};
#[cfg(feature = "unit-tests")]
use crate::commit::scaled::texture::ScaledTextureSurfaceOps as _;
#[cfg(feature = "unit-tests")]
use crate::commit::shm::ShmSurfaceOps as _;
#[cfg(feature = "unit-tests")]
use wayland_server::Resource;
#[cfg(feature = "unit-tests")]
use wm_buffer::shm::Buffer;
pub(crate) use wm_commit_pixels::lazy::LazyStateOps;
pub(crate) use wm_commit_pixels::lazy::LazySurfaceOps;
pub(crate) use wm_commit_pixels::lazy::renderer;
#[cfg(feature = "unit-tests")]
mod hidden_release_tests;
#[cfg(feature = "unit-tests")]
mod tests;
#[cfg(feature = "unit-tests")]
use wm_commit_pixels::lazy::LazyStateLocal as _;
