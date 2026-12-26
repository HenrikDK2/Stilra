use super::*;

fn entry(key: &str, label: &str, value: f64) -> Entry {
    Entry::new(key, label, value, None).unwrap()
}

#[test]
fn duplicate_readings_keep_both_costs_in_either_order() {
    let a = entry("batch:cpu_s", "unknown", 1.);
    let b = entry("batch:cpu_s", "unknown", 2.);
    let rows = rank(&[vec![a.clone(), b.clone()]]);
    assert_eq!(totals(&rows, 1), [a.score() + b.score()]);
    assert_eq!(rows, rank(&[vec![b, a]]));
    assert_eq!(rows.len(), 2);
}

#[test]
fn cost_is_value_over_reference_times_the_area_weight() {
    let e = entry(
        "profiler:gauges.input_to_photon.keyboard.p99_ns",
        "wm",
        33_400_000.0,
    );
    assert_eq!((e.weight, e.cost), (5, 2.0));
    assert_eq!(e.score(), 10.0);
    let hit = entry("report:gauges.client.direct_scanout_hit_rate", "wm", 0.25);
    assert_eq!(hit.cost, 0.75);
    assert!(Entry::new("profiler:nothing", "x", 1.0, None).is_none());
    assert!(Entry::new("batch:cpu_s", "x", f64::NAN, None).is_none());
}

#[test]
fn wm_ram_weighs_four_above_one_hundred_mib() {
    let key = "report:gauges.all.processes.wm.pss_kib";
    assert_eq!(Entry::new(key, "wm", 1.0, Some(150.0)).unwrap().weight, 4);
    assert_eq!(Entry::new(key, "wm", 1.0, Some(90.0)).unwrap().weight, 1);
}

#[test]
fn two_captures_rank_by_the_lower_score_and_keep_every_row() {
    let a = vec![
        entry("batch:cpu_s", "wm", 10.0),
        entry("batch:pss_mib", "wm", 500.0),
    ];
    let b = vec![
        entry("batch:cpu_s", "wm", 2.0),
        entry("batch:pss_mib", "wm", 100.0),
        entry("batch:judder_p1", "wm", 9.0),
    ];
    let rows = rank(&[a, b]);
    assert_eq!(rows.len(), 3);
    let cpu: Vec<&str> = rows
        .iter()
        .filter(|r| r.area == "cpu")
        .map(|r| r.key.as_str())
        .collect();
    assert_eq!(cpu, ["batch:cpu_s"]);
    let cpu_row = rows.iter().find(|r| r.key == "batch:cpu_s").unwrap();
    assert_eq!(cpu_row.rank_score(), 4.0);
    let judder = rows.iter().find(|r| r.key == "batch:judder_p1").unwrap();
    assert_eq!(judder.rank_score(), 0.0);
    assert_eq!(judder.scores, [None, Some(45.0)]);
    // Areas follow the table order: cpu before ram before frame pacing.
    let order: Vec<&str> = rows.iter().map(|r| r.area).collect();
    assert_eq!(order, ["cpu", "ram", "frame-pacing"]);
}

#[test]
fn markdown_and_json_list_every_row_without_a_cutoff() {
    let many: Vec<Entry> = (0..40)
        .map(|i| {
            entry(
                "report:gauges.all.processes.other.pss_kib",
                &format!("p{i}"),
                1000.0 + f64::from(i),
            )
        })
        .collect();
    let rows = rank(&[many]);
    let names = vec!["a".to_owned()];
    let md = markdown(&rows, &names).join("\n");
    assert_eq!(md.matches("| p").count(), 40);
    assert!(md.contains("### other-process RAM ×1"));
    let text = json(&rows, &names);
    assert_eq!(text.matches("\"area\":\"other-ram\"").count(), 40);
    assert!(text.starts_with("{\"version\":1,\"captures\":[\"a\"]"));
}

#[test]
fn markdown_explains_both_cost_directions_and_uses_actual_capture_weights() {
    let key = "report:gauges.all.processes.wm.pss_kib";
    let captures = [90., 110.].map(|rss| vec![Entry::new(key, "wm", 123., Some(rss)).unwrap()]);
    let rows = rank(&captures);
    assert_eq!(rows[0].weights, [Some(1), Some(4)]);
    let table = markdown(&rows, &["a".into(), "b".into()]).join("\n");
    assert!(table.contains("1 | 123.000"));
    assert!(table.contains("4 | 123.000"));
    assert!(table.contains("max(reference − value, 0)"));
}
