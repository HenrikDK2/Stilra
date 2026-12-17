//! `early-frame-callbacks`: `done` at flip-queue time, exactly once, never for hidden surfaces.
use super::{complete, submit, submit_composed, tests::cursor_state};
use stilra_sys_display::drm::FlipEvent;

fn flip(seq: u64) -> FlipEvent {
    FlipEvent {
        sequence: seq as u32,
        seconds: 1,
        microseconds: 0,
        crtc: 0,
        user_data: seq,
        page_flip: true,
    }
}

fn early() -> bool {
    // opt-switch: owner=lead since=2026-12-16
    stilra_sys::opt!("early-frame-callbacks")
}

#[stilra_unit::test]
fn done_is_sent_when_the_frame_is_queued_and_not_again_at_the_flip() {
    let (mut display, mut state, mut client) = cursor_state();
    submit_composed(&mut state);

    // Surface 0 is the pointer image (visible); surface 1 stays throttled.
    let expected: &[usize] = if early() { &[0] } else { &[] };
    client.assert_done(&mut display, expected);
    assert_eq!(state.surfaces[0].committed_callbacks, usize::from(!early()));
    assert_eq!(state.surfaces[1].committed_callbacks, 1);
    assert_eq!(state.surfaces[1].submitted_callbacks, 0);

    complete(&mut state, &flip(1), 60_000, false);
    client.assert_done(&mut display, &[0]);
    assert_eq!(state.surfaces[0].committed_callbacks, 0);
    assert_eq!(state.surfaces[1].committed_callbacks, 1, "hidden stays");

    // A later frame with nothing new committed sends nothing twice.
    submit_composed(&mut state);
    complete(&mut state, &flip(2), 60_000, false);
    client.assert_done(&mut display, &[0]);
}

#[stilra_unit::test]
fn a_failed_flip_never_sends_and_the_next_frame_sends_once() {
    let (mut display, mut state, mut client) = cursor_state();

    // The rejected or retried commit returns before `submit_composed`.
    client.assert_done(&mut display, &[]);
    assert_eq!(state.surfaces[0].committed_callbacks, 1);

    submit_composed(&mut state);
    complete(&mut state, &flip(1), 60_000, false);
    client.assert_done(&mut display, &[0]);
    assert_eq!(state.surfaces[0].committed_callbacks, 0);
    assert!(state.surfaces[0].callbacks.is_empty());
}

#[stilra_unit::test]
fn plain_submit_keeps_the_flip_completion_path() {
    let (mut display, mut state, mut client) = cursor_state();
    submit(&mut state);
    client.assert_done(&mut display, &[]);
    assert_eq!(state.surfaces[0].submitted_callbacks, 1);
    complete(&mut state, &flip(1), 60_000, false);
    client.assert_done(&mut display, &[0]);
}
