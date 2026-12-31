#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use crate::json::{Style, Value};
use crate::{json, obj};
use std::path::Path;
use stilra_os_files::file_tree::Stage;

mod owners;

struct Directory(Stage);

impl Directory {
    fn new() -> Self {
        Self(Stage::with_prefix(&std::env::temp_dir(), ".stilra-memory-diagnostics-").unwrap())
    }

    fn path(&self) -> &Path {
        self.0.path()
    }

    fn write(&self, name: &str, data: &Value) {
        std::fs::write(self.path().join(name), json::dumps(data, Style::Compact)).unwrap();
    }
}

fn capture() -> Value {
    obj! { "wm_pid" => 42, "process_start_ticks" => 7, "clock_domain" => input::CLOCK }
}

fn point(stamp: u64, pss: u64) -> Value {
    obj! {
        "pid" => 42, "process_start_ticks" => 7,
        "read_start_ns" => stamp, "read_end_ns" => stamp + 5,
        "pss_kib" => pss, "swap_pss_kib" => 0,
        "minor_faults" => 9_007_199_254_740_993_i64, "major_faults" => 0,
        "host" => obj! { "swap_in_pages" => 12, "memory_some_us" => 50 },
    }
}

#[test]
fn unsigned_parser_preserves_zero_and_rejects_coerced_or_out_of_range_values() {
    assert_eq!(checkpoint::uint(&Value::Int(0)), Some(0));
    assert_eq!(checkpoint::uint(&Value::from(u64::MAX)), Some(u64::MAX));
    for bad in [
        Value::Null,
        Value::Bool(false),
        Value::Float(1.0),
        Value::Int(-1),
        Value::Big(i128::from(u64::MAX) + 1),
    ] {
        assert_eq!(checkpoint::uint(&bad), None);
    }
}

#[test]
fn endpoint_signed_changes_and_exact_fault_counters_keep_missing_unknown() {
    let before = point(10, 100);
    let mut after = point(30, 80);
    after.set("swap_pss_kib", 4);
    after.set("minor_faults", 9_007_199_254_740_995_i64);
    let data = checkpoint::compare(&before, &after, &capture());
    assert_eq!(data["process"]["pss_kib"]["delta"], Value::Int(-20));
    assert_eq!(data["process"]["swap_pss_kib"]["delta"], Value::Int(4));
    assert_eq!(data["process"]["minor_faults"]["delta"], Value::Int(2));
    assert_eq!(data["process"]["major_faults"]["delta"], Value::Int(0));
    assert!(data["process"]["private_kib"]["delta"].is_null());
    assert_eq!(data["identity_status"].s(), "matched");
    assert_eq!(data["time_status"].s(), "ordered");
}

#[test]
fn reused_pid_and_invalid_time_suppress_process_changes_without_erasing_values() {
    let before = point(10, 100);
    let mut after = point(30, 80);
    after.set("process_start_ticks", 8);
    let data = checkpoint::compare(&before, &after, &capture());
    assert!(data["process"]["pss_kib"]["delta"].is_null());
    assert_eq!(data["process"]["pss_kib"]["end"], Value::Int(80));
    assert_eq!(data["host"]["swap_in_pages"]["delta"], Value::Int(0));
    let reversed = checkpoint::compare(&point(30, 100), &point(10, 80), &capture());
    assert!(reversed["host"]["swap_in_pages"]["delta"].is_null());
    assert_eq!(reversed["time_status"].s(), "missing_or_overlapping");
    after.set("process_start_ticks", 7);
    after.set("identity_error", "identity changed during read");
    assert!(
        checkpoint::compare(&before, &after, &capture())["process"]["pss_kib"]["delta"].is_null()
    );
}

#[test]
fn counter_resets_are_unknown_while_memory_can_decrease() {
    let before = point(10, 100);
    let mut after = point(30, 0);
    after.set("minor_faults", 1);
    after.set("host", obj! { "swap_in_pages" => 1, "memory_some_us" => 0 });
    let data = checkpoint::compare(&before, &after, &capture());
    for counter in [
        &data["process"]["minor_faults"],
        &data["host"]["swap_in_pages"],
        &data["host"]["memory_some_us"],
    ] {
        assert_eq!(counter["status"].s(), "counter_reset");
        assert!(counter["delta"].is_null());
    }
    assert_eq!(data["process"]["pss_kib"]["delta"], Value::Int(-100));
}

