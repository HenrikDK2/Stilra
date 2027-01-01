#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::{GpuModel, Kind, parse::text_kind};
use crate::timing::Timing;

const REFRESH_MHZ: i32 = 120_000;
const PERIOD: u64 = 8_333_333;

/// The real repaint deadline and lead logic of `Timing` against a 120 Hz display whose frames
/// finish `model` GPU time after the repaint deadline. Returns missed vblanks, counted as the
/// profile gauges count them.
fn missed(model: &mut GpuModel, frames: usize) -> u64 {
    let mut timing = Timing::new(REFRESH_MHZ);
    let mut vblank = PERIOD;
    let mut missed = 0;

    for _ in 0..frames {
        timing.observe(vblank, false);
        let deadline = timing.deadline(vblank).unwrap();
        let expected = timing.next_vblank(deadline);
        let compose = 100_000;
        let ready = deadline + compose + model.next(None).unwrap();

        timing.wake(deadline);
        timing.woke(deadline);
        timing.compose_done(deadline + compose);
        timing.gpu_done(ready);
        let landed = timing.next_vblank(ready);
        timing.flip_landed(landed);

        if landed > expected + PERIOD / 2 {
            missed += (landed - expected + PERIOD / 2) / PERIOD;
        }
        vblank = landed;
    }

    missed
}

fn model(spec: &str, seed: u64) -> GpuModel {
    GpuModel::new(spec, seed, PERIOD).unwrap()
}

fn trace_model(text: &str) -> GpuModel {
    GpuModel {
        kind: text_kind(text).unwrap(),
        state: 1,
        frame: 0,
    }
}

#[test]
fn a_known_gpu_model_gives_the_expected_miss_count() {
    // The lead stays within 1 ms (floor) and 5.83 ms (70% cap) of the 8.33 ms period, so with
    // 0.1 ms compose a 0.5 ms frame always fits and a 6 or 9 ms frame always lands one late.
    assert_eq!(missed(&mut model("fixed:0.5", 1), 240), 0);
    assert_eq!(missed(&mut model("fixed:9", 1), 240), 240);
    // One 6 ms frame in every ten: 24 of 240 frames each miss one vblank.
    let trace = "0.5\n0.5\n0.5\n0.5\n0.5\n0.5\n0.5\n0.5\n0.5\n6\n";
    assert_eq!(missed(&mut trace_model(trace), 240), 24);
}

#[test]
fn synthetic_profiles_rank_by_budget_and_repeat_per_seed() {
    let frames = 1200;
    assert_eq!(missed(&mut model("under", 7), frames), 0);
    let bursty = missed(&mut model("bursty", 7), frames);
    // Ten bursts of six frames over a period each miss at least one vblank.
    assert!(bursty >= 60, "bursty missed {bursty}");
    assert_eq!(bursty, missed(&mut model("bursty", 7), frames));

    let sequence = |seed| -> Vec<u64> {
        let mut model = model("near", seed);
        (0..64).map(|_| model.next(None).unwrap()).collect()
    };
    assert_eq!(sequence(3), sequence(3));
    assert_ne!(sequence(3), sequence(4));
    assert!(
        sequence(3)
            .iter()
            .all(|ns| (PERIOD * 45 / 100..=PERIOD * 80 / 100).contains(ns))
    );
}

#[test]
fn distribution_files_take_percentiles_or_a_trace() {
    let Kind::Percentiles(points) = text_kind("# owner capture\np50 2.5\np0 1\np99.9 9\n").unwrap()
    else {
        panic!("percentiles expected");
    };
    assert_eq!(
        points,
        [
            (0.0, 1_000_000),
            (0.5, 2_500_000),
            (99.9 / 100.0, 9_000_000)
        ]
    );
    let mut trace = trace_model("2\n3.5\n");
    let frames: Vec<_> = (0..3).map(|_| trace.next(None)).collect();
    assert_eq!(frames, [Some(2_000_000), Some(3_500_000), Some(2_000_000)]);

    for bad in ["", "p50 1\n2\n", "p150 1\n", "x 1\n", "-1\n"] {
        assert!(text_kind(bad).is_err(), "{bad:?}");
    }
    assert!(GpuModel::new("/nonexistent/model", 1, PERIOD).is_err());
}

#[test]
fn counters_scale_measured_work_and_need_it() {
    let mut counters = model("counters:2.5", 1);
    assert_eq!(counters.next(Some(1_000_000)), Some(2_500_000));
    assert_eq!(counters.next(None), None);
    assert_eq!(model("counters", 1).next(Some(7)), Some(7));
}
