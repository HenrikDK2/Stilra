//! Unit tests for GFX-ring contention filtering and VRR deadline pacing.

#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

const PERIOD_120: u64 = 8_333_333;

/// Drives one 120 Hz frame with `cpu_ns` compose time and `gpu_ns` fence wait.
fn run_gpu_frame(timing: &mut Timing, anchor: u64, cpu_ns: u64, gpu_ns: u64) -> u64 {
    timing.observe(anchor, false);
    let deadline = timing.deadline(anchor).unwrap();
    timing.wake(deadline);
    timing.woke(deadline + 40_000);
    let composed = deadline + cpu_ns;
    timing.compose_done(composed);
    let signalled = composed + gpu_ns;
    timing.gpu_done_after(signalled, None);
    let landed = timing.next_vblank(signalled);
    timing.flip_landed(landed);
    landed
}

#[test]
fn transient_gfx_ring_contention_does_not_pin_120hz_lead_to_cap() {
    let mut timing = Timing::new(120_000);
    let mut anchor = PERIOD_120;

    // Settle steady 120 Hz desktop frames (~0.3 ms CPU, ~0.25 ms GPU).
    let steady = (300_000 + 250_000 + MARGIN_NS).max(floor());
    for _ in 0..80 {
        anchor = run_gpu_frame(&mut timing, anchor, 300_000, 250_000);
    }
    assert_eq!(timing.lead(), steady);

    // Inject sporadic 6.5 ms GFX-ring contention spikes behind a heavy 3D game
    // (multiple spikes within the 64-frame window, each missing a vblank).
    for frame in 0..64 {
        let gpu_ns = if frame % 12 == 0 { 6_500_000 } else { 250_000 };
        anchor = run_gpu_frame(&mut timing, anchor, 300_000, gpu_ns);
        assert!(
            timing.lead() < cap(PERIOD_120),
            "frame {frame}: lead {} was pinned to cap {}",
            timing.lead(),
            cap(PERIOD_120)
        );
    }

    // Lead stays at steady state so clients still get most of the 8.33 ms refresh.
    assert_eq!(timing.lead(), steady);
}

#[test]
fn sustained_gpu_load_still_adapts_lead_within_four_frames() {
    let mut timing = Timing::new(120_000);
    let mut anchor = PERIOD_120;
    let steady = (300_000 + 250_000 + MARGIN_NS).max(floor());

    for _ in 0..32 {
        anchor = run_gpu_frame(&mut timing, anchor, 300_000, 250_000);
    }
    assert_eq!(timing.lead(), steady);

    // Genuine sustained 4 ms compositor GPU work shifts the rolling median within 4 frames.
    for _ in 0..8 {
        anchor = run_gpu_frame(&mut timing, anchor, 300_000, 4_000_000);
    }
    assert!(
        timing.lead() >= 4_300_000 + MARGIN_NS,
        "sustained load failed to raise lead: {}",
        timing.lead()
    );
}

#[test]
fn explicit_gpu_duration_excludes_gfx_ring_queue_wait_immediately() {
    let mut timing = Timing::new(120_000);
    for _ in 0..80 {
        timing.sample(400_000);
    }
    timing.observe(PERIOD_120, false);
    let deadline = timing.deadline(PERIOD_120).unwrap();
    timing.wake(deadline);
    timing.woke(deadline + 40_000);
    timing.compose_done(deadline + 300_000);

    // Render fence waited 6 ms in GFX ring, but hardware timestamps measured 0.2 ms GPU work.
    timing.gpu_done_measured(deadline + 6_300_000, None, Some(200_000));
    timing.flip_landed(3 * PERIOD_120);
    assert_eq!(timing.lead(), floor());
}

#[test]
fn vrr_deadline_paces_early_frames_and_never_delays_late_frames() {
    let mut timing = Timing::new(120_000);
    let last_flip = 100_000_000;
    let lead = 1_500_000;
    timing.observe(last_flip, true);

    // Anchor stays cleared for fixed-grid helpers while last_flip drives VRR pacing.
    assert_eq!(timing.predicted(), 0);
    assert_eq!(timing.after_anchor(), None);

    // Early frame right after flip: paces to last_flip + min_period - lead.
    let expected = last_flip + PERIOD_120 - lead;
    assert_eq!(
        timing.deadline_with_lead(last_flip + 200_000, lead),
        Some(expected)
    );
    assert_eq!(
        timing.vrr_deadline_with_lead(last_flip + 200_000, None, lead),
        Some(expected)
    );

    // Inside the lead window: start immediately so the flip lands at min_period.
    assert_eq!(timing.deadline_with_lead(expected, lead), None);
    assert_eq!(timing.deadline_with_lead(expected + 500_000, lead), None);

    // Late frame (already past last_flip + min_period): NEVER delay.
    assert_eq!(
        timing.deadline_with_lead(last_flip + PERIOD_120, lead),
        None
    );
    assert_eq!(
        timing.deadline_with_lead(last_flip + PERIOD_120 + 5_000_000, lead),
        None
    );
}

#[test]
fn vrr_deadline_honors_commit_target_when_early_and_ignores_when_late() {
    let mut timing = Timing::new(120_000);
    let last_flip = 200_000_000;
    let lead = 1_500_000;
    let min_present = last_flip + PERIOD_120;
    timing.observe(last_flip, true);

    // Commit target earlier than min_period clamps up to min_period.
    assert_eq!(
        timing.vrr_deadline_with_lead(last_flip + 100_000, Some(min_present - 2_000_000), lead),
        Some(min_present - lead)
    );

    // Commit target later than min_period (e.g. 60 Hz video on 120 Hz VRR) paces to target - lead.
    let target_60 = last_flip + 16_666_666;
    assert_eq!(
        timing.vrr_deadline_with_lead(last_flip + 100_000, Some(target_60), lead),
        Some(target_60 - lead)
    );

    // Already past last_flip + min_period: never delay even if a commit target is set.
    assert_eq!(
        timing.vrr_deadline_with_lead(min_present, Some(target_60), lead),
        None
    );
    assert_eq!(
        timing.vrr_deadline_with_lead(min_present + 1_000_000, Some(target_60), lead),
        None
    );
}

#[test]
fn vrr_next_vblank_async_clear_and_ultra_high_refresh_behave_safely() {
    let mut timing = Timing::new(120_000);
    let last_flip = 50_000_000;
    timing.observe(last_flip, true);
    assert_eq!(
        timing.next_vblank(last_flip + 1_000_000),
        last_flip + PERIOD_120
    );
    assert_eq!(
        timing.next_vblank(last_flip + PERIOD_120 + 4_000_000),
        last_flip + PERIOD_120 + 4_000_000
    );

    // Async (tearing) flip clears pacing anchors so next frame starts immediately.
    timing.clear_anchor();
    assert_eq!(timing.deadline(last_flip + 100_000), None);
    assert_eq!(timing.vrr_deadline(last_flip + 100_000, None), None);

    // 2 kHz display (period < floor) must not underflow in VRR mode.
    let mut ultra = Timing::new(2_000_000);
    ultra.observe(1_000_000, true);
    assert_eq!(ultra.deadline(1_000_000), None);
    assert_eq!(ultra.vrr_deadline(1_000_000, None), None);
}
