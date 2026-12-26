use super::*;
use crate::obj;

fn process(counter: u64, reasons: Vec<&str>) -> Value {
    obj! {
        "utime" => 0, "stime" => 0,
        "gpu_engine_ns" => obj! { "rolling/aggregate/drm-engine-render" => counter },
        "gpu_fdinfo" => obj! {
            "status" => "partial", "scope" => "process_region_aggregate",
            "reasons" => reasons,
        },
    }
}

fn gpu_interval(before: &Value, after: &Value) -> Value {
    interval(before, after, 1.0, &Value::Int(100))["gpu_ns"].clone()
}

#[test]
fn engine_incompleteness_at_either_endpoint_leaves_interval_unknown() {
    for reason in [
        "engine_limit",
        "client_limit",
        "descriptor_limit",
        "fdinfo_unavailable",
        "fd_inventory_unavailable",
        "cached_descriptor_inventory",
        "invalid_counter",
        "invalid_engine_counter",
        "invalid_counter_name",
        "client_identity_unavailable",
        "arithmetic_overflow",
        "conflicting_counter_values",
        "future_coverage_failure",
    ] {
        let good_before = process(5, vec!["process_region_aggregation"]);
        let good_after = process(12, vec!["process_region_aggregation"]);
        let bad_before = process(5, vec![reason]);
        let bad_after = process(12, vec![reason]);
        assert!(gpu_interval(&bad_before, &good_after).is_null(), "{reason}");
        assert!(gpu_interval(&good_before, &bad_after).is_null(), "{reason}");
    }
}

#[test]
fn aggregation_and_memory_only_limits_preserve_engine_deltas_and_zero() {
    for reasons in [
        vec![],
        vec!["process_region_aggregation"],
        vec!["memory_region_limit"],
        vec!["memory_counters_unavailable"],
        vec!["invalid_memory_counter"],
    ] {
        let before = process(5, reasons.clone());
        let after = process(12, reasons);
        assert_eq!(gpu_interval(&before, &after), Value::Int(7));
        assert_eq!(gpu_interval(&after, &after), Value::Int(0));
    }
}

#[test]
fn unavailable_or_malformed_metadata_never_becomes_a_measured_interval() {
    let before = process(5, vec![]);
    for metadata in [
        obj! { "status" => "unavailable", "reasons" => Vec::<Value>::new() },
        obj! { "status" => "partial" },
    ] {
        let mut after = process(12, vec![]);
        after.set("gpu_fdinfo", metadata);
        assert!(gpu_interval(&before, &after).is_null());
    }
}

#[test]
fn intermediate_counter_flags_are_used_only_without_rich_metadata() {
    let mut before = process(5, vec![]);
    let mut after = process(12, vec![]);
    before.set("gpu_fdinfo", Value::Null);
    after.set("gpu_fdinfo", Value::Null);
    assert_eq!(gpu_interval(&before, &after), Value::Int(7));
    for flags in [0, 2, 128, 130] {
        before.set("gpu_counter_flags", flags);
        assert_eq!(gpu_interval(&before, &after), Value::Int(7));
    }
    for flags in [1, 4, 8, 16, 32, 64, 256] {
        before.set("gpu_counter_flags", flags);
        assert!(gpu_interval(&before, &after).is_null());
    }
    before.set(
        "gpu_fdinfo",
        obj! { "status" => "complete", "reasons" => Vec::<Value>::new() },
    );
    assert_eq!(gpu_interval(&before, &after), Value::Int(7));
}

#[test]
fn one_reset_invalidates_the_engine_sum() {
    let mut before = process(1, vec![]);
    let mut after = process(1, vec![]);
    before.set("gpu_engine_ns", obj! {"a"=>5,"b"=>3});
    after.set("gpu_engine_ns", obj! {"a"=>4,"b"=>9});
    assert!(gpu_interval(&before, &after).is_null());
}
