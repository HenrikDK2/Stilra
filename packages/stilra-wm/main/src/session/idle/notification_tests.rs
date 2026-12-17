use super::{
    NANOS_PER_MILLISECOND,
    test_client::{
        Event::{Idled, Resumed},
        Pair,
    },
};
use stilra_sys::time::monotonic_ns;

#[stilra_unit::test]
fn notification_minimum_timeout_starts_at_its_creation() {
    for input_only in [false, true] {
        let mut pair = Pair::new();
        let last_input = monotonic_ns().saturating_sub(60_000 * NANOS_PER_MILLISECOND);
        pair.state.idle.last_input_ns = last_input;
        let timeout = 10_000;
        let watch = pair.watch(0, timeout, input_only);
        assert_eq!(pair.state.idle.last_input_ns, last_input);
        assert!(pair.events(&watch).is_empty());
        let timeout_ns = u64::from(timeout) * NANOS_PER_MILLISECOND;
        pair.evaluate(watch.before + timeout_ns - 1);
        assert!(pair.events(&watch).is_empty());
        pair.evaluate(watch.after + timeout_ns);
        pair.evaluate(watch.after + timeout_ns + 1);
        assert_eq!(pair.events(&watch), [Idled]);
    }
}

#[stilra_unit::test]
fn staggered_notifications_keep_independent_creation_deadlines() {
    let mut pair = Pair::new();
    let last_input = monotonic_ns();
    pair.state.idle.last_input_ns = last_input;
    let timeout = 100_000;
    let first = pair.watch(0, timeout, false);
    let second = pair.watch(0, timeout, true);
    assert!(second.before > first.after);
    assert_eq!(pair.state.idle.last_input_ns, last_input);
    let timeout_ns = u64::from(timeout) * NANOS_PER_MILLISECOND;
    pair.evaluate(first.after + timeout_ns);
    assert_eq!(pair.events(&first), [Idled]);
    assert!(pair.events(&second).is_empty());
    pair.evaluate(second.after + timeout_ns);
    assert_eq!(pair.events(&first), [Idled]);
    assert_eq!(pair.events(&second), [Idled]);
}

#[stilra_unit::test]
fn zero_timeout_notifications_alternate_when_input_resumes() {
    for input_only in [false, true] {
        let mut pair = Pair::new();
        let watch = pair.watch(0, 0, input_only);
        assert_eq!(pair.events(&watch), [Idled]);
        pair.input();
        pair.pump();
        assert_eq!(pair.events(&watch), [Idled, Resumed, Idled]);
    }
}

#[stilra_unit::test]
fn input_restarts_a_nonzero_notification_timeout() {
    for input_only in [false, true] {
        let mut pair = Pair::new();
        pair.state.idle.last_input_ns = monotonic_ns();
        let watch = pair.watch(0, 20, input_only);
        assert!(pair.events(&watch).is_empty());
        pair.expire();
        assert_eq!(pair.events(&watch), [Idled]);
        pair.input();
        assert_eq!(pair.events(&watch), [Idled, Resumed]);
        pair.expire();
        assert_eq!(pair.events(&watch), [Idled, Resumed, Idled]);
    }
}
