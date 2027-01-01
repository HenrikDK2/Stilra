use super::{MAX_INTERVAL_NS, MIN_INTERVAL_NS, due, interval};

#[test]
fn interval_is_half_a_frame_within_bounds() {
    assert_eq!(interval(8_335_000), 4_167_500);
    assert_eq!(interval(16_666_667), MAX_INTERVAL_NS);
    assert_eq!(interval(2_000_000), MIN_INTERVAL_NS);
}

#[test]
fn only_a_quiet_interval_sends_at_once() {
    assert!(due(false, 0, 5_000_000, 4_000_000));
    assert!(!due(false, 2_000_000, 5_000_000, 4_000_000));
    assert!(!due(true, 0, 5_000_000, 4_000_000));
}