fn sample(start: u64, end: u64, pss: u64, generation: u64) -> Value {
    obj! { "mono_ns" => start, "sample_end_mono_ns" => end,
    "processes" => vec![obj! { "pid" => 42, "started" => generation, "pss_kib" => pss }] }
}

#[test]
fn sampled_peaks_require_whole_phase_windows_and_same_process_generation() {
    let mut rows = vec![
        sample(100, 110, 100, 7),
        sample(250, 260, 80, 7),
        sample(90, 110, 999, 7),
        sample(290, 310, 999, 7),
        sample(210, 220, 999, 8),
        sample(300, 300, 999, 7),
    ];
    rows.push(obj! { "mono_ns" => 150 });
    let result = samples::peak(
        &rows,
        checkpoint::Window {
            start: 100,
            end: 300,
        },
        checkpoint::identity(&point(10, 0), "process_start_ticks"),
    );
    assert_eq!(result["peak_kib"], Value::Int(100));
    assert_eq!(result["peak_start_ns"], Value::Int(100));
    assert_eq!(result["sample_count"], Value::Int(2));
    assert_eq!(result["max_gap_ns"], Value::Int(140));
    assert_eq!(result["trailing_gap_ns"], Value::Int(40));
    assert_eq!(result["boundary_excluded"], Value::Int(2));
    assert_eq!(result["identity_excluded"], Value::Int(1));
    assert_eq!(result["missing_sample_window"], Value::Int(1));
    let overlapping = vec![
        sample(100, 200, 1, 7),
        sample(110, 120, 2, 7),
        sample(210, 220, 3, 7),
    ];
    let interval = checkpoint::Window {
        start: 100,
        end: 300,
    };
    let expected = checkpoint::identity(&point(10, 0), "process_start_ticks");
    assert_eq!(
        samples::peak(&overlapping, interval, expected)["max_gap_ns"],
        Value::Int(80)
    );
    let absent = samples::peak(&[], interval, expected);
    assert!(absent["peak_kib"].is_null());
    assert_eq!(absent["sample_count"], Value::Int(0));
    assert_eq!(absent["max_gap_ns"], Value::Int(200));
}

fn phase_document() -> Value {
    obj! { "schema_version" => 1, "clock_domain" => input::CLOCK, "wm_pid" => 42,
    "phases" => vec![obj! { "name" => "idle", "start_ns" => 100, "end_ns" => 200,
        "before" => point(10, 100), "after" => point(220, 80) }] }
}

#[test]
fn invalid_phase_boundaries_and_limits_are_explicit_unavailable() {
    let directory = Directory::new();
    let raw = phase_document();
    let valid = phases::parse(directory.path(), &[], &raw, &capture());
    assert_eq!(valid["status"].s(), "complete");
    assert_eq!(
        valid["rows"][0]["checkpoints"]["process"]["pss_kib"]["delta"],
        Value::Int(-20)
    );
    let mut bad = raw.clone();
    let mut row = raw["phases"][0].clone();
    row.set("before", point(98, 100));
    bad.set("phases", vec![row]);
    assert_eq!(
        phases::parse(directory.path(), &[], &bad, &capture())["status"].s(),
        "unavailable"
    );
    bad.set(
        "phases",
        vec![raw["phases"][0].clone(); input::MAX_PHASES + 1],
    );
    assert!(
        phases::parse(directory.path(), &[], &bad, &capture())["reason"]
            .s()
            .contains("bound")
    );
    bad = raw;
    bad.set("clock_domain", "wall-clock");
    assert_eq!(
        phases::parse(directory.path(), &[], &bad, &capture())["status"].s(),
        "unavailable"
    );
}

#[test]
fn fixed_evidence_reader_rejects_oversize_symlink_and_invalid_json() {
    let directory = Directory::new();
    let target = directory.path().join("memory-stats-1.json");
    let file = std::fs::File::create(&target).unwrap();
    file.set_len(input::MAX_BYTES + 1).unwrap();
    assert!(
        input::read(directory.path(), "memory-stats-1.json")
            .unwrap_err()
            .contains("limit")
    );
    directory.write("real.json", &obj! { "test" => 1 });
    std::os::unix::fs::symlink(
        directory.path().join("real.json"),
        directory.path().join("memory-stats-2.json"),
    )
    .unwrap();
    assert!(input::read(directory.path(), "memory-stats-2.json").is_err());
    std::fs::write(&target, b"not JSON").unwrap();
    assert!(
        input::read(directory.path(), "memory-stats-1.json")
            .unwrap_err()
            .contains("JSON")
    );
}

