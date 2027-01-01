//! Per-frame plane assignment: the planner lives in `wm_kms::planes`; `scene.rs` feeds it
//! from the scene.
pub(crate) use wm_kms::planes::*;

pub(crate) mod scene;
