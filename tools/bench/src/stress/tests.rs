use super::evidence::{frames, switches};
use crate::common::json::Json;
use std::fmt::Write as _;

#[test]
fn hdr_without_a_render_node_is_an_explicit_failure() {
    let args = [".", "--journey", "hdr"].map(str::to_owned);
    let mut options = super::parse_on(&args, None).unwrap();
    options.render_node = None;
    let error = super::journey::run(&options).unwrap_err();
    assert!(
        error.contains("hdr unavailable") && error.contains("--render-node"),
        "{error}"
    );
}

fn events() -> Vec<Json> {
    Json::parse(
        r#"[
      {"name":"key-dispatch","ph":"X","ts":1100,"dur":60,"args":{"arg0":1,"arg2":1}},
      {"name":"focus-change","ph":"i","ts":1140,"args":{"arg0":7,"arg1":9,"arg2":0}},
      {"name":"key-dispatch","ph":"X","ts":2500,"dur":100,"args":{"arg0":2,"arg2":1}},
      {"name":"focus-change","ph":"i","ts":2590,"args":{"arg0":9,"arg1":7,"arg2":0}}
    ]"#,
    )
    .unwrap()
    .items()
    .to_vec()
}

#[test]
fn unchanged_dispatch_or_unrelated_focus_is_not_a_completed_switch() {
    let events = events();
    let stamps = [1_000_000, 2_000_000];
    let healthy = switches(&events, &stamps);
    assert_eq!(healthy.latency_ms, [0.14, 0.59]);
    assert_eq!(healthy.returns, 1);
    let mut broken = events[..3].to_vec();
    for change in [
        r#"{"name":"focus-change","ph":"i","ts":2590,"args":{"arg0":9,"arg1":0,"arg2":0}}"#,
        r#"{"name":"focus-change","ph":"i","ts":2590,"args":{"arg0":9,"arg1":9,"arg2":0}}"#,
        r#"{"name":"focus-change","ph":"i","ts":2590,"args":{"arg0":9,"arg1":7,"arg2":1}}"#,
        r#"{"name":"focus-change","ph":"i","ts":2601,"args":{"arg0":9,"arg1":7,"arg2":0}}"#,
    ] {
        broken.push(Json::parse(change).unwrap());
        let lost = switches(&broken, &stamps);
        assert_eq!(lost.dispatched, 2);
        assert_eq!(lost.returns, 0);
        assert_eq!(lost.latency_ms, [0.14]);
        broken.pop();
    }
}

#[test]
fn frame_miss_belongs_to_one_phase_and_missing_stages_are_not_fast_frames() {
    let data = r#"{"frame_ns":1000000,"miss_reason":null,"stages_ns":{"compose":1000000}}
{"frame_ns":1999999,"miss_reason":"compose_over_budget","stages_ns":{"compose":90000000}}
{"frame_ns":2000000,"miss_reason":null,"stages_ns":{"compose":null}}"#;
    let frames = frames(data).unwrap();
    let active = frames.summary(1_000_000..2_000_000);
    assert_eq!(active.count, 2);
    assert_eq!(active.compose_ms, [1.0, 90.0]);
    assert_eq!(active.misses["compose_over_budget"], 1);
    let idle = frames.summary(2_000_000..3_000_000);
    assert_eq!(idle.count, 1);
    assert!(idle.misses.is_empty());
    assert!(idle.compose_ms.is_empty());
    assert!(super::evidence::frames("").is_err());
    assert!(super::evidence::frames("{}").is_err());
    assert!(super::evidence::frames(&format!("{data}\ninvalid")).is_err());
}

