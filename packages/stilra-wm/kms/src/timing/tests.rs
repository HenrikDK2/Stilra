use super::*;

const PERIOD_120: u64 = 8_333_333;

#[test]
fn cached_peaks_match_full_history_with_ties_expiry_and_late_flips() {
    let mut lead = Lead::new();
    let mut history = [0; WINDOW];
    let mut seed = 41_u32;
    for frame in 0..4096 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let demand = u64::from(seed >> 28) * 350_000;
        history.rotate_right(1);
        history[0] = demand;
        lead.push(demand, PERIOD_120);
        if frame % 17 == 0 {
            history[0] = demand.max(lead.get(PERIOD_120) + MISS_BUMP_NS);
            lead.late_flip(PERIOD_120);
        }

        let mut sorted = history;
        sorted.sort_unstable();
        let recent = *history[..BURST].iter().max().unwrap();
        let expected = (recent.max(sorted[WINDOW - 2]) + MARGIN_NS).clamp(floor(), cap(PERIOD_120));
        assert_eq!(lead.target(PERIOD_120), expected, "frame {frame}");
    }
}

#[test]
fn lead_recovers_after_an_isolated_wake_stall_and_late_flip() {
    let mut timing = Timing::new(120_000);
    for _ in 0..100 {
        timing.sample(430_000);
    }

    timing.observe(PERIOD_120, false);
    let deadline = timing.deadline(PERIOD_120).unwrap();
    timing.wake(deadline);
    timing.woke(deadline + 4_590_000);
    timing.compose_done(deadline + 4_890_000);
    timing.gpu_done(deadline + 5_720_000);
    timing.flip_landed(3 * PERIOD_120);
    assert_eq!(timing.lead(), cap(PERIOD_120));

    for _ in 1..BURST {
        timing.sample(430_000);
        assert_eq!(timing.lead(), cap(PERIOD_120));
    }
    for _ in BURST..=64 {
        timing.sample(430_000);
    }
    assert_eq!(timing.lead(), floor());
    // At 120 Hz a commit 3 ms before refresh can now catch this frame.
    let cutoff = timing.deadline(PERIOD_120).unwrap();
    assert!(cutoff > 2 * PERIOD_120 - 3_000_000);
}

#[test]
fn sustained_load_keeps_the_next_frame_ready_at_multiple_refresh_rates() {
    for refresh in [60_000, 120_000, 240_000] {
        let mut timing = Timing::new(refresh);
        let period = timing.period;
        let demand = period / 2;
        for frame in 1..=160 {
            let anchor = frame * period;
            timing.observe(anchor, false);
            let deadline = timing.deadline(anchor).unwrap();
            let ready = deadline + demand;
            if frame > 1 {
                assert!(ready + MARGIN_NS <= anchor + period);
            }
            timing.wake(deadline);
            timing.woke(deadline);
            timing.compose_done(deadline + demand / 2);
            timing.gpu_done(ready);
            timing.flip_landed(timing.next_vblank(ready));
        }
    }
}

#[test]
fn repeated_gpu_bursts_keep_their_margin_across_window_wraps() {
    let mut timing = Timing::new(120_000);
    for _ in 0..8 {
        timing.sample(4_000_000);
        for _ in 0..23 {
            timing.sample(430_000);
        }
        timing.sample(4_000_000);
        for _ in 0..23 {
            timing.sample(430_000);
            assert!(timing.lead() >= 4_000_000 + MARGIN_NS);
        }
    }
}

#[test]
fn late_flip_without_a_long_fence_still_raises_the_next_lead() {
    let mut timing = Timing::new(120_000);
    timing.observe(PERIOD_120, false);
    let deadline = timing.deadline(PERIOD_120).unwrap();
    timing.wake(deadline);
    timing.woke(deadline);
    timing.frame_done(deadline + 100_000);
    let before = timing.lead();
    timing.flip_landed(3 * PERIOD_120);
    assert!(timing.lead() >= before + MISS_BUMP_NS);
}

#[test]
fn lead_stays_bounded_and_decays() {
    let mut timing = Timing::new(120_000);
    timing.sample(20_000_000);
    assert_eq!(timing.lead(), PERIOD_120 / 10 * 7);

    for _ in 0..200 {
        timing.sample(100_000);
    }

    assert_eq!(timing.lead(), floor());
}

#[test]
fn lead_cap_never_drops_below_the_floor() {
    // A 1 kHz output has a 1 ms period: the floor wins over the 70 % cap.
    let mut timing = Timing::new(1_000_000);
    timing.sample(u64::MAX / 2);
    assert_eq!(timing.lead(), floor());
}

#[test]
fn client_dependency_wait_does_not_raise_the_lead() {
    let mut timing = Timing::new(120_000);
    for _ in 0..100 {
        timing.sample(430_000);
    }
    timing.observe(PERIOD_120, false);
    let deadline = timing.deadline(PERIOD_120).unwrap();
    timing.wake(deadline);
    timing.woke(deadline + 50_000);
    timing.compose_done(deadline + 300_000);
    // A game's frame finishes 4 ms late; the wm's own GPU work then takes 0.2 ms.
    let signal = deadline + 4_300_000;
    timing.gpu_done_after(signal + 200_000, Some(signal));
    assert_eq!(timing.lead(), floor().max(timing.lead().min(2_000_000)));
    assert!(timing.lead() < 3_000_000, "lead {}", timing.lead());
}

#[test]
fn floor_switch_lowers_only_the_floor_and_misses_still_widen() {
    // opt-switch: owner=lead since=2026-12-16
    let expected = if stilra_sys::opt!("kms-lead-floor-1ms") {
        1_000_000
    } else {
        2_000_000
    };
    assert_eq!(floor(), expected);

    let mut timing = Timing::new(120_000);
    for _ in 0..200 {
        timing.sample(430_000);
    }
    // Demand 0.43 ms plus the 0.5 ms margin is below both floors.
    assert_eq!(timing.lead(), floor());

    timing.observe(PERIOD_120, false);
    let deadline = timing.deadline(PERIOD_120).unwrap();
    timing.wake(deadline);
    timing.woke(deadline);
    timing.frame_done(deadline + 100_000);
    timing.flip_landed(3 * PERIOD_120);
    assert!(timing.lead() >= floor() + MISS_BUMP_NS);
    assert!(timing.lead() <= cap(PERIOD_120));
}
