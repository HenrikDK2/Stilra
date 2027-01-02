//! Regression tests for closing-ghost exclusion and in-flight capture session masking.

use super::{add_toplevel, rule, update};
use wm_capture::content::Content;
use wm_capture::damage::FrameDamage;
use wm_capture_model::session::{InFlight, Session};
use wm_capture_ops::close::WindowCloseState as _;
use wm_core::damage::Damage;
use wm_core::{config::ExcludeMode, layout::Rect};
use wm_scene::underlay::UnderlayState as _;

#[stilra_unit::test]
fn animate_close_skips_ghosts_for_overlapped_and_overview_excluded_windows() {
    let mut scene = stilra_journey::testing::scene::Scene::new(1);
    let bounds = Rect::new(0, 0, 200, 100);
    scene.state.w = bounds.w;
    scene.state.h = bounds.h;
    scene.state.outputs[0].canvas = bounds;
    scene
        .state
        .render
        .anim
        .configure(wm_core::config::Animations::default());

    let secret_id = add_toplevel(
        &mut scene,
        1,
        "secret",
        0,
        Some(Rect::new(0, 0, 80, 80)),
        None,
    );
    let public_id = add_toplevel(
        &mut scene,
        2,
        "public",
        0,
        Some(Rect::new(40, 0, 80, 80)),
        None,
    );
    for surface in &mut scene.state.surfaces {
        surface.x.window = Some(surface.id);
        surface.image.solid_pixel = Some([0xFF, 0, 0, 0xFF]);
    }
    scene
        .state
        .capture
        .exclude
        .set_rules(vec![rule("secret", ExcludeMode::Mask)]);

    // Overlapped excluded window is in `covered` (NOT `hides`), yet must still produce no ghost.
    let mut dirty = Damage::new(200, 100);
    let mut exclude = std::mem::take(&mut scene.state.capture.exclude);
    update(&mut exclude, &scene.state, None, &mut dirty);
    scene.state.capture.exclude = exclude;
    assert!(!scene.state.capture.exclude.hides(secret_id));
    assert!(!scene.state.capture.exclude.layout.covered.is_empty());

    let secret_idx = scene
        .state
        .surfaces
        .iter()
        .position(|s| s.id == secret_id)
        .unwrap();
    scene.state.animate_close(secret_idx);
    assert!(
        scene.state.render.anim.ghosts.is_empty(),
        "overlapped excluded window must not spawn a closing ghost"
    );

    // A non-excluded window still spawns a closing ghost, and while rules exist that ghost
    // keeps overview_redacted true so Overview's capture patch omits ghosts.
    let public_idx = scene
        .state
        .surfaces
        .iter()
        .position(|s| s.id == public_id)
        .unwrap();
    scene.state.animate_close(public_idx);
    assert_eq!(scene.state.render.anim.ghosts.len(), 1);
    scene.state.surfaces.retain(|s| s.id != secret_id);
    let mut exclude = std::mem::take(&mut scene.state.capture.exclude);
    update(&mut exclude, &scene.state, Some(bounds), &mut dirty);
    scene.state.capture.exclude = exclude;
    assert!(scene.state.capture.exclude.overview_redacted());
}

#[stilra_unit::test]
fn prepare_capture_masks_inflight_non_window_sessions_on_exclusion_change() {
    let mut scene = stilra_journey::testing::scene::Scene::new(1);
    let bounds = Rect::new(0, 0, 100, 100);
    scene.state.w = bounds.w;
    scene.state.h = bounds.h;
    scene.state.outputs[0].canvas = bounds;
    add_toplevel(&mut scene, 1, "secret", 0, Some(bounds), None);

    let mut session = Session::new(1, None, Content::Output { cursor: false });
    session.copying = Some(InFlight {
        frame: None,
        masked: false,
        index: 0,
        damage: FrameDamage::full(bounds),
        cursor: None,
        shown_ns: 1,
        submit_ns: 0,
    });
    scene.state.capture.sessions.push(session);
    scene
        .state
        .capture
        .exclude
        .set_rules(vec![rule("secret", ExcludeMode::Mask)]);

    scene.state.prepare_capture();
    assert!(
        scene.state.capture.sessions[0]
            .copying
            .as_ref()
            .unwrap()
            .masked,
        "in-flight ext_image_copy_capture session must be masked when exclusions change"
    );
}
