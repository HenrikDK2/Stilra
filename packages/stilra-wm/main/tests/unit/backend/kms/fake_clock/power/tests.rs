//! The fake clock powers a blanked output off like KMS: after its black frame, with no
//! flip or callback while off, and back on with a full frame.

use stilra_sys::event::Timer;
use wm::testing::PassHarness;
use wm::testing::internals::backend::kms::fake_clock::{Clock, clock};
use wm_idle::evaluate::IdleEvaluateState as _;
use wm_idle::stages::IdleStagesState as _;
use wm_kms::plan::Options;
use wm_links::contracts::SessionLockPresentedState as _;
use wm_ops_base::idle::blank::IdleBlankState as _;
use wm_ops_base::idle::veil::IdleVeilState as _;
use wm_render::frame_callbacks::overdue::FrameCallbacksOverdueState as _;
use wm_state::State;

fn fake() -> (wayland_server::Display<State>, State, Clock) {
    let (harness, _client) = PassHarness::new(false);
    let (display, mut state) = harness.into_parts();
    let mut options = Options::default();
    options.fake = Some("clock".parse().unwrap());
    state.dirty.clear();
    (display, state, clock(&options, 60).unwrap())
}

fn fake_with_surfaces() -> (wayland_server::Display<State>, State, Clock) {
    let (display, state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let mut options = Options::default();
    options.fake = Some("clock".parse().unwrap());
    (display, state, clock(&options, 60).unwrap())
}

/// Blanks output 0 and composes its black frame; returns its canvas.
fn blank(state: &mut State, clock: &mut Clock) -> wm_core::layout::Rect {
    let (id, canvas) = (state.outputs[0].id, state.outputs[0].canvas);
    state.set_output_power(id, false);
    state.discard_blanked_damage();
    assert!(!clock.power_gate(state), "the black frame is drawn first");
    assert!(!clock.powered_off());
    // The black frame is composed and its flip completes.
    state.note_black_composing();
    state.clock.seq += 1;
    state.lock_frame_shown(state.clock.seq);
    state.dirty.clear();
    canvas
}

#[stilra_unit::test]
fn blank_powers_off_after_black_holds_without_flips_and_wakes_with_a_full_frame() {
    let (_display, mut state, mut clock) = fake();
    let timer = Timer::new().unwrap();
    let canvas = blank(&mut state, &mut clock);

    state.discard_blanked_damage();
    assert!(clock.power_gate(&mut state));
    assert!(clock.powered_off());

    // Client damage and callbacks while off arm no flip and no callback vblank.
    for _ in 0..3 {
        state.dirty.add(wm_core::layout::Rect::new(10, 10, 50, 50));
        clock.draw(&mut state, &timer, None).unwrap();
        assert!(!clock.frame_pending());
        assert!(clock.callback_at.is_none());
        assert!(clock.powered_off());
    }

    state.set_output_power(state.outputs[0].id, true);
    state.discard_blanked_damage();
    assert!(!clock.power_gate(&mut state));
    assert!(!clock.powered_off());
    assert_eq!(state.dirty.iter().next().unwrap().clip(canvas), canvas);
    assert_eq!(
        state.veil_areas(canvas).count(),
        0,
        "no veil on the wake frame"
    );
}

/// A share or screenshot composes blanked outputs, so they stay on for that long only.
#[stilra_unit::test]
fn a_blanked_output_sleeps_again_after_a_capture() {
    let (_display, mut state, mut clock) = fake();
    blank(&mut state, &mut clock);
    state.discard_blanked_damage();
    assert!(clock.power_gate(&mut state));

    state
        .capture
        .sessions
        .push(wm_capture_model::session::Session::new(
            1,
            None,
            wm_capture::content::Content::Output { cursor: false },
        ));
    state.discard_blanked_damage();
    assert!(!clock.power_gate(&mut state), "the capture needs frames");
    state.note_black_composing();
    state.clock.seq += 1;
    let sequence = state.clock.seq;
    state.lock_frame_shown(sequence);
    state.dirty.clear();
    state.discard_blanked_damage();
    assert!(!clock.power_gate(&mut state));

    state.capture.sessions.clear();
    state.discard_blanked_damage();
    assert!(!clock.power_gate(&mut state), "black is composed once more");
    state.note_black_composing();
    state.clock.seq += 1;
    let sequence = state.clock.seq;
    state.lock_frame_shown(sequence);
    state.dirty.clear();
    state.discard_blanked_damage();
    assert!(clock.power_gate(&mut state));
    assert!(clock.powered_off());
}

#[stilra_unit::test]
fn a_locked_wake_draws_the_locked_scene_in_full() {
    let (_display, mut state, mut clock) = fake();
    state.session.lock.set_locked(true);
    let canvas = blank(&mut state, &mut clock);
    state.discard_blanked_damage();
    assert!(clock.power_gate(&mut state));

    state.set_output_power(state.outputs[0].id, true);
    state.discard_blanked_damage();
    assert!(!clock.power_gate(&mut state));
    // The first frame repaints every pixel while still locked: only lock surfaces and
    // the lock fill have a place in it, never a frame of the desktop.
    assert!(state.session.lock.locked());
    assert_eq!(state.dirty.iter().next().unwrap().clip(canvas), canvas);
}

#[stilra_unit::test]
fn locked_idle_screen_off_wakes_on_input_back_to_lock_screen() {
    let (_display, mut state, mut clock) = fake();
    let canvas = state.outputs[0].canvas;
    state.session.idle.config.dim = Some(std::time::Duration::from_secs(240));
    state.session.idle.config.lock = Some(std::time::Duration::from_secs(300));
    state.session.idle.config.screen_off = Some(std::time::Duration::from_secs(600));
    state.session.idle.config.on_battery = 1.;
    state.session.lock.set_locked(true);
    let after_screen_off = stilra_sys::time::monotonic_ns().saturating_add(601_000_000_000);
    state.idle_evaluate(after_screen_off);
    assert!(!state.session.idle.outputs_off.is_empty());

    // Compose and present the black frame, then power off.
    state.discard_blanked_damage();
    assert!(!clock.power_gate(&mut state));
    state.note_black_composing();
    state.clock.seq += 1;
    let sequence = state.clock.seq;
    state.lock_frame_shown(sequence);
    state.dirty.clear();
    state.discard_blanked_damage();
    assert!(clock.power_gate(&mut state));
    assert!(clock.powered_off());

    // User interacts with the PC while idle + locked + screen off.
    state.note_input();
    state.idle_after_dispatch();
    state.discard_blanked_damage();
    assert!(!clock.power_gate(&mut state));
    assert!(!clock.powered_off());
    assert!(state.session.lock.locked(), "wake returns to lock screen");
    assert!(state.session.idle.outputs_off.is_empty());
    assert_eq!(state.dirty.iter().next().unwrap().clip(canvas), canvas);
    assert_eq!(state.veil_areas(canvas).count(), 0);
}

/// Screen copies report when their frame reaches the screen, not when it was composed.
#[stilra_unit::test]
fn a_captured_frame_reports_the_refresh_it_is_shown_at() {
    let (_display, mut state, mut clock) = fake();
    let session = wm_capture_model::session::Session::new(
        1,
        None,
        wm_capture::content::Content::Output { cursor: false },
    );
    state.capture.sessions.push(session);
    let damage = wm_core::damage::Damage::full(state.w, state.h);
    let mut composed = |clock: &Clock| {
        // The commit itself needs a renderer: only the frame's times matter here.
        clock.compose_frame(&mut state, false, true).unwrap();
        state.capture.record(&damage);
        state.capture.times.last()
    };
    clock
        .timing
        .observe(stilra_sys::time::monotonic_ns(), false);
    let expected = clock.timing.predicted();
    let (start, shown) = composed(&clock);
    assert!(start < expected);
    assert_eq!(shown, expected);

    // Without a known refresh the compose time is all there is.
    clock.timing.clear_anchor();
    let (start, shown) = composed(&clock);
    assert_eq!(shown, start);
}

/// A program draws into the buffers it got back; without one it waits.
#[stilra_unit::test]
fn buffers_replaced_while_the_display_is_off_are_released() {
    let mut scene = wm::testing::scene::Scene::new(1);
    let mut options = Options::default();
    options.fake = Some("clock".parse().unwrap());
    let mut clock = clock(&options, 60).unwrap();
    let timer = Timer::new().unwrap();
    scene.state.dirty.clear();
    blank(&mut scene.state, &mut clock);
    scene.state.discard_blanked_damage();
    assert!(clock.power_gate(&mut scene.state));

    for _ in 0..3 {
        let buffer = scene.test_buffer(0);
        let id = wayland_server::Resource::id(&buffer).protocol_id();
        scene.state.sync.release.retire(Some(buffer));
        clock.draw(&mut scene.state, &timer, None).unwrap();
        assert!(clock.powered_off(), "no frame is drawn for it");
        assert_eq!(scene.released(), [(0, id)]);
    }
}

/// While another session has the display no refresh comes, for the frame in flight neither.
#[stilra_unit::test]
fn programs_go_on_while_another_session_has_the_display() {
    let (_display, mut state, mut clock) = fake_with_surfaces();
    let surface = &mut state.surfaces[0];
    surface.rect = Some(wm_core::layout::Rect::new(0, 0, 16, 16));
    surface.frames.timing.submitted = true;
    surface.frames.submitted = surface.frames.committed;
    assert_eq!(surface.frames.committed, 1);

    wm::testing::internals::backend::kms::fake_clock::pause::note_pause(&mut state);
    let surface = &mut state.surfaces[0];
    assert!(!surface.frames.timing.submitted, "its refresh never comes");
    surface.frames.timing.ready = true;
    state.let_overdue_pass();
    assert_eq!(state.surfaces[0].frames.committed, 0);
    assert!(!state.surfaces[0].frames.timing.ready);

    // Back on this session a refresh answers again.
    clock.resume(&mut state);
    state.surfaces[0].frames.timing.ready = true;
    state.let_overdue_pass();
    assert!(state.surfaces[0].frames.timing.ready);
}
