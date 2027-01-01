//! Lives in `wm_commit_intake`; its tests need the whole compositor.

pub use wm_commit_intake::configure::ArrangeConfigureState;
pub(crate) use wm_commit_intake::configure::ArrangeConfigureSurface;
#[cfg(feature = "unit-tests")]
use wm_core::layout::Rect;

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn flush_configures_skips_visible_quiet_surfaces_and_clears_hidden_timing() {
    let mut scene = crate::testing::scene::Scene::new(2);
    let visible = scene.surface(0, 1);
    let hidden = scene.surface(0, 2);
    scene.state.surfaces[visible].rect = Some(Rect::new(0, 0, 100, 100));
    scene.state.surfaces[hidden].rect = None;
    scene.state.surfaces[hidden].frames.timing.ready = true;
    scene.state.surfaces[hidden].frames.timing.submitted = true;
    let serial_before = scene.state.serial;

    scene.state.flush_configures();

    assert_eq!(scene.state.serial, serial_before);
    assert!(!scene.state.surfaces[hidden].frames.timing.ready);
    assert!(!scene.state.surfaces[hidden].frames.timing.submitted);
}
