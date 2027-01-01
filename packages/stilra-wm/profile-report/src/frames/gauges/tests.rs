#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

fn sample(name: &'static str, timestamp_ns: u64, args: [u64; 4]) -> Sample {
    Sample {
        name,
        timestamp_ns,
        args,
        duration_ns: None,
        thread: 0,
        counter: false,
    }
}

fn gauges(samples: &[Sample], app_ids: &BTreeMap<u64, String>) -> Gauges {
    let mut gauges = Gauges::default();
    gauges.finish(samples, app_ids);
    gauges
}

#[test]
fn percentiles_use_nearest_rank() {
    let values: Vec<u64> = (1..=1000).collect();
    assert_eq!(percentile(&values, 0.5), Some(500));
    assert_eq!(percentile(&values, 0.99), Some(990));
    assert_eq!(percentile(&values, 0.999), Some(999));
    assert_eq!(percentile(&[], 0.5), None);
}

#[test]
fn input_latency_counts_the_first_frame_per_device_type_once() {
    let mut gauges = Gauges::default();
    gauges.input(Device::Keyboard, 10, 5_000_000);
    gauges.input(Device::Keyboard, 10, 21_000_000);
    gauges.input(Device::Keyboard, 11, 7_000_000);
    gauges.input(Device::Mouse, 12, 3_000_000);

    assert_eq!(
        gauges.input_latencies(Device::Keyboard),
        [5_000_000, 7_000_000]
    );
    assert_eq!(gauges.input_latencies(Device::Mouse), [3_000_000]);
    assert!(gauges.input_latencies(Device::Other).is_empty());
}

#[test]
fn other_evdev_devices_answer_at_the_next_flip_inside_the_window() {
    let samples = [
        // EV_ABS (3) is "other"; EV_KEY and EV_REL reach the dispatch link instead.
        sample("evdev-input", 1_000, [1_000, 3, 0, 2]),
        sample("evdev-input", 1_100, [1_100, 1, 30, 0]),
        sample("evdev-input", 1_200, [1_200, 2, 0, 1]),
        sample("evdev-input", 900_000_000, [900_000_000, 3, 0, 2]),
        sample("page-flip", 5_000, [1, 4_000, 3, 0]),
    ];
    let gauges = gauges(&samples, &BTreeMap::new());
    // The late event has no flip within the window and is left out.
    assert_eq!(gauges.input_latencies(Device::Other), [3_000]);
    assert!(gauges.input_latencies(Device::Keyboard).is_empty());
}

#[test]
fn frame_pacing_counts_missed_vblanks_and_judder() {
    let period = 16_000_000;
    let mut gauges = Gauges::default();
    // Steady, one skipped vblank (interval 2 periods), then steady again.
    for (presented, sequence) in [
        (period, 1),
        (2 * period, 2),
        (4 * period, 4),
        (5 * period, 5),
        (6 * period, 6),
    ] {
        gauges.present(0, period, presented, sequence, Pacing::pending(None, None));
    }

    assert_eq!(gauges.missed_vblanks(), 1);
    // The 1 -> 2 period step and the 2 -> 1 period step change by exactly one refresh: not judder.
    assert_eq!(gauges.judder(), 0);
    assert_eq!(gauges.frame_time(0.99), Some(2 * period));

    // A step of 1 -> 3 periods changes the interval by two refresh periods.
    gauges.present(0, period, 9 * period, 9, Pacing::pending(None, None));
    assert_eq!(gauges.judder(), 1);
    assert_eq!(gauges.missed_vblanks(), 3);
    assert_eq!(gauges.frame_time(0.999), Some(3 * period));
}

#[test]
fn frame_pacing_tracks_each_output_apart() {
    let mut gauges = Gauges::default();
    gauges.present(0, 16_000_000, 1_000, 1, Pacing::pending(None, None));
    gauges.present(1, 16_000_000, 5_000, 1, Pacing::pending(None, None));
    gauges.present(0, 16_000_000, 17_001_000, 2, Pacing::pending(None, None));
    assert_eq!(gauges.missed_vblanks(), 0);
    assert_eq!(gauges.frame_time(0.5), Some(17_000_000));
}

