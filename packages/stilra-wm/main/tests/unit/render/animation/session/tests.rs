use std::time::Duration;
use stilra_color::Rgba;
use wm_core::config::Animations as Settings;
use wm_core::layout::Rect;
use wm_gpu_frame::direct::DirectState;
use wm_lifecycle::Data;
use wm_render::animation::hooks::AnimationHooksState as _;
use wm_render::animation::login::AnimationLoginState as _;
use wm_render::animation::session::{AnimationSessionState, Start};
use wm_render::frame_callbacks::FrameCallbacksState as _;
use wm_state::State;
use wm_window_ops::arrange::ArrangeState as _;

fn state() -> State {
    let (harness, _client) = stilra_journey::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    state.render.anim.settings = Settings::default();
    state.clock.presentation = true;
    state
}

#[stilra_unit::test]
fn login_waits_for_first_new_flip_even_after_a_startup_stall() {
    let mut state = state();
    state.session.greeter = true;
    state.reveal_login();
    assert!(!state.render.anim.scene_overlay());
    state.session.greeter = false;
    state.clock.seq = 5;
    state.reveal_login();
    state.render.anim.session_presented(5);
    state.advance_session(stilra_sys::time::monotonic_ns() + 2_000_000_000);
    let canvas = state.outputs[0].canvas;
    assert_eq!(
        state.render.anim.session_shades(canvas).next(),
        Some((canvas, Rgba::opaque(0, 0, 0)))
    );
    assert!(state.pending_callbacks());
    state.prepare_present();
    // A rejected modeset can also skip the original sequence altogether.
    state.clock.seq = 6;
    state.prepare_present();
    state.render.anim.session_presented(7);
    let start = state.render.anim.session[0].clock.start;
    state.advance_session(start + 150_000_000);
    let run = &state.render.anim.session[0];
    assert_eq!(run.clock.duration, 300_000_000);
    assert!(run.alpha > 0 && run.alpha < 255);
    state.render.anim.session_presented(8);
    state.advance_session(start + 300_000_000);
    assert!(!state.render.anim.scene_overlay());
}

#[stilra_unit::test]
fn unlock_respects_scrim_speed_and_relock() {
    let mut state = state();
    state.clock.presentation = false;
    state.clock.fake_kms = true;
    state.render.anim.settings.speed = 2.;
    state.reveal_desktop();
    let run = &state.render.anim.session[0];
    assert_eq!(run.alpha, 184);
    assert_eq!(run.clock.duration, 130_000_000);
    assert!(matches!(run.start, Start::OnComposition));
    state.cancel_animations_for_lock();
    assert!(!state.render.anim.active());
    state.style.theme.lock_scrim = Rgba::from_u32(0x00000000);
    state.reveal_desktop();
    assert!(!state.render.anim.active());
    state.style.theme.lock_scrim = Rgba::from_u32(0x234567ab);
    state.render.anim.settings.close.duration = Duration::from_millis(80);
    state.reveal_desktop();
    let run = &state.render.anim.session[0];
    assert_eq!(run.from, state.style.theme.lock_scrim);
    assert_eq!(run.clock.duration, 40_000_000);
    state.outputs.clear();
    state.advance_session(0);
    assert!(!state.render.anim.active());
}

#[stilra_unit::test]
fn reduced_motion_never_queues_a_shade() {
    let mut state = state();
    state.render.anim.settings.enabled = false;
    state.reveal_login();
    assert!(!state.render.anim.active());
    state.reveal_desktop();
    assert!(!state.render.anim.active());
    let settings = &mut state.render.anim.settings;
    settings.enabled = true;
    settings.open.duration = Duration::ZERO;
    settings.close.duration = Duration::ZERO;
    state.reveal_login();
    assert!(!state.render.anim.active());
    state.reveal_desktop();
    assert!(!state.render.anim.active());
}

fn panel_state() -> (stilra_journey::testing::scene::Scene, u32, Rect) {
    use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::{
        Anchor, ZwlrLayerSurfaceV1,
    };
    let mut scene = stilra_journey::testing::scene::Scene::new(1);
    let idx = scene.surface(0, 1);
    let wl_surface = scene.state.surfaces[idx].obj.clone();
    let role = scene.clients[0]
        .0
        .create_resource::<ZwlrLayerSurfaceV1, _, State>(
            &scene.display.handle(),
            4,
            Data(wl_surface),
        )
        .unwrap();
    let output_id = scene.state.outputs[0].id;
    scene.state.render.anim.settings = Settings::default();
    scene.state.clock.presentation = true;
    let surface = &mut scene.state.surfaces[idx];
    surface.layer_shell.role = Some(role);
    surface.layer_shell.namespace = "panel".into();
    surface.layer_shell.output = output_id;
    surface.layer_shell.layout.stack = 2;
    surface.layer_shell.layout.anchor = Anchor::Top | Anchor::Bottom | Anchor::Left;
    surface.layer_shell.layout.size = (72, 0);
    surface.layer_shell.layout.zone = 72;
    surface.mapped = true;
    let id = surface.id;
    scene.state.arrange();
    let rect = scene
        .state
        .surfaces
        .iter()
        .find(|s| s.id == id)
        .and_then(|s| s.rect)
        .expect("arranged panel rect");
    (scene, id, rect)
}

