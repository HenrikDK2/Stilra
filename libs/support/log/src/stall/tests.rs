use super::StallGuard;
use crate::flight;

#[test]
fn fast_path_does_not_record_flight_event() {
    let _lock = flight::test_lock();
    flight::clear();

    let guard = StallGuard::start("kms", "fast_op", 60_000);
    assert!(guard.elapsed_ms() < 60_000);
    drop(guard);

    assert!(flight::snapshot().is_empty());
}

#[test]
fn slow_path_records_flight_event_when_threshold_reached() {
    let _lock = flight::test_lock();
    flight::clear();

    {
        let _guard = StallGuard::start("renderer", "slow_pass", 0);
    }

    let entries = flight::snapshot();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].category, "renderer");
    assert_eq!(entries[0].op, "slow_pass");
    assert_eq!(entries[0].value, 0);
    assert_eq!(entries[0].detail, "slow operation");
}
