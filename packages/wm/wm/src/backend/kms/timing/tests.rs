use super::*;

const PERIOD_120: u64 = 8_333_333;
#[test]
fn lead_stays_bounded_and_decays() {
    let mut timing = Timing::new(120_000);
    timing.sample(20_000_000);
    assert_eq!(timing.lead(), PERIOD_120 / 10 * 7);

    for _ in 0..200 {
        timing.sample(100_000);
    }

    assert_eq!(timing.lead(), MIN_LEAD_NS);
}

#[test]
fn lead_cap_never_drops_below_the_floor() {
    // A 1 kHz output has a 1 ms period: the floor wins over the 70 % cap.
    let mut timing = Timing::new(1_000_000);
    timing.sample(u64::MAX / 2);
    assert_eq!(timing.lead(), MIN_LEAD_NS);
}
