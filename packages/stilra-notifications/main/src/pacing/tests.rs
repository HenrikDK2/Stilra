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
