use super::*;

fn process(pid: i64, size: i64, stamp: i64) -> Value {
    obj! {
        "source" => if pid == 1 { "stilra" } else { "component" },
        "name" => "component", "pid" => pid, "started" => 10,
        "pss_kib" => size, "pss_mono_ns" => stamp,
    }
}

fn tick(now: i64, processes: Vec<Value>) -> Value {
    obj! { "mono_ns" => now, "processes" => processes }
}

#[test]
fn separates_new_process_from_retention_and_dates_cached_rows() {
    let first = [93189, 14851, 3987, 23513, 5886, 2535];
    let last = [93886, 18259, 3995, 23477, 5897, 2539, 17064];
    let rows = |sizes: &[i64], now| {
        let mut rows: Vec<_> = (1..)
            .zip(sizes)
            .map(|(pid, size)| process(pid, *size, now))
            .collect();
        rows.push(obj! { "source" => "client", "pss_kib" => 999 });
        rows
    };
    let mut end = rows(&last, 200);
    end[6].set("pss_mono_ns", 250);
    let result = summarize(
        &[tick(100, rows(&first, 100)), tick(250, end)],
        &Value::Null,
    );
    assert_eq!(result["first"]["total_kib"].i(), first.iter().sum::<i64>());
    assert_eq!(result["last"]["total_kib"].i(), last.iter().sum::<i64>());
    assert_eq!(result["last"]["count"].i(), 7);
    assert_eq!(result["last"]["cached"].i(), 6);
    assert_eq!(result["last"]["processes"].items()[0]["age_ns"].i(), 50);
    assert_eq!(result["matched"]["count"].i(), 6);
    assert_eq!(
        result["matched"]["delta_kib"].i(),
        last[..6].iter().sum::<i64>() - first.iter().sum::<i64>()
    );
    assert!(markdown(&result).join(" ").contains("No idle"));
}

#[test]
fn no_delta_for_reused_pid_stale_failed_or_legacy_observations() {
    let mut restarted = process(1, 200, 200);
    restarted.set("started", 11);
    let legacy = obj! { "source" => "stilra", "pid" => 1,"started" => 10, "pss_kib" => 100 };
    for last in [restarted, process(1, 100, 100), legacy] {
        let result = summarize(
            &[tick(100, vec![process(1, 0, 100)]), tick(200, vec![last])],
            &Value::Null,
        );
        assert_eq!(result["first"]["total_kib"].as_i64(), Some(0));
        assert!(result["last"]["total_kib"].i() > 0);
        assert!(result["matched"]["delta_kib"].is_null());
    }
    let mut failed = process(1, 100, 100);
    failed.set("pss_mono_ns", Value::Null);
    let result = summarize(&[tick(200, vec![failed])], &Value::Null);
    assert!(result["last"]["total_kib"].is_null());
    assert_eq!(result["last"]["missing"].i(), 1);
}

#[test]
fn ranked_list_is_bounded_but_totals_cover_all_sampled_components() {
    let count = LIMIT as i64 + 1;
    let rows = (1..=count).map(|id| process(id, id, 100)).collect();
    let result = summarize(&[tick(100, rows)], &Value::Null);
    let first = &result["first"];
    assert_eq!(first["count"].i(), count);
    assert_eq!(first["processes"].items().len(), LIMIT);
    assert_eq!(first["processes"][0]["pid"].i(), count);
    assert_eq!(first["omitted"].i(), 1);
    assert_eq!(first["total_kib"].i(), (1..=count).sum::<i64>());
}

#[test]
fn invalid_snapshots_do_not_silently_report_partial_totals() {
    for rows in [
        vec![process(1, 200, 101)],
        vec![process(1, 200, 100), process(1, 200, 100)],
        vec![process(1, 200, 100), process(2, i64::MAX, 100)],
    ] {
        let result = summarize(&[tick(100, rows)], &Value::Null);
        assert!(result["last"]["total_kib"].is_null());
    }
}