#[stilra_unit::test]
fn panel_login_map_fades_over_handoff_and_stops_at_rest() {
    let (mut scene, id, rect) = panel_state();
    let state = &mut scene.state;
    let output = state.outputs[0].id;
    state.begin_login(&[output]);
    state.clock.seq = 3;
    state.reveal_login();
    assert!(
        !state.render.anim.scene_overlay(),
        "handoff skips black shade"
    );
    assert!(state.render.anim.active());
    assert!(state.render.anim.moving());
    assert_eq!(
        state
            .surfaces
            .iter()
            .find(|s| s.id == id)
            .unwrap()
            .visual
            .map(|v| v.opacity),
        Some(0)
    );

    // Stale flip does not start the clock.
    state.render.anim.session_presented(3);
    state.advance_session(stilra_sys::time::monotonic_ns() + 2_000_000_000);
    assert_eq!(
        state
            .surfaces
            .iter()
            .find(|s| s.id == id)
            .unwrap()
            .visual
            .map(|v| v.opacity),
        Some(0)
    );
    assert!(state.pending_callbacks());

    // A GPU frame composed before the panel mapped can finish with a *new*
    // sequence. Even a long stall on that frame must leave the panel invisible.
    state.clock.seq = 4;
    state.render.anim.session_presented(4);
    state.advance_session(stilra_sys::time::monotonic_ns() + 2_000_000_000);
    assert!(state.pending_callbacks());
    let panel = state.surfaces.iter().find(|s| s.id == id).unwrap();
    assert_eq!(panel.visual.map(|v| v.opacity), Some(0));

    state.prepare_present();
    // A modeset can retry with a software cursor after reserving the
    // sequence. Repainting must not force a second flip.
    state.clock.seq = 5;
    state.prepare_present();
    state.render.anim.session_presented(5);
    let start = state.render.anim.panel_fades[0].clock.start;
    assert_eq!(state.render.anim.panel_fades[0].clock.duration, 300_000_000);
    state.advance_session(start + 100_000_000);
    let mid = state
        .surfaces
        .iter()
        .find(|s| s.id == id)
        .unwrap()
        .visual
        .expect("mid-fade visual");
    assert_eq!(mid.tile, rect);
    assert!(mid.opacity > 0 && mid.opacity < 100);

    // Completion clears visual and leaves zero active animations.
    state.advance_session(start + 300_000_000);
    assert!(
        state
            .surfaces
            .iter()
            .find(|s| s.id == id)
            .unwrap()
            .visual
            .is_none()
    );
    assert!(!state.render.anim.active());
    assert!(!state.render.anim.moving());
}

#[stilra_unit::test]
fn panel_fade_on_map_respects_lock_and_unlock_transition() {
    let (mut scene, id, rect) = panel_state();
    let state = &mut scene.state;
    state.clock.seq = 10;
    state.fade_panel_on_map(id);
    assert!(state.render.anim.active());

    // Locking cancels any in-progress panel fade and hides the panel.
    state.session.lock.set_locked(true);
    state.cancel_animations_for_lock();
    state.surfaces.iter_mut().find(|s| s.id == id).unwrap().rect = None;
    assert!(!state.render.anim.active());
    assert!(
        state
            .surfaces
            .iter()
            .find(|s| s.id == id)
            .unwrap()
            .visual
            .is_none()
    );

    // Unlocking starts the 260 ms unlock fade (scaled by speed) in sync with reveal_desktop.
    state.render.anim.settings.speed = 2.0;
    state.session.lock.set_locked(false);
    state.reveal_desktop();
    // Arrange restores panel rect right after reveal_desktop().
    state.surfaces.iter_mut().find(|s| s.id == id).unwrap().rect = Some(rect);
    state.advance_session(stilra_sys::time::monotonic_ns());
    assert_eq!(
        state
            .surfaces
            .iter()
            .find(|s| s.id == id)
            .unwrap()
            .visual
            .map(|v| v.opacity),
        Some(0)
    );
    state.prepare_present();
    state.render.anim.session_presented(11);
    let start = state.render.anim.panel_fades[0].clock.start;
    assert_eq!(state.render.anim.panel_fades[0].clock.duration, 130_000_000);
    assert_eq!(state.render.anim.session[0].clock.start, start);

    state.advance_session(start + 65_000_000);
    let mid = state
        .surfaces
        .iter()
        .find(|s| s.id == id)
        .unwrap()
        .visual
        .expect("mid-unlock visual");
    assert!(mid.opacity > 0 && mid.opacity < 100);

    state.advance_session(start + 130_000_000);
    assert!(
        state
            .surfaces
            .iter()
            .find(|s| s.id == id)
            .unwrap()
            .visual
            .is_none()
    );
    assert!(!state.render.anim.active());
}

#[stilra_unit::test]
fn panel_fade_respects_reduced_motion_and_hidden_surfaces() {
    let (mut scene, id, _rect) = panel_state();
    let state = &mut scene.state;
    state.render.anim.settings.enabled = false;
    state.fade_panel_on_map(id);
    assert!(!state.render.anim.active());
    assert!(
        state
            .surfaces
            .iter()
            .find(|s| s.id == id)
            .unwrap()
            .visual
            .is_none()
    );

    state.reveal_desktop();
    assert!(!state.render.anim.active());
    assert!(
        state
            .surfaces
            .iter()
            .find(|s| s.id == id)
            .unwrap()
            .visual
            .is_none()
    );

    // Hidden panel (e.g. covered by fullscreen) drops its fade immediately on advance.
    state.render.anim.settings.enabled = true;
    state.surfaces.iter_mut().find(|s| s.id == id).unwrap().rect = None;
    state.reveal_desktop();
    state.render.anim.session.clear();
    state.advance_session(stilra_sys::time::monotonic_ns());
    assert!(!state.render.anim.active());
}
