use super::*;

const PERIOD_120: u64 = 8_333_333;
const PERIOD_60: u64 = 16_666_666;

/// Frames where the timer wakes `jitter` late and the frame needs `gpu` more.
fn run(period: u64, adaptive: bool, jitter: u64, gpu: u64) -> (u32, u64) {
    let mut timing = Timing::new((1_000_000_000_000 / period) as i32);
    let (mut misses, mut lead_sum) = (0, 0);
    timing.observe(0, false);

    for frame in 1..=700_u64 {
        let now = (frame - 1) * period + 1;
        let deadline = timing.deadline(now).unwrap();
        let vblank = timing.next_vblank(deadline);
        lead_sum += vblank - deadline;
        let done = deadline + jitter + gpu;

        let landed = if done <= vblank {
            vblank
        } else {
            vblank + period
        };
        misses += u32::from(landed != vblank);

        if adaptive {
            timing.wake(deadline);
            timing.frame_done(done);
            timing.flip_landed(landed);
        }

        timing.observe(vblank, false);
    }

    (misses, lead_sum / 700)
}

#[test]
fn slow_gpu_misses_fewer_than_fixed_lead() {
    // Owner evidence: 3.9 ms wake delay plus ~2 ms of fence exceeds the fixed 4 ms lead.
    let (fixed, _) = run(PERIOD_60, false, 3_900_000, 2_000_000);
    let (adaptive, _) = run(PERIOD_60, true, 3_900_000, 2_000_000);
    assert_eq!(fixed, 700);
    assert!(adaptive <= 5, "adaptive {adaptive} fixed {fixed}");
}

#[test]
fn fast_gpu_adds_no_latency() {
    for period in [PERIOD_60, PERIOD_120] {
        let (fixed_misses, fixed_lead) = run(period, false, 300_000, 200_000);
        let (misses, lead) = run(period, true, 300_000, 200_000);
        assert_eq!((misses, fixed_misses), (0, 0));
        assert!(lead < fixed_lead, "lead {lead} vs fixed {fixed_lead}");
    }
}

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
