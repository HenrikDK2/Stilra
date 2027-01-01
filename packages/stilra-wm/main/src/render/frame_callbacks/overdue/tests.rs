use crate::{
    render::frame_callbacks::overdue::FrameCallbacksOverdueState as _,
    session::idle::stages::IdleStagesState as _,
};
use wm_core::layout::Rect;

#[stilra_unit::test]
fn only_a_callback_that_waited_the_whole_time_is_answered() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let [first, second] =
        [0, 1].map(|index: usize| state.surfaces[index].frames.callbacks[0].clone());
    state.watch_overdue_frames().unwrap();
    assert!(state.callbacks.overdue.armed);

    // A frame answered the first surface and it asked again: that callback is new.
    state.surfaces[0].frames.callbacks[0] = second;
    state.answer_overdue();
    assert_eq!(state.surfaces[0].frames.committed, 1);
    assert_eq!(state.surfaces[1].frames.committed, 0);
    assert!(state.surfaces[1].frames.callbacks.is_empty());

    // It has its own turn. One in flight is left to its frame.
    state.surfaces[0].frames.callbacks[0] = first;
    state.watch_overdue_frames().unwrap();
    state.surfaces[0].frames.submitted = 1;
    state.answer_overdue();
    assert_eq!(state.surfaces[0].frames.committed, 1);

    // Neither is one whose frame is done and only waits for the next tick.
    state.surfaces[0].frames.submitted = 0;
    state.watch_overdue_frames().unwrap();
    state.surfaces[0].frames.completed = 1;
    state.answer_overdue();
    assert_eq!(state.surfaces[0].frames.committed, 1);

    state.surfaces[0].frames.completed = 0;
    state.watch_overdue_frames().unwrap();
    state.answer_overdue();
    assert_eq!(state.surfaces[0].frames.committed, 0);

    state.watch_overdue_frames().unwrap();
    assert!(!state.callbacks.overdue.armed, "nobody waits: no wakeups");
}

#[stilra_unit::test]
fn a_refresh_barrier_is_given_up_only_while_the_display_is_off() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let output = state.outputs[0].id;

    for surface in &mut state.surfaces {
        surface.frames.committed = 0;
        surface.frames.callbacks.clear();
    }

    state.surfaces[0].rect = Some(Rect::new(0, 0, 16, 16));
    state.surfaces[0].output = Some(output);
    state.surfaces[0].frames.timing.ready = true;

    state.watch_overdue_frames().unwrap();
    assert!(!state.callbacks.overdue.armed, "a lit display refreshes");

    state.set_output_power(output, false);
    state.watch_overdue_frames().unwrap();
    assert!(state.callbacks.overdue.armed);
    state.answer_overdue();
    assert!(!state.surfaces[0].frames.timing.ready);
}

/// Both timers are made when first needed, on every pass of the main loop: an error there ends
/// the session.
#[stilra_unit::test]
fn a_timer_that_cannot_be_made_waits_for_a_free_descriptor() {
    const CHILD: &str = "STILRA_TIMER_NOFILES_CHILD";

    if std::env::var_os(CHILD).is_none() {
        let name = concat!(
            module_path!(),
            "::a_timer_that_cannot_be_made_waits_for_a_free_descriptor"
        );
        let (_, name) = name.split_once("::").unwrap();
        let result = std::process::Command::new("sh")
            .args(["-c", "ulimit -n 128 && exec \"$@\"", "timer-limit"])
            .arg(std::env::current_exe().unwrap())
            .args(["--exact", name, "--test-threads=1"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let output = String::from_utf8_lossy(&result.stdout);
        assert!(output.contains("running 1 test"), "{output}");
        assert!(
            result.status.success(),
            "{output}\n{}",
            String::from_utf8_lossy(&result.stderr)
        );
        return;
    }

    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let surface = &mut state.surfaces[0];
    surface.rect = Some(Rect::new(0, 0, 16, 16));
    surface.frames.timing.ready = true;
    state.display_left();
    let mut held = Vec::new();
    while let Ok(file) = std::fs::File::open("/dev/null") {
        held.push(file);
    }

    let watched = state.watch_overdue_frames();
    let scheduled = state.sync.scheduler.arm(&state.sync.poll, Some(1));
    let armed = state.callbacks.overdue.armed;
    drop(held);
    watched.unwrap();
    scheduled.unwrap();
    assert!(!armed);

    state.watch_overdue_frames().unwrap();
    assert!(state.callbacks.overdue.armed, "the next pass makes it");
}