#[test]
fn time_to_interactive_spans_end_at_the_first_present_of_the_new_surface() {
    let samples = [
        // An older surface, presented after the request, is not the answer.
        sample("client-commit", 10, [5, 0, 0, 0]),
        sample("ux-request", 1_000, [1, 0, 0, 0]),
        sample("frame-surface", 1_500, [1, 0, 5, 1]),
        sample("page-flip", 1_600, [1, 1_550, 1, 0]),
        // The launcher surface: first commit after the request, presented in frame 2.
        sample("client-commit", 2_000, [9, 0, 0, 0]),
        sample("frame-surface", 2_500, [2, 0, 9, 1]),
        sample("page-flip", 3_100, [2, 3_000, 2, 0]),
        sample("ux-request", 10_000, [5, 0, 0, 0]),
        sample("page-flip", 12_000, [3, 11_500, 3, 0]),
    ];
    let gauges = gauges(&samples, &BTreeMap::from([(9, "stilra-seek".into())]));
    assert_eq!(gauges.span("launcher-open"), [2_000]);
    assert_eq!(gauges.span("workspace-switch"), [1_500]);
    assert!(gauges.span("notification").is_empty());
}

#[test]
fn files_portal_and_notification_open_from_the_first_commit_without_a_request() {
    let app_ids = BTreeMap::from([
        (1, "files".to_owned()),
        (2, "org.stilra.portal.picker".to_owned()),
        (3, "notifications".to_owned()),
        (4, "terminal".to_owned()),
    ]);
    let mut samples = Vec::new();

    for (index, surface) in [1u64, 2, 3, 4].into_iter().enumerate() {
        let frame = index as u64 + 1;
        let commit = frame * 10_000;
        samples.push(sample("client-commit", commit, [surface, 0, 0, 0]));
        samples.push(sample(
            "frame-surface",
            commit + 100,
            [frame, 0, surface, 1],
        ));
        samples.push(sample(
            "page-flip",
            commit + 900,
            [frame, commit + frame * 1_000, frame, 0],
        ));
    }

    let gauges = gauges(&samples, &app_ids);
    assert_eq!(gauges.span("file-manager-open"), [1_000]);
    assert_eq!(gauges.span("portal-dialog"), [2_000]);
    assert_eq!(gauges.span("notification"), [3_000]);
}

#[test]
fn session_transitions_are_spans_from_their_request() {
    let mut samples = vec![
        sample("ux-request", 100, [6, 0, 0, 0]),
        sample("client-commit", 150, [20, 0, 0, 0]),
        sample("frame-surface", 160, [1, 0, 20, 1]),
        sample("page-flip", 170, [1, 700, 1, 0]),
        sample("ux-request", 1_000, [7, 0, 0, 0]),
        sample("client-commit", 1_100, [21, 0, 0, 0]),
        sample("frame-surface", 1_150, [2, 0, 21, 1]),
        sample("page-flip", 1_160, [2, 4_000, 2, 0]),
    ];

    for (index, kind) in [8u64, 9, 10, 11].into_iter().enumerate() {
        let at = 10_000 * (index as u64 + 1);
        samples.push(sample("ux-request", at, [kind, 0, 0, 0]));
        samples.push(sample(
            "page-flip",
            at + 50,
            [index as u64 + 3, at + 500 + kind, 9, 0],
        ));
    }

    let gauges = gauges(&samples, &BTreeMap::new());
    assert_eq!(gauges.span("greeter-ready"), [600]);
    assert_eq!(gauges.span("login-first-frame"), [3_000]);
    assert_eq!(gauges.span("resume"), [508]);
    assert_eq!(gauges.span("vt-switch"), [509]);
    assert_eq!(gauges.span("output-hotplug"), [510]);
    assert_eq!(gauges.span("mode-change"), [511]);
}

#[test]
fn a_request_with_no_matching_frame_gives_no_span() {
    let samples = [sample("ux-request", 100, [8, 0, 0, 0])];
    assert!(gauges(&samples, &BTreeMap::new()).span("resume").is_empty());
}

