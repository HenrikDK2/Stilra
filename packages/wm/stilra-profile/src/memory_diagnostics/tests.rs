use super::*;
use crate::json::{Style, Value};
use crate::{json, obj};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

mod owners;

struct Directory(PathBuf);

impl Directory {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "stilra-memory-diagnostics-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn write(&self, name: &str, data: &Value) {
        std::fs::write(self.0.join(name), json::dumps(data, Style::Compact)).unwrap();
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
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
    let valid = phases::parse(&directory.0, &[], &raw, &capture());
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
        phases::parse(&directory.0, &[], &bad, &capture())["status"].s(),
        "unavailable"
    );
    bad.set(
        "phases",
        vec![raw["phases"][0].clone(); input::MAX_PHASES + 1],
    );
    assert!(
        phases::parse(&directory.0, &[], &bad, &capture())["reason"]
            .s()
            .contains("bound")
    );
    bad = raw;
    bad.set("clock_domain", "wall-clock");
    assert_eq!(
        phases::parse(&directory.0, &[], &bad, &capture())["status"].s(),
        "unavailable"
    );
}

#[test]
fn fixed_evidence_reader_rejects_oversize_symlink_and_invalid_json() {
    let directory = Directory::new();
    let target = directory.0.join("memory-stats-1.json");
    let file = std::fs::File::create(&target).unwrap();
    file.set_len(input::MAX_BYTES + 1).unwrap();
    assert!(
        input::read(&directory.0, "memory-stats-1.json")
            .unwrap_err()
            .contains("limit")
    );
    directory.write("real.json", &obj! { "test" => 1 });
    std::os::unix::fs::symlink(
        directory.0.join("real.json"),
        directory.0.join("memory-stats-2.json"),
    )
    .unwrap();
    assert!(input::read(&directory.0, "memory-stats-2.json").is_err());
    std::fs::write(&target, b"not JSON").unwrap();
    assert!(
        input::read(&directory.0, "memory-stats-1.json")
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
    let data = write(&directory.0, &[], &capture).unwrap();
    assert_eq!(data["phases"]["status"].s(), "unavailable");
    assert_eq!(
        data["dump"]["checkpoints"]["process"]["pss_kib"]["delta"],
        Value::Int(-20)
    );
    assert_eq!(
        input::read(&directory.0, "memory-diagnostics.json").unwrap(),
        data
    );
    let markdown = std::fs::read_to_string(directory.0.join("memory-diagnostics.md")).unwrap();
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
