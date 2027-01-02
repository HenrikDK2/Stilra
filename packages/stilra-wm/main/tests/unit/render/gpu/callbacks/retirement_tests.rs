use wm_gpu_paint::callbacks::{GpuCallbacksCrateState, complete, retire, send_completed, submit};
use wm_render::presentation::PresentationSurface as _;

use super::test_client::{Event, Wire};

fn commit(wire: &mut Wire, tag: u8) {
    wire.feedback(0, tag);
    wire.callback(0, tag);
    wire.commit(0);
}

fn counts(wire: &Wire) -> (usize, usize, usize, usize) {
    let surface = &wire.state.surfaces[0];
    (
        surface.frames.callbacks.len(),
        surface.frames.committed,
        surface.frames.submitted,
        surface.frames.completed,
    )
}

#[stilra_unit::test]
fn abandoned_submission_discards_feedback_without_advancing_presentation() {
    let mut wire = Wire::new();
    commit(&mut wire, 1);
    wire.state.clock.presentation_seq = 41;
    wire.state.surfaces[0].frames.timing.ready = true;
    submit(&mut wire.state);
    assert!(wire.state.surfaces[0].frames.timing.submitted);
    assert_eq!(counts(&wire), (1, 1, 1, 0));

    retire(
        &mut wire.state,
        false,
        wm_dispatch_base::output_globals::output_id,
    );

    assert_eq!(wire.events(), [Event::Discarded(1)]);
    assert_eq!(wire.state.clock.presentation_seq, 41);
    assert!(!wire.state.surfaces[0].frames.timing.submitted);
    assert!(!wire.state.surfaces[0].submitted_feedback());
    assert_eq!(counts(&wire), (1, 1, 0, 0));
    retire(
        &mut wire.state,
        false,
        wm_dispatch_base::output_globals::output_id,
    );
    assert!(wire.events().is_empty());
    assert_eq!(wire.state.clock.presentation_seq, 41);
    assert_eq!(counts(&wire), (1, 1, 0, 0));
}

#[stilra_unit::test]
fn abandoning_submitted_feedback_preserves_every_newer_stage() {
    let mut wire = Wire::new();
    commit(&mut wire, 1);
    submit(&mut wire.state);
    commit(&mut wire, 2);
    wire.feedback(1, 3);
    wire.commit(1);
    wire.feedback(0, 4);
    wire.feedback(1, 5);
    wire.pump();
    assert!(wire.state.surfaces[0].ready_feedback());
    assert_eq!(wire.state.surfaces[0].frames.presentation.pending.len(), 1);
    assert_eq!(wire.state.surfaces[1].frames.presentation.cached.len(), 1);
    assert_eq!(wire.state.surfaces[1].frames.presentation.pending.len(), 1);

    retire(
        &mut wire.state,
        false,
        wm_dispatch_base::output_globals::output_id,
    );

    assert_eq!(wire.events(), [Event::Discarded(1)]);
    assert!(wire.state.surfaces[0].ready_feedback());
    assert_eq!(wire.state.surfaces[0].frames.presentation.pending.len(), 1);
    assert_eq!(wire.state.surfaces[1].frames.presentation.cached.len(), 1);
    assert_eq!(wire.state.surfaces[1].frames.presentation.pending.len(), 1);
    submit(&mut wire.state);
    complete(
        &mut wire.state,
        Some(60),
        wm_dispatch_base::output_globals::output_id,
    );
    assert_eq!(wire.events(), [Event::Sync(2), Event::Presented(2, 1)]);

    wire.commit(0);
    submit(&mut wire.state);
    complete(
        &mut wire.state,
        Some(60),
        wm_dispatch_base::output_globals::output_id,
    );
    assert_eq!(
        wire.events(),
        [
            Event::Sync(4),
            Event::Presented(4, 2),
            Event::Sync(3),
            Event::Presented(3, 2),
        ]
    );
    assert_eq!(wire.state.surfaces[1].frames.presentation.pending.len(), 1);
    wire.commit(1);
    wire.commit(0);
    submit(&mut wire.state);
    complete(
        &mut wire.state,
        Some(60),
        wm_dispatch_base::output_globals::output_id,
    );
    assert_eq!(wire.events(), [Event::Sync(5), Event::Presented(5, 3)]);
}

