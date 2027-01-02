//! Lives in `wm_compose`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
pub(crate) use wm_compose::propagation::PropagationStateOps;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_compose::propagation::PropagationTrack;

#[cfg(feature = "unit-tests")]
mod reference;

#[cfg(feature = "unit-tests")]
mod tests;

#[cfg(feature = "unit-tests")]
use {
    super::{
        backdrop_rules::{expand, filtered},
        scene::visible,
    },
    crate::{
        effects::{Grid, Scene},
        render::effects::EffectsSurface as _,
        render::fill::FillState as _,
        state::{State, Surface},
    },
    wm_core::layout::Rect,
    wm_gpu_model::{blur::BlurCaches, propagation::Propagation},
    wm_scene::effects::GeometryMode,
};
