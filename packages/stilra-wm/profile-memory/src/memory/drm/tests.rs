#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

fn process(pid: i64, started: i64, counters: Value) -> Value {
    obj! { "pid" => pid, "started" => started, "name" => "client", "gpu_memory_bytes" => counters }
}

fn sample(stamp: i64, processes: Vec<Value>) -> Value {
    obj! { "mono_ns" => stamp, "processes" => processes }
}

fn summarize(samples: &[Value]) -> Value {
    super::super::summarize(samples, &[], &Value::Null, &Value::Null)
}

#[test]
fn report_keeps_process_generations_devices_clients_regions_and_categories() {
    let counters = obj! {
        "0000:01:00.0/1/drm-resident-vram" => 4,
        "0000:01:00.0/1/drm-total-vram" => 10,
        "0000:02:00.0/1/drm-resident-vram" => 5,
        "0000:01:00.0/2/drm-resident-vram" => 6,
    };
    let data = summarize(&[
        sample(
            1,
            vec![
                process(7, 1, counters.clone()),
                process(8, 1, counters.clone()),
            ],
        ),
        sample(2, vec![process(7, 2, counters)]),
    ]);
    let observed: Vec<&Value> = data["drm"]
        .items()
        .iter()
        .filter(|row| !row["peak"].is_null())
        .collect();
    assert_eq!(observed.len(), 12);
    assert!(
        observed
            .iter()
            .any(|row| row["device"].s() == "0000:02:00.0" && row["peak"] == Value::Int(5))
    );
    assert!(
        observed
            .iter()
            .any(|row| row["category"].s() == "total" && row["peak"] == Value::Int(10))
    );
    assert!(
        observed
            .iter()
            .all(|row| !row["started"].is_null() && !row["raw_counters"].items().is_empty())
    );
    assert!(observed.iter().all(|row| row["growth"].is_null()));
}

#[test]
fn missing_later_counter_preserves_known_peak_but_not_fake_zero_or_growth() {
    let data = summarize(&[
        sample(
            1,
            vec![process(
                7,
                1,
                obj! {
                    "0000:01:00.0/1/drm-resident-vram" => 5_242_880,
                    "0000:01:00.0/1/drm-total-vram" => 9_437_184,
                },
            )],
        ),
        sample(
            2,
            vec![process(
                7,
                1,
                obj! { "0000:01:00.0/1/drm-total-vram" => 9_437_184 },
            )],
        ),
    ]);
    let row = data["drm"]
        .items()
        .iter()
        .find(|row| row["category"].s() == "resident")
        .unwrap();
    assert_eq!(row["first"], Value::Int(5_242_880));
    assert_eq!(row["peak"], Value::Int(5_242_880));
    assert!(row["last"].is_null() && row["growth"].is_null());
    assert_eq!(row["unknown_samples"], Value::Int(1));
    let text = markdown(&data).join("\n");
    assert!(text.contains("5.00 MiB observed peak · unknown change"));
    assert!(!text.contains("resident when available"));
}

#[test]
fn first_unknown_counter_does_not_manufacture_growth_from_zero() {
    let data = summarize(&[
        sample(
            1,
            vec![process(7, 1, obj! { "0000:01:00.0/1/drm-total-vram" => 9 })],
        ),
        sample(
            2,
            vec![process(
                7,
                1,
                obj! { "0000:01:00.0/1/drm-resident-vram" => 8 },
            )],
        ),
    ]);
    let row = data["drm"]
        .items()
        .iter()
        .find(|row| row["category"].s() == "resident")
        .unwrap();
    assert!(row["first"].is_null() && row["growth"].is_null());
    assert_eq!(row["peak"], Value::Int(8));
}

#[test]
fn cached_aggregate_observations_keep_unknown_identity_and_are_not_new_readings() {
    let mut process = process(7, 1, obj! { "rolling/aggregate/drm-resident-vram" => 0 });
    process.set(
        "gpu_fdinfo",
        obj! {
            "scope" => "process_region_aggregate", "status" => "partial", "observed_ns" => 1,
            "reasons" => vec!["process_region_aggregation"],
            "memory" => vec![obj! {
                "region" => "vram", "category" => "resident", "bytes" => 0,
                "status" => "partial", "reason" => "process_region_aggregation",
            }],
        },
    );
    let data = summarize(&[sample(1, vec![process.clone()]), sample(2, vec![process])]);
    let row = &data["drm"][0];
    assert_eq!(row["peak"], Value::Int(0));
    assert_eq!(row["observed_samples"], Value::Int(1));
    assert!(row["device"].is_null() && row["client_id"].is_null());
    assert_eq!(row["status"].s(), "partial");
    let text = markdown(&data).join("\n");
    assert!(text.contains("process aggregate; device/client unavailable"));
    assert!(text.contains("do not establish unique physical ownership"));
}

