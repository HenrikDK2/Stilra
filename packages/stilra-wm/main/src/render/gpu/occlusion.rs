//! Lives in `wm_gpu_scene`; tests that need the whole compositor stay here.

#[cfg(feature = "unit-tests")]
pub(crate) use wm_gpu_scene::occlusion::*;

#[cfg(feature = "unit-tests")]
use super::{effects::Backdrops, scene};
#[cfg(feature = "unit-tests")]
use crate::{animation::Visual, render::animated::Placement};
#[cfg(feature = "unit-tests")]
mod subsurface;
#[cfg(feature = "unit-tests")]
use wm_core::layout::Rect;
