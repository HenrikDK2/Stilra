use super::super::{input, owner_input, owners};
use super::{Directory, capture, point};
use crate::json::Value;
use crate::obj;

fn gauge(bytes: u64) -> Value {
    obj! { "name" => "memory:Surface pixel span", "basis" => "logical_size",
    "owner_kind" => "surface", "owner_id" => 9, "bytes" => bytes,
    "width" => 100, "height" => 80, "map_generation" => 1 }
}

fn checkpoint(stamp: u64, id: u64) -> Value {
    let mut point = point(stamp, 100);
    point.set("owner_checkpoint", id);
    point.set("owner_request_start_ns", stamp + 10);
    point.set("owner_request_end_ns", stamp + 20);
    point
}

fn raw(stamp: u64, id: u64, rows: Vec<Value>, complete: bool) -> Value {
    obj! {
        "schema_version" => 1, "id" => id, "pid" => 42, "process_start_ticks" => 7,
        "clock_domain" => input::CLOCK, "sample_start_ns" => stamp + 12, "sample_end_ns" => stamp + 18,
        "coverage" => obj! { "status" => if complete { "complete" } else { "partial" },
            "emitted_rows" => rows.len(), "truncated" => !complete },
        "gauges" => rows, "allocator" => Value::Null,
    }
}

fn compared(before: Vec<Value>, after: Vec<Value>, complete: bool) -> Value {
    let directory = Directory::new();
    directory.write("memory-stats-1.json", &raw(10, 1, before, complete));
    directory.write("memory-stats-2.json", &raw(220, 2, after, true));
    owners::compare(
        directory.path(),
        &checkpoint(10, 1),
        &checkpoint(220, 2),
        &capture(),
    )
}

#[test]
fn complete_matching_owners_allow_absent_zero_but_partial_and_driver_do_not() {
    let complete = compared(vec![], vec![gauge(100)], true);
    assert_eq!(
        complete["largest_positive_changes"][0]["delta_bytes"],
        Value::Int(100)
    );
    assert_eq!(
        complete["largest_positive_changes"][0]["begin_bytes"],
        Value::Int(0)
    );
    assert_eq!(
        complete["largest_positive_changes"][0]["missing_row_as_zero"],
        Value::Bool(true)
    );
    let partial = compared(vec![], vec![gauge(100)], false);
    assert!(partial["largest_positive_changes"].items().is_empty());
    assert_eq!(partial["unavailable_deltas"], Value::Int(1));
    let mut driver = gauge(100);
    driver.set("basis", "driver_estimate");
    driver.set("owner_kind", "vulkan_heap");
    assert!(
        compared(vec![], vec![driver], true)["largest_positive_changes"]
            .items()
            .is_empty()
    );
}

#[test]
fn owner_basis_and_surface_generation_changes_cannot_look_like_retained_growth() {
    let before = gauge(100);
    let mut after = gauge(200);
    after.set("map_generation", 2);
    let result = compared(vec![before.clone()], vec![after], true);
    assert!(result["largest_positive_changes"].items().is_empty());
    assert_eq!(
        result["largest_current_surfaces"][0]["bytes"],
        Value::Int(200)
    );
    let mut after = gauge(200);
    after.set("basis", "capacity");
    assert!(
        compared(vec![before], vec![after], true)["largest_positive_changes"]
            .items()
            .is_empty()
    );
}

#[test]
fn matching_observed_rows_remain_comparable_with_partial_coverage() {
    let result = compared(vec![gauge(100)], vec![gauge(150)], false);
    assert_eq!(
        result["largest_positive_changes"][0]["delta_bytes"],
        Value::Int(50)
    );
    assert_eq!(result["before"]["status"].s(), "partial");
    assert_eq!(result["compared_rows"], Value::Int(1));
}

#[test]
fn renderer_texture_rows_are_not_current_surface_observations() {
    let mut row = gauge(100);
    row.set("owner_kind", "renderer_texture");
    row.set("basis", "vulkan_allocation");
    let result = compared(vec![], vec![row], true);
    assert_eq!(
        result["largest_positive_changes"][0]["delta_bytes"],
        Value::Int(100)
    );
    assert!(result["largest_current_surfaces"].items().is_empty());
}

