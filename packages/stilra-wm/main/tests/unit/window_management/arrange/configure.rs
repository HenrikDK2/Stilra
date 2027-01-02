use wm_commit_intake::configure::ArrangeConfigureState;
use wm_core::layout::Rect;

#[stilra_unit::test]
fn flush_configures_skips_visible_quiet_surfaces_and_clears_hidden_timing() {
    let mut scene = stilra_journey::testing::scene::Scene::new(2);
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
