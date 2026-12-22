use super::*;
use std::{sync::Arc, time::Duration};

#[test]
fn only_first_success_primes_rates_from_the_observation_time() {
    let start = 10_000_000_000;
    let mut first = Snapshot::default();
    Arc::make_mut(&mut first.detail.current).at = Duration::from_nanos(start);
    first.detail.history.push(Arc::clone(&first.detail.current));
    let reply = Ok(first.clone());
    let next = |delay| next_sample(start + delay, &Snapshot::default(), &reply);
    assert!((start + 100_000_000..=start + 250_000_000).contains(&next(0)));
    assert_eq!(next(0), next(80_000_000));
    assert_eq!(next_sample(start, &first, &reply), start + SAMPLE_NS);
    let failed = Err(io::Error::other("unavailable"));
    assert_eq!(
        next_sample(start, &Snapshot::default(), &failed),
        start + SAMPLE_NS
    );
}

#[test]
fn graph_deadline_stays_armed_while_the_frame_callback_is_outstanding() {
    // The deadline does not depend on the callback, so one arming covers the frame.
    assert_eq!(graph_wake(Some(SAMPLE_NS), 0), Some(SAMPLE_NS));
    // A passed time waits for the callback instead of spinning.
    assert_eq!(graph_wake(Some(SAMPLE_NS), SAMPLE_NS), None);
    assert_eq!(graph_wake(None, 0), None);
}
