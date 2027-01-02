pub(crate) mod tests;
use wm_render::frame_callbacks::FrameCallbacksState;

#[stilra_unit::test]
fn occlusion_key_tracks_force_opaque_and_outline_alpha() {
    let mut scene = stilra_journey::testing::scene::Scene::new(1);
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