#[test]
fn generic_dump_survives_absent_stress_metadata_and_writes_readable_sidecars() {
    let directory = Directory::new();
    let mut capture = capture();
    capture.set(
        "dump_memory",
        obj! { "status" => "partial", "before" => point(10, 100), "after" => point(30, 80) },
    );
    let data = write(directory.path(), &[], &capture).unwrap();
    assert_eq!(data["phases"]["status"].s(), "unavailable");
    assert_eq!(
        data["dump"]["checkpoints"]["process"]["pss_kib"]["delta"],
        Value::Int(-20)
    );
    assert_eq!(
        input::read(directory.path(), "memory-diagnostics.json").unwrap(),
        data
    );
    let markdown = std::fs::read_to_string(directory.path().join("memory-diagnostics.md")).unwrap();
    assert!(
        markdown.contains("not its transient peak")
            && markdown.contains("Workload phase evidence unavailable")
    );
}

#[test]
fn snapshot_legacy_values_remain_unpaired_until_identity_and_windows_are_known() {
    let mut raw = obj! { "heap" => obj! { "pss_kib" => 20 },
    "pre_copy" => obj! { "sample_start_ns" => 1, "sample_end_ns" => 2, "heap" => obj! { "pss_kib" => 10 } },
    "observation_windows" => obj! { "heap_rollup" => obj! { "sample_start_ns" => 3, "sample_end_ns" => 4 } } };
    let legacy = snapshot::parse(&raw, &capture());
    assert_eq!(legacy["status"].s(), "unpaired");
    assert_eq!(
        legacy["measurements"]["heap"]["pss_kib"]["end"],
        Value::Int(20)
    );
    assert!(legacy["measurements"]["heap"]["pss_kib"]["delta"].is_null());
    for (field, value) in [
        ("schema_version", 1),
        ("pid", 42),
        ("process_start_ticks", 7),
    ] {
        raw.set(field, value);
    }
    raw.set("clock_domain", input::CLOCK);
    assert!(
        snapshot::parse(&raw, &capture())["measurements"]["heap"]["pss_kib"]["delta"].is_null()
    );
    raw.set("late_heap", obj! { "pss_kib" => 20 });
    assert_eq!(
        snapshot::parse(&raw, &capture())["measurements"]["heap"]["pss_kib"]["delta"],
        Value::Int(10)
    );
}

#[test]
fn mismatch_preserves_observations_without_claiming_coverage() {
    let dir = Directory::new();
    let mut doc = phase_document();
    let mut phase = doc["phases"][0].clone();
    let mut after = point(220, 80);
    after.set("process_start_ticks", 8);
    phase.set("after", after);
    doc.set("phases", vec![phase]);
    let result = phases::parse(dir.path(), &[], &doc, &capture());
    assert_eq!(result["status"].s(), "unavailable");
    assert!(!result["rows"][0]["checkpoints"].is_null());
}

#[test]
fn phase_vram_excludes_stale_wrong_generation_and_crossing_reads() {
    let directory = Directory::new();
    let observation = |start: u64, end: u64, gen_id: u64, stamp: u64, bytes: u64| {
        obj! {
        "mono_ns"=>start,"sample_end_mono_ns"=>end,
        "processes"=>vec![obj!{"pid"=>42,"started"=>gen_id,"gpu_fdinfo"=>obj!{"status"=>"complete","observed_ns"=>stamp,"sample_end_ns"=>end},
        "gpu_memory_bytes"=>obj!{"0/0/drm-resident-vram"=>bytes,"1/0/drm-resident-vram"=>4}}]}
    };
    let rows = [
        observation(150, 160, 7, 152, 1),
        observation(100, 110, 7, 101, 12),
        observation(120, 130, 8, 121, 999),
        observation(190, 201, 7, 191, 999),
        observation(170, 180, 7, 101, 999),
    ];
    let result = phases::parse(directory.path(), &rows, &phase_document(), &capture());
    let phase = &result["rows"][0]["sampled_vram"];
    assert_eq!(phase["name"].s(), "idle");
    assert_eq!(phase["samples"].i(), 2);
    assert_eq!(phase["peak_bytes"].i(), 16);
    assert_eq!(phase["end_bytes"].i(), 5);
}
