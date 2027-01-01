//! `locked` follows the presentation of the first frame composed while locked.
use crate::handlers::session_lock::lock_presented;
use crate::handlers::session_lock::presented::lock_frame_shown;
use crate::output::hotplug::apply_output_states;
use crate::output::outputs::add_outputs;
use crate::testing::pass::session_lock::LockPeer;
use wm_core::config::NamedOutput;

/// Locks and composes the locked scene; the earlier frame `seq` is still queued.
fn waiting() -> (LockPeer, u64) {
    let mut peer = LockPeer::new();
    let queued = peer.compose();
    peer.lock();
    assert!(peer.state.session.lock.locked());
    assert_eq!(peer.events.locked, 0, "nothing presented yet");
    (peer, queued)
}

#[stilra_unit::test]
fn locked_waits_for_the_first_locked_frame_to_be_shown() {
    let (mut peer, queued) = waiting();
    lock_frame_shown(&mut peer.state, queued);
    peer.pump();
    assert_eq!(
        peer.events.locked, 0,
        "the pre-lock frame shows the desktop"
    );
    let frame = peer.compose();
    assert!(!lock_presented(&peer.state));
    lock_frame_shown(&mut peer.state, frame);
    peer.pump();
    assert_eq!(peer.events.locked, 1);
    assert!(lock_presented(&peer.state));
    // Later frames never repeat the event.
    let later = peer.compose();
    lock_frame_shown(&mut peer.state, later);
    peer.pump();
    assert_eq!(peer.events.locked, 1);
}

#[stilra_unit::test]
fn unlock_before_locked_is_a_protocol_error_and_stays_locked() {
    let (mut peer, _) = waiting();
    peer.lock.as_ref().unwrap().unlock_and_destroy();
    assert!(peer.try_pump().is_err());
    assert!(peer.state.session.lock.locked());
}

#[stilra_unit::test]
fn output_change_during_the_wait_needs_a_later_frame() {
    let mut peer = LockPeer::new();
    add_outputs(&mut peer.state, 1);
    let second = peer.state.outputs[1].name.clone();
    peer.lock();
    let before = peer.compose();
    let mut off = NamedOutput::new(&second);
    off.enabled = Some(false);
    assert!(apply_output_states(&mut peer.state, &[off]));
    lock_frame_shown(&mut peer.state, before);
    peer.pump();
    assert_eq!(peer.events.locked, 0, "frame predates the output change");
    assert!(apply_output_states(&mut peer.state, &[]), "plugged back");
    let after = peer.compose();
    lock_frame_shown(&mut peer.state, after);
    peer.pump();
    assert_eq!(peer.events.locked, 1);
}

/// A paused VT presents nothing: the flip of a frame composed before the switch
/// never arrives, and `locked` waits for the first flip after the VT returns.
#[stilra_unit::test]
fn vt_away_defers_locked_until_a_flip_after_return() {
    let (mut peer, _) = waiting();
    let lost = peer.compose();
    for _ in 0..3 {
        peer.pump();
    }
    assert_eq!(peer.events.locked, 0);
    peer.state.dirty.add(peer.state.bounds());
    let resumed = peer.compose();
    assert!(resumed > lost);
    lock_frame_shown(&mut peer.state, resumed);
    peer.pump();
    assert_eq!(peer.events.locked, 1);
}

#[stilra_unit::test]
fn client_that_dies_before_locked_leaves_a_blank_lock() {
    let (mut peer, _) = waiting();
    peer.disconnect();
    assert!(!peer.state.session.lock.has_owner());
    let frame = peer.compose();
    lock_frame_shown(&mut peer.state, frame);
    assert!(peer.state.session.lock.locked());
    assert!(lock_presented(&peer.state));
}
