use super::MotionPreference;

#[test]
fn session_override_rejects_invalid_speeds_and_preserves_nonzero_duration() {
    for speed in ["NaN", "inf", "0.09", "11", "1e30"] {
        assert!(MotionPreference::override_speed(speed, 1).is_none());
    }

    assert!(!MotionPreference::override_speed("0", 1).unwrap().enabled());
    assert_eq!(
        MotionPreference::override_speed("20", 2)
            .unwrap()
            .duration_ns(1),
        50_000
    );
    let fast = MotionPreference::override_speed("10", 1).unwrap();
    assert_eq!(fast.duration_ns(100), 10_000_000);
    assert_eq!(fast.scaled_ns(std::time::Duration::from_nanos(1)), 1);
}