#[test]
fn the_json_has_every_gauge_and_nulls_for_the_unobserved() {
    let mut gauges = Gauges::default();
    gauges.input(Device::Mouse, 1, 2_000);
    let mut out = Vec::new();
    gauges.write(&mut out).unwrap();
    let text = String::from_utf8(out).unwrap();
    let text = format!("{{\"x\":0{text}}}");

    for needle in [
        r#""mouse":{"n":1,"p50_ns":2000,"p99_ns":2000,"p999_ns":2000}"#,
        r#""keyboard":{"n":0,"p50_ns":null"#,
        r#""frame_pacing":{"frames":0,"missed_vblanks":0,"judder":0,"p50_ns":null,"p99_ns":null,"p999_ns":null}"#,
        r#""simulated_display":{"frames":0,"host_late_frames":0,"render_start_slack":{"p50_ns":null,"p01_ns":null}}"#,
        r#""launcher-open":{"n":0"#,
        r#""mode-change":{"n":0"#,
    ] {
        assert!(text.contains(needle), "{needle} in {text}");
    }
}

#[test]
fn simulated_frames_give_render_start_slack_and_host_late_frames() {
    let mut samples: Vec<_> = (1..=100)
        .map(|n| sample("sim-gpu-frame", n, [n, 10_000, 0, 10_000 + n * 1_000]))
        .collect();
    samples.push(sample("sim-gpu-late", 0, [7, 1, 2, 0]));
    let mut out = Vec::new();
    let gauges = gauges(&samples, &BTreeMap::new());
    gauges.write(&mut out).unwrap();
    let text = String::from_utf8(out).unwrap();

    assert_eq!(gauges.simulated_frames(), 100);
    let want = r#""simulated_display":{"frames":100,"host_late_frames":1,"render_start_slack":{"p50_ns":50000,"p01_ns":1000}}"#;
    assert!(text.contains(want), "{text}");
}

#[test]
fn an_idle_gap_is_neither_a_missed_vblank_nor_judder() {
    let period = 16_000_000;
    let mut gauges = Gauges::default();
    gauges.present(0, period, period, 1, Pacing::pending(Some(period), None));
    gauges.present(
        0,
        period,
        2 * period,
        2,
        Pacing::pending(Some(2 * period), None),
    );
    // Nothing was pending for 50 vblanks; the next frame's content arrives after the last flip.
    let arrival = 2 * period + 1_000;
    gauges.present(
        0,
        period,
        52 * period,
        52,
        Pacing::pending(Some(52 * period), Some(arrival)),
    );
    gauges.present(
        0,
        period,
        53 * period,
        53,
        Pacing::pending(Some(53 * period), None),
    );

    assert_eq!(gauges.missed_vblanks(), 0);
    assert_eq!(gauges.judder(), 0);
    assert_eq!(gauges.frame_time(0.999), Some(period));

    // A frame with nothing pending presents nothing new and counts for nothing.
    let idle = Pacing {
        target: Some(60 * period),
        pending_since: None,
        content: false,
    };
    gauges.present(0, period, 70 * period, 70, idle);
    assert_eq!(gauges.missed_vblanks(), 0);
}

#[test]
fn a_frame_is_missed_only_after_its_planned_target() {
    let period = 16_000_000;
    let mut gauges = Gauges::default();
    gauges.present(0, period, period, 1, Pacing::pending(Some(period), None));
    // On its planned vblank after an input: not missed, however the sequence jumped.
    gauges.present(
        0,
        period,
        4 * period,
        4,
        Pacing::pending(Some(4 * period), Some(0)),
    );
    assert_eq!(gauges.missed_vblanks(), 0);
    // Two vblanks after its plan, within tolerance of the third.
    gauges.present(
        0,
        period,
        7 * period + 1_000,
        7,
        Pacing::pending(Some(5 * period), Some(0)),
    );
    assert_eq!(gauges.missed_vblanks(), 2);
}

#[test]
fn launcher_skips_notification_and_consumes_each_surface_once() {
    let samples = [
        sample("ux-request", 1, [1, 0, 0, 0]),
        sample("ux-request", 2, [1, 0, 0, 0]),
        sample("client-commit", 3, [7, 0, 0, 0]),
        sample("frame-surface", 4, [1, 0, 7, 1]),
        sample("page-flip", 5, [1, 5, 0, 0]),
        sample("client-commit", 6, [8, 0, 0, 0]),
        sample("frame-surface", 7, [2, 0, 8, 1]),
        sample("page-flip", 8, [2, 8, 0, 0]),
    ];
    let ids = BTreeMap::from([(7, "notifications".into()), (8, "stilra-seek".into())]);
    assert_eq!(gauges(&samples, &ids).span("launcher-open"), [7]);
    assert!(
        gauges(&samples, &BTreeMap::new())
            .span("launcher-open")
            .is_empty()
    );
}