#[test]
fn owner_parser_accepts_every_owner_kind_the_wm_emits() {
    let point = checkpoint(10, 1);
    for kind in [
        "process",
        "surface",
        "capture_stream",
        "vulkan_heap",
        "tagged",
        "effect_cache",
        "renderer_texture",
    ] {
        let mut row = gauge(1);
        row.set("owner_kind", kind);
        let parsed = owner_input::parse(&raw(10, 1, vec![row], true), 1, &point, &capture());
        assert!(parsed.is_ok(), "{kind}");
    }
}

#[test]
fn owner_parser_rejects_unknown_duplicate_malformed_and_oversized_rows() {
    let point = checkpoint(10, 1);
    let read = |rows| owner_input::parse(&raw(10, 1, rows, true), 1, &point, &capture());
    assert!(read(vec![gauge(1), gauge(2)]).is_err());
    let mut unknown = gauge(1);
    unknown.set("basis", "unknown-unit");
    assert!(read(vec![unknown]).is_err());
    let mut malformed = gauge(1);
    malformed.set("bytes", Value::Null);
    assert!(read(vec![malformed]).is_err());
    assert!(read(vec![gauge(1); input::MAX_GAUGES + 1]).is_err());
    let mut inconsistent = gauge(1);
    inconsistent.set("name", "memory:Another span");
    inconsistent.set("map_generation", 2);
    assert!(read(vec![gauge(1), inconsistent]).is_err());
}

#[test]
fn owner_parser_checks_clock_identity_coverage_and_request_bounds() {
    let point = checkpoint(10, 1);
    let original = raw(10, 1, vec![gauge(1)], true);
    for (field, bad) in [
        ("schema_version", Value::Int(2)),
        ("id", Value::Int(2)),
        ("pid", Value::Int(43)),
        ("process_start_ticks", Value::Int(8)),
        ("clock_domain", Value::from("wall-clock")),
        ("sample_start_ns", Value::Int(1)),
    ] {
        let mut raw = original.clone();
        raw.set(field, bad);
        assert!(
            owner_input::parse(&raw, 1, &point, &capture()).is_err(),
            "{field}"
        );
    }
    let mut raw = original;
    raw.set(
        "coverage",
        obj! { "status" => "complete", "emitted_rows" => 2, "truncated" => false },
    );
    assert!(owner_input::parse(&raw, 1, &point, &capture()).is_err());
    let directory = Directory::new();
    let mut invalid_id = point;
    invalid_id.set("owner_checkpoint", "../memory-stats-1.json");
    assert!(owner_input::load(directory.path(), &invalid_id, &capture()).is_err());
}

#[test]
fn top_owner_output_is_bounded_and_reports_omitted_rows() {
    let rows = (0..20)
        .map(|id| {
            let mut row = gauge(id + 10);
            row.set("owner_id", id);
            row
        })
        .collect();
    let result = compared(vec![], rows, true);
    assert_eq!(result["largest_positive_changes"].items().len(), input::TOP);
    assert_eq!(result["positive_changes_omitted"], Value::Int(12));
    assert_eq!(result["largest_current_surfaces"].items().len(), input::TOP);
    assert_eq!(result["current_surface_rows_omitted"], Value::Int(12));
}

#[test]
fn groups_include_small_rows_and_keep_states_and_bases_separate() {
    let mut rows: Vec<_> = (0..20)
        .map(|id| {
            let mut row = gauge(10);
            row.set("owner_id", id);
            row.set("lazy", true);
            row
        })
        .collect();
    let mut other = gauge(101);
    other.set("basis", "capacity");
    rows.push(other);
    let result = compared(vec![], rows, true);
    let groups = &result["current_surface_groups"];
    assert_eq!(groups["visibility"].s(), "unknown");
    assert_eq!(groups["rows"][0]["bytes"].i(), 200);
    assert_eq!(groups["rows"][0]["surfaces"].i(), 20);
    assert_eq!(groups["rows"][1]["state"].s(), "unknown");
    assert_eq!(groups["rows"][1]["bytes"].i(), 101);
}
