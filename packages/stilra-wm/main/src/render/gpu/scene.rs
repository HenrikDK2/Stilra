//! Lives in `wm_gpu_scene`; tests that need the whole compositor stay here.

#[cfg(feature = "unit-tests")]
use super::effects::Backdrops;
#[cfg(feature = "unit-tests")]
use crate::state::{State, Surface};
#[cfg(feature = "unit-tests")]
use std::io::Result;
#[cfg(feature = "unit-tests")]
use wm_anim::preview::AnimationPreviewState as _;
#[cfg(feature = "unit-tests")]
use wm_core::layout::Rect;
#[cfg(feature = "unit-tests")]
use wm_gpu_scene::scene::sink::SceneSink;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_gpu_scene::scene::*;

#[cfg(feature = "unit-tests")]
mod tests;
