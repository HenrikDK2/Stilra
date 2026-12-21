use super::*;

fn run(processes: &[(&str, f64)]) -> Rows {
    let row = |(process, cpu): &(&str, f64)| {
        let metrics = BTreeMap::from([("cpu_s", *cpu), ("lag_p95_ms", 1.0)]);
        (((*process).to_owned(), "all".to_owned()), metrics)
    };
    processes.iter().map(row).collect()
}

fn text(base: &[Rows], head: &[Rows]) -> String {
    compare(base, head, false, false)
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
    }
}

#[test]
fn workloads_without_a_panel_compare_the_compositor_alone() {
    let base = [run(&[("wm", 10.0)]), run(&[("wm", 10.0)])];
    let head = [run(&[("wm", 9.0)]), run(&[("wm", 9.0)])];
    assert!(text(&base, &head).contains("acceptance: ACCEPT"));
}