#[test]
fn fully_unavailable_samples_clear_latest_values_and_keep_last_observed_evidence() {
    let legacy_missing = process(7, 1, obj! {});
    let mut new_missing = legacy_missing.clone();
    new_missing.set(
        "gpu_fdinfo",
        obj! {
            "scope" => "device_client", "status" => "unavailable",
            "reasons" => vec!["fdinfo_unavailable"], "memory" => Vec::<Value>::new(),
        },
    );

    for missing in [legacy_missing, new_missing] {
        let data = summarize(&[
            sample(
                1,
                vec![process(
                    7,
                    1,
                    obj! { "0000:01:00.0/1/drm-resident-vram" => 5 },
                )],
            ),
            sample(
                2,
                vec![process(
                    7,
                    1,
                    obj! { "0000:01:00.0/1/drm-resident-vram" => 8 },
                )],
            ),
            sample(3, vec![missing]),
        ]);
        let row = data["drm"]
            .items()
            .iter()
            .find(|row| row["category"].s() == "resident")
            .unwrap();
        assert!(row["last"].is_null() && row["growth"].is_null());
        assert_eq!(row["peak"], Value::Int(8));
        assert_eq!(row["last_observed_bytes"], Value::Int(8));
        assert_eq!(row["last_observed_ns"], Value::Int(2));
        assert_eq!(row["last_sample_ns"], Value::Int(3));
        assert_eq!(row["observed_samples"], Value::Int(2));
        assert_eq!(row["unknown_samples"], Value::Int(1));
        assert_eq!(row["status"].s(), "partial");
        assert!(!row["last_observed_raw_counters"].items().is_empty());
    }
}

#[test]
fn cached_missing_observations_keep_source_time_and_count_only_fresh_readings() {
    let mut available = process(7, 1, obj! { "rolling/aggregate/drm-resident-vram" => 5 });
    available.set(
        "gpu_fdinfo",
        obj! {
            "scope" => "process_region_aggregate", "status" => "partial", "observed_ns" => 1,
            "memory" => vec![obj! {
                "region" => "vram", "category" => "resident", "bytes" => 5,
                "status" => "partial", "reason" => "process_region_aggregation",
            }],
        },
    );
    let missing = |observed| {
        let mut process = process(7, 1, obj! {});
        process.set(
            "gpu_fdinfo",
            obj! {
                "scope" => "process_region_aggregate", "status" => "unavailable",
                "observed_ns" => observed, "memory" => Vec::<Value>::new(),
                "reasons" => vec!["fdinfo_unavailable"],
            },
        );
        process
    };
    let samples = [
        sample(1, vec![available]),
        sample(3, vec![missing(2)]),
        sample(4, vec![missing(2)]),
        sample(6, vec![missing(5)]),
        sample(7, vec![missing(5)]),
    ];

    for (count, unknown, observed, exported) in [(3, 1, 2, 4), (5, 2, 5, 7)] {
        let data = summarize(&samples[..count]);
        let row = &data["drm"][0];
        assert!(row["last"].is_null() && row["growth"].is_null());
        assert_eq!(row["last_sample_ns"], Value::Int(observed));
        assert_eq!(row["unknown_samples"], Value::Int(unknown));
        assert_eq!(row["observed_samples"], Value::Int(1));
        assert_eq!(row["last_observed_bytes"], Value::Int(5));
        assert_eq!(row["last_observed_ns"], Value::Int(1));
        let coverage = &data["drm_coverage"][0];
        assert_eq!(coverage["sample_rows"], Value::Int(count as i64));
        assert_eq!(
            coverage["unavailable_samples"],
            Value::Int(count as i64 - 1)
        );
        assert_eq!(coverage["last_sample_ns"], Value::Int(exported));
        assert_eq!(coverage["latest"]["observed_ns"], Value::Int(observed));
    }
}
