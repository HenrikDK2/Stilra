//! The black reveal and the wait for the wallpaper. The frame by frame tests are
//! beside the KMS gate, in `backend/kms/draw/steps/tests.rs`.
use crate::render::animation::Settings;
use crate::state::State;
use crate::testing::PassHarness;
use wm_core::layout::Rect;

fn state() -> State {
    let (harness, _client) = PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    state.render.anim.settings = Settings::default();
    state.clock.presentation = true;
    state
}

/// A wallpaper surface covering `rect`, mapped.
fn map_wallpaper(scene: &mut crate::testing::scene::Scene, id: u32, rect: Rect) {
    let index = scene.surface(0, id);
    let surface = &mut scene.state.surfaces[index];
    surface.layer_shell.namespace = "wallpaper".into();
    surface.order.layer = -2;
    surface.mapped = true;
    surface.rect = Some(rect);
}

#[stilra_unit::test]
fn only_outputs_with_content_skip_the_black_reveal() {
    let mut state = state();
    state.begin_login(&[]);
    state.reveal_login();
    assert!(
        state.render.anim.scene_overlay(),
        "no content keeps the fade"
    );
    let mut state = self::state();
    let id = state.outputs[0].id;
    state.begin_login(&[id + 1]);
    state.reveal_login();
    let canvas = state.outputs[0].canvas;
    assert_eq!(
        state.render.anim.session_shades(canvas).next(),
        Some((canvas, stilra_color::Rgba::opaque(0, 0, 0))),
        "another output's content does not skip this one"
    );
    let mut state = self::state();
    state.begin_login(&[id]);
    state.reveal_login();
    assert!(!state.render.anim.scene_overlay());
}

#[stilra_unit::test]
fn the_first_present_waits_at_most_the_hold_for_a_wallpaper() {
    let mut state = state();
    assert_eq!(state.login_hold(0), None, "no content, no wait");
    let id = state.outputs[0].id;
    state.begin_login(&[id]);
    let until = state.render.anim.login.until.unwrap();
    let start = until - super::HOLD_NS;
    assert_eq!(state.login_hold(start), Some(until));
    assert_eq!(state.login_hold(until), None);
    assert_eq!(state.login_hold(start), None, "a passed hold never returns");
}

#[stilra_unit::test]
fn the_wait_ends_as_soon_as_the_wallpaper_is_there() {
    let mut scene = crate::testing::scene::Scene::new(1);
    let id = scene.state.outputs[0].id;
    let canvas = scene.state.outputs[0].canvas;
    scene.state.begin_login(&[id]);
    let start = scene.state.render.anim.login.until.unwrap() - super::HOLD_NS;
    assert!(scene.state.login_hold(start).is_some(), "not there yet");
    map_wallpaper(&mut scene, 4, canvas);
    assert_eq!(scene.state.login_hold(start + 1), None);
}
