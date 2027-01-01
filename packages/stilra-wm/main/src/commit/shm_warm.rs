//! Lives in `wm_commit_shm`; its tests need the whole compositor.

pub(crate) use wm_commit_shm::shm_warm::{ShmWarmStateOps, TOKEN};

#[cfg(feature = "unit-tests")]
use std::sync::Arc;
#[cfg(feature = "unit-tests")]
use stilra_sys::memory::Mapping;
#[cfg(feature = "unit-tests")]
use wm_commit_model::warm::MIN_DISCARD_BYTES;
#[cfg(feature = "unit-tests")]
use wm_commit_model::warm::TRACKED_RESERVE;
#[cfg(feature = "unit-tests")]
use wm_commit_model::warm::WarmPools;
#[cfg(feature = "unit-tests")]
use wm_commit_shm::shm_warm::PERIOD_NS;
#[cfg(feature = "unit-tests")]
use wm_commit_shm::shm_warm::ShmWarmStateLocal as _;

#[cfg(feature = "unit-tests")]
mod tests;
