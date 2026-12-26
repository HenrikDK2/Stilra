use super::{Scroller, Tuning};

const FRAME: u64 = 16_666_667;
const MS: u64 = 1_000_000;

fn scroller(max: f64) -> Scroller {
    let mut scroller = Scroller::new(Tuning::default());
    scroller.set_range(max);

    scroller
}

/// Run 60 Hz frames until idle; returns the per-frame positions and the end time.
fn run(scroller: &mut Scroller, mut now: u64) -> (Vec<f64>, u64) {
    let mut trace = Vec::new();

    while scroller.tick(now + FRAME) {
        now += FRAME;
        trace.push(scroller.position());
        assert!(trace.len() < 600, "never settles");
    }

    (trace, now + FRAME)
}

#[test]
fn single_notch_eases_out_and_settles_on_whole_pixels() {
    let mut s = scroller(5000.0);
    s.wheel(0, 1.0);
    let (trace, end) = run(&mut s, 0);

    assert!(
        trace.windows(2).all(|w| w[1] >= w[0]),
        "monotonic: {trace:?}"
    );
    let steps: Vec<f64> = trace.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(
        steps.windows(2).all(|w| w[1] <= w[0] + 1e-9),
        "decelerating: {steps:?}"
    );
    assert_eq!(s.position(), 72.0);
    assert!(!s.animating());
    assert!(
        (100 * MS..260 * MS).contains(&end),
        "settled after {} ms",
        end / MS
    );
}

#[test]
fn notch_burst_accelerates_then_flywheel_resets_after_pause() {
    let mut slow = scroller(100_000.0);
    let mut fast = scroller(100_000.0);

    for i in 0..8 {
        slow.wheel(i * 400 * MS, 1.0);
        fast.wheel(i * 40 * MS, 1.0);
    }

    run(&mut slow, 7 * 400 * MS);
    run(&mut fast, 7 * 40 * MS);
    assert_eq!(slow.position(), 8.0 * 72.0, "slow notches stay 1:1");
    assert!(
        fast.position() > 8.0 * 72.0 * 1.8,
        "fast burst accelerates: {}",
        fast.position()
    );
    assert!(fast.position() < 8.0 * 72.0 * 4.0 + 1.0, "capped at 4x");
}

#[test]
fn pause_resets_streak() {
    let mut s = scroller(100_000.0);
    s.wheel(0, 1.0);
    s.wheel(50 * MS, 1.0);
    let before = s.goal();
    s.wheel(2_000 * MS, 1.0);
    assert_eq!(
        s.goal() - s.position(),
        72.0,
        "after a pause one notch is one step: {before}"
    );
}

#[test]
fn reversal_retargets_with_continuous_position_and_velocity() {
    let mut s = scroller(5000.0);
    s.wheel(0, 3.0);
    s.tick(60 * MS);
    let (position, velocity) = (s.position(), s.velocity());
    s.wheel(60 * MS, -1.0);
    assert_eq!((s.position(), s.velocity()), (position, velocity));
    run(&mut s, 60 * MS);
    assert_eq!(s.position(), 216.0 - 72.0);
}

#[test]
fn hires_wheel_notches_sum_like_whole_notches() {
    let mut whole = scroller(5000.0);
    let mut hires = scroller(5000.0);
    whole.wheel(0, 1.0);

    for i in 0..8 {
        hires.wheel(i * 2 * MS, 1.0 / 8.0);
    }

    run(&mut whole, 0);
    run(&mut hires, 14 * MS);
    assert!(
        (hires.position() - whole.position()).abs() <= 72.0 * 0.25,
        "{}",
        hires.position()
    );
}

#[test]
fn clamps_at_both_edges_without_overshoot() {
    let mut s = scroller(100.0);
    s.wheel(0, 5.0);
    let (trace, _) = run(&mut s, 0);
    assert!(trace.iter().all(|p| (0.0..=100.0).contains(p)));
    assert_eq!(s.position(), 100.0);

    s.wheel(1_000 * MS, -9.0);
    run(&mut s, 1_000 * MS);
    assert_eq!(s.position(), 0.0);
}

#[test]
fn range_shrink_mid_animation_clamps_without_a_jump_elsewhere() {
    let mut s = scroller(1000.0);
    s.wheel(0, 4.0);
    s.tick(40 * MS);
    let at = s.position();
    s.set_range(5000.0);
    assert_eq!(s.position(), at, "growing the range never moves content");
    s.set_range(100.0);
    run(&mut s, 40 * MS);
    assert_eq!(s.position(), 100.0);
}

fn swipe(scroller: &mut Scroller, start: u64, speed: f64, frames: u64) -> u64 {
    let mut now = start;

    for _ in 0..frames {
        now += FRAME;
        scroller.pan(now, speed * FRAME as f64 * 1e-9);
    }

    now
}

