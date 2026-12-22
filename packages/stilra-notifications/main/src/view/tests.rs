use super::should_hide;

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