#[test]
fn kept_report_distinguishes_missing_evidence_from_zero_latency() {
    use crate::fixture_io::Scratch;
    use std::fs;

    let scratch = Scratch::new("stress-missing").unwrap();
    let folder = scratch.path().join("capture");
    let out = scratch.path().join("out");
    fs::create_dir(&folder).unwrap();
    let trace = Json::Arr(events()[..2].to_vec());
    fs::write(folder.join("wm.trace.json"), trace.write()).unwrap();
    fs::write(
        folder.join("profiler.json"),
        r#"{"trace_rings":{"overwritten":2}}"#,
    )
    .unwrap();
    let phase = super::Phase {
        name: "focus A/B",
        window: 2_000_000..3_000_000,
        cpu_ns: None,
        peers: Vec::new(),
        pss_kib: None,
        lags: vec![],
        sent: vec![2_000_000],
    };
    let error = super::report(&folder, &out, &[phase], 1, 0).unwrap_err();
    assert!(error.contains("1 unconfirmed placements"));
    let report = fs::read_to_string(out.join("capture/stress.md")).unwrap();
    assert!(report.contains("2 overwritten trace entries"));
    assert!(report.contains("Placement unconfirmed"));
    assert!(report.contains("Frame evidence unavailable"));
    assert!(report.contains("| focus A/B | 1 | 0 | 0 | 0/0 | 0 | - | - | missing dispatch |"));
    assert!(report.contains("| workspace | - | - | - | - | - | - | - | skipped |"));
}

#[test]
fn queued_focus_is_matched_to_its_own_tap_and_pair_drift_is_visible() {
    let dispatches = Json::parse(
        r#"[
      {"name":"key-dispatch","ph":"X","ts":3200,"dur":60,"args":{"arg0":1,"arg2":1}},
      {"name":"focus-change","ph":"i","ts":3240,"args":{"arg0":7,"arg1":9,"arg2":0}},
      {"name":"key-dispatch","ph":"X","ts":3500,"dur":100,"args":{"arg0":2,"arg2":1}},
      {"name":"focus-change","ph":"i","ts":3590,"args":{"arg0":9,"arg1":8,"arg2":0}}
    ]"#,
    )
    .unwrap();
    let result = switches(dispatches.items(), &[1_000_000, 2_000_000]);
    assert_eq!(result.latency_ms, [2.24, 1.59]);
    assert_eq!(result.late, 1);
    assert_eq!(result.returns, 0);
}

#[test]
fn pointer_roundtrip_alone_or_a_late_focus_does_not_prove_a_switch() {
    use crate::fixture_io::Scratch;
    use std::fs;

    let scratch = Scratch::new("stress-cursor").unwrap();
    let folder = scratch.path().join("capture");
    let out = scratch.path().join("out");
    fs::create_dir(&folder).unwrap();
    fs::write(
        folder.join("wm.trace.json"),
        r#"[
      {"name":"pointer-motion","ph":"i","ts":1100},
      {"name":"focus-change","ph":"i","ts":1150,"args":{"arg0":7,"arg1":9,"arg2":2}},
      {"name":"pointer-motion","ph":"i","ts":2100},
      {"name":"focus-change","ph":"i","ts":2300,"args":{"arg0":9,"arg1":7,"arg2":2}},
      {"name":"pointer-motion","ph":"i","ts":3100},
      {"name":"focus-change","ph":"i","ts":3150,"args":{"arg0":9,"arg1":7,"arg2":0}}
    ]"#,
    )
    .unwrap();
    let phase = super::Phase {
        name: "cursor A/B",
        window: 1_000_000..4_000_000,
        cpu_ns: None,
        peers: Vec::new(),
        pss_kib: None,
        lags: vec![0.2; 3],
        sent: vec![1_000_000, 2_000_000, 3_000_000],
    };
    let error = super::report(&folder, &out, &[phase], 0, 0).unwrap_err();
    assert!(error.contains("trace complete=false"));
    let report = fs::read_to_string(out.join("capture/stress.md")).unwrap();
    assert!(
        report.contains("| cursor A/B | 3 | 3 | 1 | 0/2 | 0 | 0.15 | 0.15 | incomplete focus |")
    );
}

