//! Lives in `wm_render::frame_callbacks`; its tests need the whole compositor.

pub(crate) mod occlusion;
pub(crate) mod overdue;
pub(crate) use wm_render::frame_callbacks::{
    FrameCallbacksState, FrameCallbacksSurface, PendingCallbacks, verify_fast_path,
};

#[cfg(feature = "unit-tests")]
use super::State;
#[cfg(feature = "unit-tests")]
use wm_core::layout::Rect;

#[cfg(feature = "unit-tests")]
mod cache_tests;
#[cfg(feature = "unit-tests")]
mod tests;
#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn occlusion_key_tracks_force_opaque_and_outline_alpha() {
    let mut scene = crate::testing::scene::Scene::new(1);
    let idx = scene.surface(0, 4);
    scene.state.surfaces[idx].decoration.indicator.handle = false;
    scene.state.dirty.clear();

    let base = scene.state.occlusion_key();
    scene.state.surfaces[idx].material.force_opaque = true;
    let after_force = scene.state.occlusion_key();
    assert_ne!(base, after_force);

    scene.state.surfaces[idx].decoration.outline.inactive[3] ^= 1;
    let after_outline = scene.state.occlusion_key();
    assert_ne!(after_force, after_outline);
}