#[stilra_unit::test]
fn committed_and_uncommitted_callbacks_survive_until_their_own_pacing_tick() {
    let mut wire = Wire::new();
    commit(&mut wire, 1);
    submit(&mut wire.state);
    commit(&mut wire, 2);
    wire.callback(0, 3);
    wire.pump();
    assert_eq!(counts(&wire), (3, 2, 1, 0));

    retire(
        &mut wire.state,
        false,
        wm_dispatch_base::output_globals::output_id,
    );

    assert_eq!(counts(&wire), (3, 2, 0, 0));
    assert!(
        wire.events()
            .iter()
            .all(|event| !matches!(event, Event::Callback(_)))
    );
    submit(&mut wire.state);
    complete(
        &mut wire.state,
        Some(60),
        wm_dispatch_base::output_globals::output_id,
    );
    assert!(
        wire.events()
            .iter()
            .all(|event| !matches!(event, Event::Callback(_)))
    );
    wire.state
        .headless_tick_output(0, wm_dispatch_base::output_globals::output_id);
    assert_eq!(wire.events(), [Event::Callback(1), Event::Callback(2)]);
    assert_eq!(counts(&wire), (1, 0, 0, 0));
    wire.state
        .headless_tick_output(0, wm_dispatch_base::output_globals::output_id);
    assert!(wire.events().is_empty());
    wire.commit(0);
    submit(&mut wire.state);
    complete(
        &mut wire.state,
        Some(60),
        wm_dispatch_base::output_globals::output_id,
    );
    wire.state
        .headless_tick_output(0, wm_dispatch_base::output_globals::output_id);
    assert_eq!(wire.events(), [Event::Callback(3)]);
    assert_eq!(counts(&wire), (0, 0, 0, 0));
}

#[stilra_unit::test]
fn confirmed_replacement_finishes_feedback_and_defers_callback_delivery() {
    let mut wire = Wire::new();
    commit(&mut wire, 1);
    wire.state.clock.presentation_seq = 41;
    submit(&mut wire.state);

    retire(
        &mut wire.state,
        true,
        wm_dispatch_base::output_globals::output_id,
    );

    assert_eq!(wire.events(), [Event::Sync(1), Event::Presented(1, 42)]);
    assert_eq!(wire.state.clock.presentation_seq, 42);
    assert_eq!(counts(&wire), (1, 1, 0, 0));
    wire.state
        .headless_tick_output(0, wm_dispatch_base::output_globals::output_id);
    assert_eq!(wire.events(), [Event::Callback(1)]);
    assert_eq!(counts(&wire), (0, 0, 0, 0));
    wire.state
        .headless_tick_output(0, wm_dispatch_base::output_globals::output_id);
    assert!(wire.events().is_empty());
}

#[stilra_unit::test]
fn a_completed_prefix_is_not_replayed_when_a_newer_inflight_frame_fails() {
    let mut wire = Wire::new();
    commit(&mut wire, 1);
    submit(&mut wire.state);
    complete(
        &mut wire.state,
        Some(60),
        wm_dispatch_base::output_globals::output_id,
    );
    assert_eq!(wire.events(), [Event::Sync(1), Event::Presented(1, 1)]);
    assert_eq!(counts(&wire), (1, 1, 0, 1));
    commit(&mut wire, 2);
    submit(&mut wire.state);
    wire.callback(0, 3);
    wire.pump();
    assert_eq!(counts(&wire), (3, 2, 2, 1));

    // The production tick's operation when the next renderer frame is in flight.
    send_completed(&mut wire.state.surfaces[0], 123);
    assert_eq!(wire.events(), [Event::Callback(1)]);
    assert_eq!(counts(&wire), (2, 1, 1, 0));
    retire(
        &mut wire.state,
        false,
        wm_dispatch_base::output_globals::output_id,
    );
    assert_eq!(wire.events(), [Event::Discarded(2)]);
    assert_eq!(wire.state.clock.presentation_seq, 1);
    assert_eq!(counts(&wire), (2, 1, 0, 0));
    submit(&mut wire.state);
    complete(
        &mut wire.state,
        Some(60),
        wm_dispatch_base::output_globals::output_id,
    );
    wire.state
        .headless_tick_output(0, wm_dispatch_base::output_globals::output_id);
    assert_eq!(wire.events(), [Event::Callback(2)]);
    assert_eq!(counts(&wire), (1, 0, 0, 0));
    wire.commit(0);
    submit(&mut wire.state);
    complete(
        &mut wire.state,
        Some(60),
        wm_dispatch_base::output_globals::output_id,
    );
    wire.state
        .headless_tick_output(0, wm_dispatch_base::output_globals::output_id);
    assert_eq!(wire.events(), [Event::Callback(3)]);
    assert_eq!(counts(&wire), (0, 0, 0, 0));
}

#[stilra_unit::test]
fn failure_with_no_submitted_feedback_keeps_the_ready_update_and_sequence() {
    let mut wire = Wire::new();
    commit(&mut wire, 1);
    assert!(!wire.state.surfaces[0].submitted_feedback());
    assert!(wire.state.surfaces[0].ready_feedback());

    retire(
        &mut wire.state,
        false,
        wm_dispatch_base::output_globals::output_id,
    );

    assert_eq!(wire.state.clock.presentation_seq, 0);
    assert!(wire.events().is_empty());
    assert!(wire.state.surfaces[0].ready_feedback());
    assert_eq!(counts(&wire), (1, 1, 0, 0));
    submit(&mut wire.state);
    complete(
        &mut wire.state,
        Some(60),
        wm_dispatch_base::output_globals::output_id,
    );
    assert_eq!(wire.events(), [Event::Sync(1), Event::Presented(1, 1)]);
    wire.state
        .headless_tick_output(0, wm_dispatch_base::output_globals::output_id);
    assert_eq!(wire.events(), [Event::Callback(1)]);
}
