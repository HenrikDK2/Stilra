//! Lives in `wm_gpu_scene`; tests that need the whole compositor stay here.

#[cfg(feature = "unit-tests")]
pub(crate) use wm_gpu_scene::occlusion::*;

#[cfg(feature = "unit-tests")]
mod tests;
