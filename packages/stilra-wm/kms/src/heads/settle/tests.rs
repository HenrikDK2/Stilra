use super::*;

const MS: u64 = 1_000_000;

#[test]
fn a_burst_is_looked_at_once_after_it_is_quiet() {
    let mut settle = Settle::default();
    assert_eq!(settle.due(), None);
    assert!(!settle.take(u64::MAX));

    settle.event(1000 * MS);
    settle.event(1100 * MS);
    assert_eq!(settle.due(), Some(1250 * MS));
    assert!(!settle.take(1249 * MS));
    assert!(settle.take(1250 * MS));
    assert!(!settle.take(2000 * MS));
}

#[test]
fn endless_events_cannot_put_the_look_off_for_ever() {
    let mut settle = Settle::default();

    for at in (1000..1600).step_by(100) {
        settle.event(at * MS);
    }

    assert_eq!(settle.due(), Some(1600 * MS));
}

#[test]
fn an_event_during_a_look_brings_another_one() {
    let mut settle = Settle::default();
    settle.event(0);
    assert!(settle.take(QUIET_NS));

    settle.event(200 * MS);
    assert_eq!(settle.due(), None);
    assert!(!settle.take(1000 * MS), "one look at a time");

    settle.looked();
    assert!(settle.take(1000 * MS));
    settle.looked();
    assert_eq!(settle.due(), None);
}
