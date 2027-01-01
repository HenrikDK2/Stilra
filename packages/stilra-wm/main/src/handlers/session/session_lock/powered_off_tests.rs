//! A lock requested while the outputs are powered off needs no input to be confirmed.
use crate::handlers::session::session_lock::presented::SessionLockPresentedState as _;
use crate::handlers::session_lock::presented::display_unlit;
use crate::render::frame_callbacks::overdue::FrameCallbacksOverdueState as _;
use crate::session::idle::blank::IdleBlankState as _;
use crate::session::idle::stages::IdleStagesState as _;
use crate::testing::pass::session_lock::LockPeer;

/// Screen-off: every output composed its black frame, so damage under it is dropped.
fn dark() -> LockPeer {
    let mut peer = LockPeer::new();
    peer.state.set_all_output_power(false);
    peer.state.discard_blanked_damage();
    let black = peer.compose();
    peer.state.lock_frame_shown(black);
    peer.state.dirty.clear();
    peer.state.discard_blanked_damage();
    assert!(
        !peer.state.session.idle.blank_shown.is_empty(),
        "black was shown"
    );
    peer
}

/// One loop turn of the backend: cut blanked damage, compose and present what is left.
fn turn(peer: &mut LockPeer) {
    peer.state.discard_blanked_damage();
    if !peer.state.dirty.is_empty() {
        let frame = peer.compose();
        peer.state.dirty.clear();
        peer.state.lock_frame_shown(frame);
    }
    peer.pump();
}

#[stilra_unit::test]
fn locked_arrives_without_input_while_the_outputs_are_powered_off() {
    let mut peer = dark();
    peer.lock();
    turn(&mut peer);
    assert_eq!(peer.events.locked, 1, "off and showing nothing is safe");
    assert!(peer.state.lock_presented());
    assert!(
        !peer.state.session.idle.outputs_off.is_empty(),
        "still powered off"
    );
}

#[stilra_unit::test]
fn waking_after_a_lock_while_off_repaints_the_locked_scene_only() {
    let mut peer = dark();
    peer.lock();
    turn(&mut peer);
    peer.state.set_all_output_power(true);
    peer.state.discard_blanked_damage();
    let canvas = peer.state.outputs[0].canvas;
    assert!(
        peer.state
            .dirty
            .iter()
            .any(|rect| rect.clip(canvas) == canvas),
        "the first frame after the wake repaints the whole output"
    );
    assert!(
        peer.state.session.lock.locked(),
        "the scene is the locked one"
    );
}

#[stilra_unit::test]
fn a_lock_while_the_black_frame_is_still_pending_waits_for_a_frame() {
    let mut peer = LockPeer::new();
    peer.state.set_all_output_power(false);
    peer.lock();
    assert_eq!(peer.events.locked, 0, "black not composed yet");
    turn(&mut peer);
    assert_eq!(peer.events.locked, 1);
}

#[stilra_unit::test]
fn a_lock_between_the_black_compose_and_its_flip_waits_for_the_flip() {
    let mut peer = LockPeer::new();
    peer.state.set_all_output_power(false);
    peer.state.discard_blanked_damage();
    let black = peer.compose();
    peer.state.dirty.clear();
    peer.state.discard_blanked_damage();
    assert!(
        !peer.state.session.idle.blank_shown.is_empty(),
        "black composed"
    );

    // The old desktop frame may still be on screen: its flip does not count.
    peer.lock();
    turn(&mut peer);
    peer.state.lock_frame_shown(black - 1);
    peer.pump();
    assert_eq!(peer.events.locked, 0, "black not presented yet");
    assert!(!peer.state.output_may_sleep(peer.state.outputs[0].id));

    peer.state.lock_frame_shown(black);
    peer.pump();
    assert_eq!(peer.events.locked, 1, "the flip confirms the lock");
    assert!(peer.state.output_may_sleep(peer.state.outputs[0].id));
}

/// The only monitor was turned off by its button; its output stays for programs.
#[stilra_unit::test]
fn locked_arrives_at_once_while_no_monitor_is_lit() {
    let mut peer = LockPeer::new();
    peer.state.display_left();
    display_unlit(&mut peer.state);
    peer.lock();
    peer.pump();
    assert_eq!(peer.events.locked, 1);

    // The monitor returns, and the first thing it shows is the locked scene.
    peer.state.display_returned();
    assert!(peer.state.session.lock.locked());
    turn(&mut peer);
    assert_eq!(peer.events.locked, 1);
}

#[stilra_unit::test]
fn a_lock_that_waits_is_confirmed_when_the_last_monitor_went_off() {
    let mut peer = LockPeer::new();
    peer.compose();
    peer.state.display_left();
    peer.lock();
    peer.pump();
    assert_eq!(
        peer.events.locked, 0,
        "the CRTC still runs, or another console shows"
    );

    display_unlit(&mut peer.state);
    peer.pump();
    assert_eq!(peer.events.locked, 1);
}

#[stilra_unit::test]
fn a_monitor_that_returned_has_to_show_the_lock_first() {
    let mut peer = LockPeer::new();
    peer.state.display_left();
    display_unlit(&mut peer.state);
    peer.state.display_returned();
    peer.lock();
    peer.pump();
    assert_eq!(peer.events.locked, 0);
    turn(&mut peer);
    assert_eq!(peer.events.locked, 1);
}
