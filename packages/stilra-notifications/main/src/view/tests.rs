use super::{countdown_due, should_hide};

#[test]
fn short_toast_recomputes_a_long_countdown_after_relayout() {
    let mut step = Some(1_000);
    assert!(countdown_due(&mut step, 10, true, false, true));
}

#[test]
fn animation_invalidates_the_previously_scheduled_countdown() {
    let mut step = Some(1_000);
    assert!(!countdown_due(&mut step, 10, true, true, false));
    assert!(countdown_due(&mut step, 20, true, false, false));
}

#[test]
fn pausing_invalidates_the_timer_but_steady_ticks_keep_their_deadline() {
    let mut step = Some(1_000);
    assert!(!countdown_due(&mut step, 10, true, false, false));
    assert_eq!(step, Some(1_000));
    assert!(!countdown_due(&mut step, 20, false, false, false));
    assert_eq!(step, None);
}

#[test]
fn privacy_hold_hides_immediately_even_while_animating() {
    assert!(should_hide(true, false, true));
    assert!(should_hide(true, true, true));
    assert!(should_hide(true, true, false));
    assert!(should_hide(true, false, false));
}

#[test]
fn without_privacy_hold_normal_exit_motion_completes() {
    assert!(!should_hide(false, false, true));
    assert!(!should_hide(false, true, false));
    assert!(!should_hide(false, true, true));
    assert!(should_hide(false, false, false));
}
