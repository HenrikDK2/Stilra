//! Lives in `wm_commit_apply::fence`.

pub(crate) mod acquire;

pub(crate) use acquire::gate_passed;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_apply::fence::FENCED_PER_CLIENT;
pub(crate) use wm_commit_apply::fence::{DmabufFenceStateOps, DmabufFenceSurfaceOps, TOKEN};
