#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

fn process(counters: Value) -> Value {
    obj! { "gpu_memory_bytes" => counters }
}

#[test]
fn resident_summary_excludes_other_categories_and_equal_aliases() {
    let process = process(obj! {
        "0000:01:00.0/1/drm-total-vram" => 100,
        "0000:01:00.0/1/drm-shared-vram" => 7,
        "0000:01:00.0/1/drm-memory-vram" => 4,
        "0000:01:00.0/1/drm-resident-vram" => 4,
        "0000:01:00.0/1/drm-active-vram" => 2,
        "0000:01:00.0/1/drm-purgeable-vram" => 1,
    });
    assert_eq!(resident(&process), Value::Int(4));
    let rows = regions(&process);
    assert_eq!(rows.len(), 5);
    assert_eq!(
        rows.iter()
            .find(|row| row["category"].s() == "total")
            .unwrap()["bytes"],
        Value::Int(100)
    );
    assert_eq!(
        rows.iter()
            .find(|row| row["category"].s() == "resident")
            .unwrap()["raw"]
            .items()
            .len(),
        2
    );
}

#[test]
fn total_only_and_conflicting_legacy_captures_leave_residency_unknown() {
    let total = process(obj! { "0000:01:00.0/1/drm-total-vram" => 100 });
    assert!(resident(&total).is_null());
    assert_eq!(regions(&total)[0]["category"].s(), "total");
    let conflict = process(obj! {
        "0000:01:00.0/1/drm-memory-vram" => 10,
        "0000:01:00.0/1/drm-resident-vram" => 4,
    });
    assert!(resident(&conflict).is_null());
    assert_eq!(coverage(&total)["status"].s(), "unavailable");
}

#[test]
fn legacy_rolling_keys_are_not_reported_as_real_device_client_identity() {
    for counters in [
        obj! { "rolling/aggregate/drm-resident-vram" => 9 },
        obj! { "rolling/0/drm-memory-vram" => 9 },
    ] {
        let process = process(counters);
        let rows = regions(&process);
        assert!(
            rows.iter()
                .all(|row| row["device"].is_null() && row["client_id"].is_null())
        );
        assert!(
            rows.iter()
                .all(|row| row["identity_scope"].s() == "process_aggregate")
        );
        assert_eq!(resident(&process), Value::Int(9));
    }
}

#[test]
fn aggregate_metadata_and_null_categories_preserve_partial_coverage() {
    let process = obj! {
        "gpu_fdinfo" => obj! {
            "scope" => "process_region_aggregate", "status" => "partial",
            "reasons" => vec!["process_region_aggregation"],
            "memory" => vec![obj! {
                "region" => "vram", "category" => "resident", "bytes" => 7,
                "status" => "partial", "reason" => "process_region_aggregation",
            }, obj! {
                "region" => "gtt", "category" => "resident", "bytes" => Value::Null,
                "status" => "unavailable", "reason" => "not_reported",
            }],
        },
    };
    let rows = regions(&process);
    assert_eq!(rows[0]["bytes"], Value::Int(7));
    assert_eq!(rows[0]["status"].s(), "partial");
    assert!(rows[1]["bytes"].is_null());
    assert!(resident(&process).is_null());
    assert_eq!(coverage(&process)["scope"].s(), "process_region_aggregate");
}

#[test]
fn invalid_or_overflowing_resident_totals_are_unknown_not_wrapped() {
    for bad in [
        Value::Int(-1),
        Value::Float(1.0),
        Value::from("7"),
        Value::Null,
    ] {
        let process = process(obj! { "0000:01:00.0/1/drm-resident-vram" => bad });
        assert!(resident(&process).is_null());
    }
    let process = process(obj! {
        "0000:01:00.0/1/drm-resident-vram" => u64::MAX,
        "0000:01:00.0/2/drm-resident-vram" => 1,
    });
    assert!(resident(&process).is_null());
}

#[test]
fn legacy_identity_aliases_share_counters_and_preserve_raw_keys() {
    for (first, second, scope) in [
        ("0000:0A:00.0/01", "0000:0a:00.0/1", "device_client"),
        ("global/01", "global/1", "global_client"),
        ("rolling/0", "rolling/aggregate", "process_aggregate"),
    ] {
        for alias in [4, 7] {
            let first = format!("{first}/drm-memory-vram");
            let second = format!("{second}/drm-resident-vram");
            let mut counters = obj! {};
            counters.set(&first, 4);
            counters.set(&second, alias);
            let process = process(counters);
            let rows = regions(&process);
            assert_eq!(rows.len(), 5);
            let row = rows
                .iter()
                .find(|row| row["category"].s() == "resident")
                .unwrap();
            assert_eq!(row["identity_scope"].s(), scope);
            assert_eq!(row["raw"].items().len(), 2);
            for key in [&first, &second] {
                assert!(row["raw"].items().iter().any(|raw| raw["key"].s() == key));
            }
            if alias == 4 {
                assert_eq!(resident(&process), Value::Int(4));
                assert_eq!(row["bytes"], Value::Int(4));
            } else {
                assert!(resident(&process).is_null());
                assert!(row["bytes"].is_null());
                assert_eq!(row["reason"].s(), "conflicting_counters_or_aliases");
            }
        }
    }
}

#[test]
fn malformed_legacy_identity_does_not_merge_with_a_known_client() {
    for invalid in ["0000.0A:00.0/01", "0000:0A:00.0/not-a-client"] {
        let mut counters = obj! { "0000:0a:00.0/1/drm-resident-vram" => 4 };
        counters.set(format!("{invalid}/drm-memory-vram"), 9);
        let process = process(counters);
        assert!(resident(&process).is_null());
        let rows = regions(&process);
        let resident: Vec<&Value> = rows
            .iter()
            .filter(|row| row["category"].s() == "resident")
            .collect();
        assert_eq!(resident.len(), 2);
        assert!(resident.iter().any(
            |row| row["identity_scope"].s() == "device_client" && row["bytes"] == Value::Int(4)
        ));
        assert!(
            resident
                .iter()
                .any(|row| row["identity_scope"].s() == "unavailable"
                    && row["bytes"] == Value::Int(9))
        );
    }
}
