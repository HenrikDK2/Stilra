//! Lives in `wm_commit_pixels`; its tests need the whole compositor.

pub(crate) mod pixel_copy;
#[cfg(feature = "unit-tests")]
use super::{Rect, State};
#[cfg(feature = "unit-tests")]
use crate::commit::lazy::LazyStateOps as _;
#[cfg(feature = "unit-tests")]
use crate::commit::shm_copy::pixel_copy::ShmCopyPixelCopyStateOps as _;
#[cfg(feature = "unit-tests")]
use wayland_server::Resource;
#[cfg(feature = "unit-tests")]
use wm_buffer::shm::Buffer;
#[cfg(feature = "unit-tests")]
use wm_buffer::shm::copies::{THRESHOLD, Waiting, Way};
pub(crate) use wm_commit_pixels::shm_copy::ShmCopyStateOps;
#[cfg(feature = "unit-tests")]
mod burst_tests;
#[cfg(feature = "unit-tests")]
mod downscale_tests;
#[cfg(feature = "unit-tests")]
mod recovery_tests;
#[cfg(feature = "unit-tests")]
use wm_commit_pixels::shm_copy::ShmCopyStateLocal as _;