#[test]
fn touchpad_tracks_one_to_one_then_flings_with_exponential_decay() {
    let mut s = scroller(100_000.0);
    let lift = swipe(&mut s, 0, 1500.0, 12);
    let at_lift = s.position();
    assert!(
        (at_lift - 12.0 * 25.0).abs() < 0.01,
        "1:1 tracking: {at_lift}"
    );
    assert!(!s.animating(), "finger held costs no frames");

    s.stop(lift + 5 * MS);
    assert!(
        (s.velocity() - 1500.0).abs() < 100.0,
        "release velocity {}",
        s.velocity()
    );
    let (trace, _) = run(&mut s, lift + 5 * MS);
    let travelled = s.position() - at_lift;
    assert!(
        (travelled - 1500.0 / 4.0).abs() < 40.0,
        "fling length v/k: {travelled}"
    );
    assert!(trace.windows(2).all(|w| w[1] >= w[0]));
}

#[test]
fn resting_before_lift_does_not_fling() {
    let mut s = scroller(100_000.0);
    let lift = swipe(&mut s, 0, 1500.0, 12);
    s.stop(lift + 200 * MS);
    assert!(!s.animating());
}

#[test]
fn grab_stops_a_fling_in_place() {
    let mut s = scroller(100_000.0);
    let lift = swipe(&mut s, 0, 1500.0, 12);
    s.stop(lift);
    s.tick(lift + 100 * MS);
    let at = s.position();
    s.grab(lift + 100 * MS);
    assert!(!s.animating());
    assert_eq!(s.position(), at);
}

#[test]
fn fling_into_the_edge_stops_dead() {
    let mut s = scroller(300.0);
    let lift = swipe(&mut s, 0, 3000.0, 6);
    s.stop(lift);
    run(&mut s, lift);
    assert_eq!(s.position(), 300.0);
    assert_eq!(s.velocity(), 0.0);
}

#[test]
fn keyboard_and_reveal_share_the_spring_and_chain_from_the_goal() {
    let mut s = scroller(5000.0);
    s.scroll_by(0, 400.0);
    s.scroll_by(10 * MS, 400.0);
    assert_eq!(s.goal(), 800.0);
    run(&mut s, 10 * MS);
    assert_eq!(s.position(), 800.0);

    s.scroll_to(2_000 * MS, 200.0);
    let (trace, _) = run(&mut s, 2_000 * MS);
    assert!(trace.windows(2).all(|w| w[1] <= w[0]));
    assert_eq!(s.position(), 200.0);
}

#[test]
fn far_reveal_jumps_most_of_the_way_then_animates() {
    let mut s = scroller(1_000_000.0);
    s.scroll_to(0, 500_000.0);
    assert_eq!(s.position(), 500_000.0 - 3000.0);
    run(&mut s, 0);
    assert_eq!(s.position(), 500_000.0);

    s.scroll_to(1_000 * MS, 0.0);
    assert_eq!(s.position(), 3000.0);
}

#[test]
fn reduced_motion_jumps_and_never_flings_but_still_tracks_fingers() {
    let mut s = Scroller::new(Tuning::reduced());
    s.set_range(5000.0);
    s.wheel(0, 2.0);
    assert_eq!((s.position(), s.animating()), (144.0, false));
    s.scroll_to(MS, 1000.0);
    assert_eq!((s.position(), s.animating()), (1000.0, false));

    let lift = swipe(&mut s, 2 * MS, 1500.0, 12);
    assert!(s.position() > 1200.0);
    s.stop(lift);
    assert!(!s.animating());
}

#[test]
fn idle_scroller_asks_for_no_frames() {
    let mut s = scroller(5000.0);
    s.wheel(0, 1.0);
    let (_, end) = run(&mut s, 0);
    let (trace, _) = run(&mut s, end + 10_000 * MS);
    assert!(trace.is_empty() && !s.animating());
}

#[test]
fn identical_timestamp_samples_produce_finite_release_velocity() {
    let mut s = scroller(5000.0);
    s.pan(100 * MS, 1.0);
    s.pan(100 * MS, 1.0);
    s.stop(100 * MS);
    assert!(s.position().is_finite());
    assert!(s.velocity.is_finite());
    assert!(s.velocity.abs() < s.tuning.fling_max);
}

#[test]
fn wheel_acceleration_counts_complete_detents() {
    let mut whole = scroller(5000.0);
    let mut fine = scroller(5000.0);
    for notch in 0..4 {
        whole.wheel(notch * 16 * MS, 1.0);
        for part in 0..8 {
            fine.wheel((notch * 16 + part * 2) * MS, 0.125);
        }

        assert_eq!(whole.goal(), fine.goal());
    }
}

#[test]
fn fractional_events_crossing_detents_use_both_gains() {
    let mut whole = scroller(5000.0);
    let mut fine = scroller(5000.0);
    for step in 0..3 {
        whole.wheel(step * 10 * MS, 1.0);
    }

    for step in 0..4 {
        fine.wheel(step * 8 * MS, 0.75);
    }

    assert_eq!(whole.goal(), fine.goal());
}
