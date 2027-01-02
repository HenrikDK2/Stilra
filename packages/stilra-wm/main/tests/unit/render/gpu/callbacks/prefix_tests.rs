//! Production tick dispatch with renderer readiness injected; no GPU is opened.

use super::test_client::{Event, Wire};
use wm_core::layout::Rect;
use wm_gpu_paint::callbacks::{GpuCallbacksOwnState, complete, submit};

fn tick(wire: &mut Wire, independent: bool, busy: bool) {
    if independent {
        wire.state
            .headless_tick_output_ready(0, busy, wm_dispatch_base::output_globals::output_id);
    } else {
        wire.state
            .headless_tick_ready(60, busy, wm_dispatch_base::output_globals::output_id);
    }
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
fn older_completed_prefix_and_newer_inflight_frame_survive_a_hide() {
    for independent in [false, true] {
        let mut wire = Wire::new();
        wire.callback(0, 1);
        wire.commit(0);
        submit(&mut wire.state);
        assert!(complete(
            &mut wire.state,
            Some(60),
            wm_dispatch_base::output_globals::output_id
        ));
        wire.callback(0, 2);
        wire.commit(0);
        submit(&mut wire.state);
        wire.callback(0, 3);
        wire.commit(0);
        wire.callback(0, 4);
        wire.pump();
        wire.state.surfaces[0].rect = None;
        assert_eq!(counts(&wire), (4, 3, 2, 1));

        tick(&mut wire, independent, true);
        assert_eq!(wire.events(), [Event::Callback(1)]);
        assert_eq!(counts(&wire), (3, 2, 1, 0));
        assert!(complete(
            &mut wire.state,
            Some(60),
            wm_dispatch_base::output_globals::output_id
        ));
        tick(&mut wire, independent, true);
        assert_eq!(wire.events(), [Event::Callback(2)]);
        assert_eq!(counts(&wire), (2, 1, 0, 0));

        tick(&mut wire, independent, false);
        submit(&mut wire.state);
        assert!(!complete(
            &mut wire.state,
            Some(60),
            wm_dispatch_base::output_globals::output_id
        ));
        tick(&mut wire, independent, false);
        assert!(wire.events().is_empty());
        assert_eq!(counts(&wire), (2, 1, 0, 0));

        wire.state.surfaces[0].rect = Some(Rect::new(0, 0, 16, 16));
        tick(&mut wire, independent, false);
        assert_eq!(wire.events(), [Event::Callback(3)]);
        assert_eq!(counts(&wire), (1, 0, 0, 0));
        wire.commit(0);
        tick(&mut wire, independent, false);
        assert_eq!(wire.events(), [Event::Callback(4)]);
        assert_eq!(counts(&wire), (0, 0, 0, 0));
    }
}