#[test]
fn dashboard_dismissal_must_restore_the_openers_surface_in_the_same_phase() {
    use super::evidence::focus_restored;
    let changes = events();
    assert_eq!(
        focus_restored(&(1_000_000..3_000_000), &changes),
        "confirmed"
    );
    assert_eq!(
        focus_restored(&(1_000_000..2_000_000), &changes),
        "incomplete"
    );
    assert_eq!(focus_restored(&(0..500_000), &changes), "no focus evidence");
    let mut broken = changes;
    broken[3] = Json::parse(
        r#"{"name":"focus-change","ph":"i","ts":2590,"args":{"arg0":9,"arg1":8,"arg2":2}}"#,
    )
    .unwrap();
    assert_eq!(
        focus_restored(&(1_000_000..3_000_000), &broken),
        "incomplete"
    );
}

#[test]
fn animation_requires_overlapping_completed_retiles_and_no_motion_after_recovery() {
    use crate::fixture_io::Scratch;
    use std::fs;

    let scratch = Scratch::new("stress-animation").unwrap();
    let folder = scratch.path().join("capture");
    fs::create_dir(&folder).unwrap();
    fs::write(
        folder.join("profiler.json"),
        r#"{"trace_rings":{"overwritten":0}}"#,
    )
    .unwrap();
    let phase = |name, window, sent| super::Phase {
        name,
        window,
        cpu_ns: None,
        peers: Vec::new(),
        pss_kib: None,
        lags: vec![],
        sent,
    };
    let phases = [
        phase(
            "animations",
            0..500_000_000,
            vec![0, 100_000_000, 200_000_000, 300_000_000],
        ),
        phase("animation recovery", 500_000_000..800_000_000, vec![]),
        phase("idle", 800_000_000..1_000_000_000, vec![]),
    ];
    let run = |tiles, idle, missing| {
        let mut events = Vec::new();
        let mut frames = String::new();
        for (seq, us) in [10_000, 110_000, 210_000, 310_000, 510_000, 810_000]
            .into_iter()
            .enumerate()
        {
            let count = if seq < 4 {
                tiles
            } else if seq == 5 {
                idle
            } else {
                0
            };
            let active = usize::from(count > 0);
            if missing != "idle" || seq != 5 {
                events.push(format!(r#"{{"name":"headless-motion","ph":"i","ts":{us},"args":{{"arg0":{seq},"arg1":{count},"arg2":{active}}}}}"#));
            }
            if missing == "completions" && seq != 0 {
                continue;
            }
            let at = us + 100;
            events.push(format!(
                r#"{{"name":"headless-composited","ph":"i","ts":{at},"args":{{"arg0":{seq}}}}}"#
            ));
            events.push(format!(r#"{{"name":"output-frame","ph":"i","ts":{at}}}"#));
            let _ = writeln!(frames, "{{\"frame_ns\":{at}000,\"miss_reason\":null}}");
        }
        fs::write(folder.join("frames.jsonl"), frames).unwrap();
        fs::write(
            folder.join("wm.trace.json"),
            format!("[{}]", events.join(",")),
        )
        .unwrap();
        let out = scratch.path().join(format!("out-{tiles}-{idle}-{missing}"));
        super::report(&folder, &out, &phases, 0, 0).unwrap();
        fs::read_to_string(out.join("capture/stress.md")).unwrap()
    };
    let healthy = run(3, 0, "none");
    assert!(healthy.contains("Animation coverage confirmed"));
    assert!(healthy.contains("| animations | 4 | 4 | 4 | 3 | 100.00 | 100.00 |"));
    for report in [
        run(0, 0, "none"),
        run(1, 0, "none"),
        run(3, 2, "none"),
        run(3, 0, "completions"),
        run(3, 0, "idle"),
    ] {
        assert!(report.contains("Animation coverage incomplete"));
    }
}
