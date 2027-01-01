//! Backdrop damage propagation lives in `wm_gpu_paint::propagation`; its differential
//! reference and tests need the compositor.
pub(crate) use wm_gpu_paint::propagation::{PropagationStateOps, PropagationTrack};

#[cfg(feature = "unit-tests")]
use crate::{
    effects::{GeometryMode, Grid, Scene},
    render::gpu::backdrop_rules::{expand, filtered},
    state::{State, Surface},
};
#[cfg(feature = "unit-tests")]
use wm_commit_dmabuf::renderer_damage::PropagationCommit as _;
#[cfg(feature = "unit-tests")]
use wm_core::layout::Rect;
#[cfg(feature = "unit-tests")]
use wm_gpu::visible;
#[cfg(feature = "unit-tests")]
use wm_gpu_model::blur::BlurCaches;
#[cfg(feature = "unit-tests")]
use wm_gpu_model::propagation::Propagation;

#[cfg(feature = "unit-tests")]
use crate::render::{effects::EffectsSurface as _, fill::FillState as _};

#[cfg(feature = "unit-tests")]
mod reference;
#[cfg(feature = "unit-tests")]
mod tests;
