use super::Pacing;

fn stepping_at(step: u64) -> Pacing {
    Pacing {
        step_ns: Some(step),
        ..Pacing::default()
    }
}

#[test]
fn short_toast_recomputes_a_long_countdown_after_relayout() {
    let mut pacing = stepping_at(1_000);
    assert!(pacing.countdown_due(10, true, false, true));
}

#[test]
fn animation_invalidates_the_previously_scheduled_countdown() {
    let mut pacing = stepping_at(1_000);
    assert!(!pacing.countdown_due(10, true, true, false));
    assert!(pacing.countdown_due(20, true, false, false));
}

#[test]
fn pausing_invalidates_the_timer_but_steady_ticks_keep_their_deadline() {
    let mut pacing = stepping_at(1_000);
    assert!(!pacing.countdown_due(10, true, false, false));
    assert_eq!(pacing.step_ns, Some(1_000));
    assert!(!pacing.countdown_due(20, false, false, false));
    assert_eq!(pacing.step_ns, None);
}

#[test]
fn schedule_step_floors_countdown_bar_to_step_ns() {
    use super::STEP_NS;
    use std::time::Duration;

    assert_eq!(STEP_NS, 100_000_000);

    let mut pacing = Pacing::default();
    let mut now = 1_000_000_000u64;
    let end = now + 1_000_000_000;
    let mut steps = 0u32;

    while now < end {
        if pacing.countdown_due(now, true, false, false) {
            steps += 1;
            pacing.repainted_ns = now;
            // Even when a toast wants a 10 ms pixel step, STEP_NS floors it to 100 ms.
            pacing.schedule_step(now, Some(Duration::from_millis(10)));
            assert_eq!(pacing.step_ns, Some(now + STEP_NS));
        }

        now = pacing.step_ns.unwrap();
    }

    assert!(steps <= 10, "expected <= 10 steps/s, got {steps}");

    // A wait longer than STEP_NS is preserved, and None clears the step timer.
    pacing.repainted_ns = end;
    pacing.schedule_step(end, Some(Duration::from_millis(250)));
    assert_eq!(pacing.step_ns, Some(end + 251_000_000));
    pacing.schedule_step(end, None);
    assert_eq!(pacing.step_ns, None);
}
