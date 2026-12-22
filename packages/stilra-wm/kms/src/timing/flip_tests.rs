//! When frames land on a display that takes them some time before the flip timestamp.

use super::{fake_display::FakeDisplay, *};

const PERIOD_120: u64 = 8_333_333;

/// A flip the display lands late widens the lead only when the compositor's own work
/// ran up to the vblank; once flips land on time it shrinks back.
#[test]
fn the_lead_grows_for_a_late_own_frame_not_for_a_late_display() {
    let mut timing = Timing::new(120_000);
    let mut display = FakeDisplay::new(&timing);

    for _ in 0..100 {
        display.frame(&mut timing, 430_000);
    }
    let steady = timing.lead();
    assert_eq!(steady, floor());

    // The frame was ready in time; the display held the flip back.
    display.delay = PERIOD_120;
    for _ in 0..4 {
        display.frame(&mut timing, 430_000);
    }
    assert_eq!(timing.lead(), steady);

    // Our own frame ran up to the vblank and landed late.
    display.frame(&mut timing, PERIOD_120 - 1_000_000);
    assert!(timing.lead() > steady, "lead {}", timing.lead());

    display.delay = 0;
    for _ in 0..200 {
        display.frame(&mut timing, 430_000);
    }
    assert_eq!(timing.lead(), floor());
}

/// Lines shown and scanned: CTA 1080p, reduced blanking, and a mode that sends its
/// lines at a quarter of the time to have the picture sooner.
const MODES: [(u16, u16); 4] = [(1080, 1125), (1440, 1481), (1440, 1525), (1080, 4500)];

#[test]
fn frames_are_ready_before_the_blanking_starts() {
    for refresh_mhz in [60_000, 144_000] {
        for (visible, total) in MODES {
            let mut timing = Timing::new(refresh_mhz).blanking(visible, total);
            let period = timing.period;
            let blank = period * u64::from(total - visible) / u64::from(total);
            let mut display = FakeDisplay::blanking(&timing, blank);
            let mut last = display.frame(&mut timing, 400_000);

            for frame in 0..300 {
                let landed = display.frame(&mut timing, 400_000);
                assert_eq!(
                    landed - last,
                    period,
                    "frame {frame} late with {visible} of {total} lines at {refresh_mhz} mHz"
                );
                last = landed;
            }

            // With most of the refresh blank there is no time to wait: frames start at
            // once and measure nothing.
            if blank < period / 2 {
                assert_eq!(timing.lead(), floor(), "no longer lead than needed");
            }
        }
    }
}

#[test]
fn a_frame_that_ran_into_the_blanking_widens_the_lead() {
    let mut timing = Timing::new(60_000).blanking(1080, 1125);
    let blank = timing.period * 45 / 1125;
    let mut display = FakeDisplay::blanking(&timing, blank);
    for _ in 0..100 {
        display.frame(&mut timing, 400_000);
    }
    let steady = timing.lead();

    // Ready between the start of the blanking and the timestamp at its end.
    display.frame(&mut timing, steady + blank / 2);
    assert!(timing.lead() > steady + MARGIN_NS + blank / 2);
}

#[test]
fn a_flip_reported_inside_the_blanking_aims_at_the_next_one() {
    let mut timing = Timing::new(60_000).blanking(1080, 1125);
    let (period, blank) = (timing.period, timing.period * 45 / 1125);
    timing.observe(10 * period, false);

    // The kernel's timestamp is the end of the blanking, so it can lie ahead.
    let latch = 11 * period - blank;
    for now in [10 * period - blank + 1, 10 * period, 10 * period + 5] {
        assert_eq!(timing.deadline_with_lead(now, 1000), Some(latch - 1000));
    }
    // Too late for that one: neither start at once nor aim at the past.
    let after = timing.deadline_with_lead(latch, 1000);
    assert_eq!(after, Some(latch + period - 1000));
}

#[test]
fn modes_without_usable_line_counts_and_variable_refresh_have_no_blanking() {
    for (visible, total) in [(1080, 0), (0, 1125), (1080, 1080), (1125, 1080), (0, 0)] {
        let mut timing = Timing::new(60_000).blanking(visible, total);
        timing.observe(0, false);
        assert_eq!(
            timing.deadline_with_lead(0, 1000),
            Some(timing.period - 1000)
        );
    }

    let mut plain = Timing::new(144_000);
    let mut variable = Timing::new(144_000).blanking(1440, 1525);
    for timing in [&mut plain, &mut variable] {
        timing.observe(1000, true);
    }
    for now in [1000, 500_000, 6_000_000, 9_000_000] {
        assert_eq!(plain.deadline(now), variable.deadline(now));
        assert_eq!(plain.next_vblank(now), variable.next_vblank(now));
    }
}
