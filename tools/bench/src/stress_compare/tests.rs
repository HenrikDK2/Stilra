use super::*;

fn run(processes: &[(&str, f64)]) -> Rows {
    let row = |(process, cpu): &(&str, f64)| {
        let metrics = BTreeMap::from([("cpu_s", *cpu), ("lag_p95_ms", 1.0)]);
        (((*process).to_owned(), "all".to_owned()), metrics)
    };
    processes.iter().map(row).collect()
}

fn text(base: &[Rows], head: &[Rows]) -> String {
    compare(base, head, false, false).text
}

#[test]
fn a_slower_head_is_a_regression_and_a_faster_one_is_accepted() {
    let base = [
        run(&[("wm", 10.0), ("panel", 2.0)]),
        run(&[("wm", 10.1), ("panel", 2.0)]),
    ];
    let slow = [
        run(&[("wm", 11.0), ("panel", 2.0)]),
        run(&[("wm", 11.1), ("panel", 2.0)]),
    ];
    let table = text(&base, &slow);
    assert!(
        table.contains("regression") && table.contains("acceptance: REJECT"),
        "{table}"
    );
    assert!(text(&slow, &base).contains("acceptance: ACCEPT"));
}

#[test]
fn a_lost_process_is_missing_evidence_not_a_gain() {
    let full = run(&[("wm", 10.0), ("panel", 2.0)]);
    let base = [full.clone(), full.clone()];
    for head in [
        [run(&[("wm", 10.0)]), run(&[("wm", 10.0)])],
        [full.clone(), run(&[("wm", 10.0)])],
    ] {
        let table = text(&base, &head);
        assert!(
            table.contains("acceptance: unknown (evidence missing)"),
            "{table}"
        );
        assert!(
            table.contains("missing: panel CPU s: 2 of 2 base"),
            "{table}"
        );
        assert!(!table.contains("| gain |"), "{table}");
        assert!(compare(&base, &head, false, false).finish().is_err());
    }
}

#[test]
fn workloads_without_a_panel_compare_the_compositor_alone() {
    let base = [run(&[("wm", 10.0)]), run(&[("wm", 10.0)])];
    let head = [run(&[("wm", 9.0)]), run(&[("wm", 9.0)])];
    assert!(text(&base, &head).contains("acceptance: ACCEPT"));
}

/// Three runs a side of the compositor alone, with one whole-run value per run for each metric.
fn three(metrics: &[(&'static str, [f64; 3])]) -> Vec<Rows> {
    (0..3)
        .map(|run| {
            let values = metrics.iter().map(|(name, runs)| (*name, runs[run]));
            Rows::from([(("wm".into(), "all".into()), values.collect())])
        })
        .collect()
}

const SLOW: [f64; 3] = [10.0, 10.1, 10.2];
const FAST: [f64; 3] = [9.0, 9.1, 9.2];

#[test]
fn a_gain_the_runs_do_not_prove_is_inconclusive() {
    let base = three(&[("cpu_s", [10.0, 10.1, 10.6])]);
    let head = three(&[("cpu_s", [9.3, 9.4, 10.2])]);
    let table = text(&base, &head);
    assert!(table.contains("gain not proven"), "{table}");
    assert!(table.contains("acceptance: INCONCLUSIVE"), "{table}");
}

/// Under a full core slower frames only get fewer, so total CPU can even fall.
#[test]
fn dearer_frames_keep_a_cpu_gain_from_being_accepted() {
    let base = three(&[("cpu_s", SLOW), ("compose_p50_ms", [5.0, 5.1, 4.9])]);
    let head = three(&[("cpu_s", FAST), ("compose_p50_ms", [6.4, 6.5, 6.6])]);
    let table = text(&base, &head);
    assert!(
        table.contains("frames cost more: wm all compose p50 ms +30.0%"),
        "{table}"
    );
    assert!(table.contains("acceptance: INCONCLUSIVE"), "{table}");
}

#[test]
fn a_guard_vetoes_when_proven_and_leaves_doubt_until_then() {
    let base = three(&[("cpu_s", SLOW), ("pss_mib", [100.0, 102.0, 104.0])]);
    for (pss, verdict) in [
        ([120.0, 122.0, 124.0], "REJECT"),
        ([106.0, 108.0, 110.0], "INCONCLUSIVE"),
        ([101.0, 105.0, 105.5], "INCONCLUSIVE"),
        ([101.0, 102.0, 103.0], "ACCEPT"),
    ] {
        let table = text(&base, &three(&[("cpu_s", FAST), ("pss_mib", pss)]));
        assert!(
            table.contains(&format!("acceptance: {verdict}")),
            "{verdict}: {table}"
        );
        if pss[1] == 105.0 {
            assert!(table.contains("| unclear |"), "{table}");
            assert!(
                table.contains("regression not ruled out: wm all PSS"),
                "{table}"
            );
        }
    }
}

/// Three runs a side with the lag of two phases each, all else equal but a proven CPU gain.
fn lagging(first: [f64; 3], second: [f64; 3]) -> Vec<Rows> {
    let mut runs = three(&[("cpu_s", FAST)]);
    for (at, rows) in runs.iter_mut().enumerate() {
        for (phase, lag) in [("actions", first), ("cursor", second)] {
            let metrics = BTreeMap::from([(PHASE_P95, lag[at])]);
            rows.insert(("wm".into(), phase.into()), metrics);
        }
    }
    runs
}

#[test]
fn a_jump_of_one_phase_leaves_a_doubt() {
    let cursor = [50.0, 46.0, 58.0];
    let mut base = lagging([500.0, 560.0, 610.0], cursor);
    for (rows, cpu) in base.iter_mut().zip(SLOW) {
        rows.get_mut(&("wm".into(), "all".into()))
            .unwrap()
            .insert("cpu_s", cpu);
    }
    let table = text(&base, &lagging([840.0, 900.0, 880.0], cursor));
    assert!(
        table.contains("one phase lags more: wm actions lag p95 ms +57.1%"),
        "{table}"
    );
    assert!(table.contains("| lags more |"), "{table}");
    assert!(table.contains("acceptance: INCONCLUSIVE"), "{table}");

    // Below what the runs can show, or with one head run among the base runs.
    for actions in [[700.0, 710.0, 720.0], [600.0, 990.0, 990.0]] {
        let table = text(&base, &lagging(actions, cursor));
        assert!(table.contains("acceptance: ACCEPT"), "{table}");
    }
}

#[test]
fn the_whole_runs_lag_guards_a_gain_and_its_worst_phase_does_not() {
    let lag = |name: &'static str, runs| three(&[("cpu_s", FAST), (name, runs)]);
    for (name, verdict) in [
        ("lag_middle_ms", "REJECT"),
        ("lag_slow_pct", "REJECT"),
        (PHASE_P95, "ACCEPT"),
    ] {
        let base = three(&[("cpu_s", SLOW), (name, [20.0, 20.2, 20.4])]);
        let table = text(&base, &lag(name, [30.0, 30.2, 30.4]));
        assert!(
            table.contains(&format!("acceptance: {verdict}")),
            "{name}: {table}"
        );
    }
}
