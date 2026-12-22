use wm_core::layout::Rect;

#[stilra_unit::test]
fn only_a_callback_that_waited_the_whole_time_is_answered() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let [first, second] = [0, 1].map(|index: usize| state.surfaces[index].callbacks[0].clone());
    state.watch_overdue_frames().unwrap();
    assert!(state.overdue.armed);

    // A frame answered the first surface and it asked again: that callback is new.
    state.surfaces[0].callbacks[0] = second;
    state.answer_overdue();
    assert_eq!(state.surfaces[0].committed_callbacks, 1);
    assert_eq!(state.surfaces[1].committed_callbacks, 0);
    assert!(state.surfaces[1].callbacks.is_empty());

    // It has its own turn. One in flight is left to its frame.
    state.surfaces[0].callbacks[0] = first;
    state.watch_overdue_frames().unwrap();
    state.surfaces[0].submitted_callbacks = 1;
    state.answer_overdue();
    assert_eq!(state.surfaces[0].committed_callbacks, 1);

    // Neither is one whose frame is done and only waits for the next tick.
    state.surfaces[0].submitted_callbacks = 0;
    state.watch_overdue_frames().unwrap();
    state.surfaces[0].completed_callbacks = 1;
    state.answer_overdue();
    assert_eq!(state.surfaces[0].committed_callbacks, 1);

    state.surfaces[0].completed_callbacks = 0;
    state.watch_overdue_frames().unwrap();
    state.answer_overdue();
    assert_eq!(state.surfaces[0].committed_callbacks, 0);

    state.watch_overdue_frames().unwrap();
    assert!(!state.overdue.armed, "nobody waits: no wakeups");
}

#[stilra_unit::test]
fn a_refresh_barrier_is_given_up_only_while_the_display_is_off() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let output = state.outputs[0].id;

    for surface in &mut state.surfaces {
        surface.committed_callbacks = 0;
        surface.callbacks.clear();
    }

    state.surfaces[0].rect = Some(Rect::new(0, 0, 16, 16));
    state.surfaces[0].output = Some(output);
    state.surfaces[0].timing.ready = true;

    state.watch_overdue_frames().unwrap();
    assert!(!state.overdue.armed, "a lit display refreshes");

    state.set_output_power(output, false);
    state.watch_overdue_frames().unwrap();
    assert!(state.overdue.armed);
    state.answer_overdue();
    assert!(!state.surfaces[0].timing.ready);
}
