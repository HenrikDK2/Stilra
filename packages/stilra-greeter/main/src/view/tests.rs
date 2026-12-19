use super::{SHOWN_WAIT_NS, Stage, step_finishing};
use std::ops::ControlFlow;

struct MockOutput {
    dirty: bool,
    ready: bool,
    paints: usize,
}

struct MockScreens {
    outputs: Vec<MockOutput>,
    invalidations: usize,
}

#[test]
fn multi_monitor_staggered_callbacks_finish_without_livelock() {
    let mut screens = MockScreens {
        outputs: vec![
            MockOutput {
                dirty: false,
                ready: true,
                paints: 0,
            },
            MockOutput {
                dirty: false,
                ready: false,
                paints: 0,
            },
        ],
        invalidations: 0,
    };
    let mut stage = Stage::Leaving;

    let run_tick = |stage: &mut Stage, screens: &mut MockScreens, left: bool, now_ns: u64| {
        step_finishing(
            stage,
            (left, now_ns),
            screens,
            |screens| {
                screens.invalidations += 1;
                for output in &mut screens.outputs {
                    output.dirty = true;
                }
            },
            |screens| {
                let mut painted = false;
                for output in &mut screens.outputs {
                    if output.dirty && output.ready {
                        output.dirty = false;
                        output.ready = false;
                        output.paints += 1;
                        painted = true;
                    }
                }
                Ok(painted)
            },
            |screens| screens.outputs.iter().any(|output| output.dirty),
        )
        .unwrap()
    };

    // Tick 1: output 0 paints; output 1 is waiting on its frame callback.
    let flow = run_tick(&mut stage, &mut screens, true, 1_000);
    assert_eq!(flow, ControlFlow::Continue((1_000 + SHOWN_WAIT_NS, true)));
    assert!(matches!(stage, Stage::Finishing(1_000)));
    assert_eq!(screens.invalidations, 1);

    // Tick 2: output 1's frame callback arrives while output 0 is still awaiting its own.
    screens.outputs[1].ready = true;
    let flow = run_tick(&mut stage, &mut screens, false, 16_000_000);
    assert_eq!(
        flow,
        ControlFlow::Continue((16_000_000 + SHOWN_WAIT_NS, true))
    );
    assert!(matches!(stage, Stage::Shown(16_000_000)));
    assert_eq!(
        screens.invalidations, 1,
        "finishing must not re-invalidate outputs that already painted"
    );

    assert_eq!(screens.outputs[0].paints, 1);
    assert_eq!(screens.outputs[1].paints, 1);
}

#[test]
fn stalled_output_exits_after_shown_wait_timeout() {
    let mut stage = Stage::Leaving;
    let mut ctx = ();
    let flow = step_finishing(
        &mut stage,
        (true, 1_000),
        &mut ctx,
        |_| {},
        |_| Ok(false),
        |_| true,
    )
    .unwrap();
    assert_eq!(flow, ControlFlow::Continue((1_000 + SHOWN_WAIT_NS, false)));
    assert!(matches!(stage, Stage::Finishing(1_000)));

    let flow = step_finishing(
        &mut stage,
        (false, 1_000 + SHOWN_WAIT_NS),
        &mut ctx,
        |_| {},
        |_| Ok(false),
        |_| true,
    )
    .unwrap();
    assert_eq!(flow, ControlFlow::Break(0));
    assert!(matches!(stage, Stage::Exit(0)));
}

#[test]
fn zero_outputs_transition_immediately_to_shown() {
    let mut stage = Stage::Leaving;
    let mut ctx = ();
    let flow = step_finishing(
        &mut stage,
        (true, 5_000),
        &mut ctx,
        |_| {},
        |_| Ok(false),
        |_| false,
    )
    .unwrap();
    assert_eq!(flow, ControlFlow::Continue((5_000 + SHOWN_WAIT_NS, false)));
    assert!(matches!(stage, Stage::Shown(5_000)));
}

#[test]
fn animation_deadline_defers_to_compositor_when_frame_callback_is_in_flight() {
    use super::{FRAME_NS, PACED_FALLBACK_NS, animation_deadline};

    assert_eq!(animation_deadline(1_000, false, true), u64::MAX);
    assert_eq!(animation_deadline(1_000, false, false), u64::MAX);
    assert_eq!(animation_deadline(1_000, true, true), 1_000 + FRAME_NS);
    assert_eq!(
        animation_deadline(1_000, true, false),
        1_000 + PACED_FALLBACK_NS
    );
    const { assert!(PACED_FALLBACK_NS > 16_666_667) };
}
