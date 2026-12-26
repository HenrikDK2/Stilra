//! `stress-batch --analyze` over small fixture batch directories: one report, and two pooled.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const TABLES: &str = "| phase | wall s | wm CPU s | PSS MiB | probes | lag p50 ms | p95 | max |\n|---|---:|---:|---:|---:|---:|---:|---:|\n| spawn | 6 | {cpu} | 400 | 1 | 1 | {lag} | 30 |\n| idle | 2 | 1 | 410 | 0 | - | - | - |\n\n| phase | process | CPU s | % core | wakeups/s |\n|---|---|---:|---:|---:|\n| spawn | panel | 2.0 | 1 | 2 |\n";

fn dir(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("batch-analyze-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

/// One capture: `cpu` seconds in the wm, `lag` ms in the spawn phase, optional profiler counters.
fn capture(run: &Path, cpu: f64, lag: f64, profiler: Option<&str>) {
    let path = run.join("captures/stress");
    fs::create_dir_all(&path).unwrap();
    fs::write(
        path.join("stress.phases.json"),
        r#"{"phases":[{"name":"spawn","start_ns":0,"end_ns":10},{"name":"idle","start_ns":10,"end_ns":20}]}"#,
    )
    .unwrap();
    let table = TABLES
        .replace("{cpu}", &format!("{cpu:.2}"))
        .replace("{lag}", &format!("{lag:.1}"));
    fs::write(path.join("stress.md"), table).unwrap();
    fs::write(path.join("frames.jsonl"), "").unwrap();
    if let Some(text) = profiler {
        fs::write(path.join("profiler.json"), text).unwrap();
    }
}

fn profiler(a_on: bool, b_on: bool) -> String {
    let site = |name: &str, on: bool, hits: u32| {
        format!(
            r#"{{"name":"{name}","file":"packages/stilra-wm/x.rs","line":1,"on":{on},"hits":{hits},"startup":0}}"#
        )
    };
    format!(
        r#"{{"opt_switches":[{},{}],"opt_active":{{"a":2}}}}"#,
        site("a", a_on, 40),
        site("b", b_on, 0)
    )
}

/// 12 screening rows over switches a (saves 1 s of 10) and b (nothing), then one planned run
/// that never started (an OOM kill) and one with no profiler.json.
fn batch(name: &str, shift: f64) -> PathBuf {
    let root = dir(name);
    let mut rows = Vec::new();
    for i in 0..12 {
        let (a, b) = (i % 2 == 0, (i / 2) % 2 == 0);
        let noise = f64::from(i % 3) * 0.05 + shift;
        let cpu = 8.0 - if a { 1.0 } else { 0.0 } + noise;
        let lag = 20.0 + if a { -4.0 } else { 0.0 } + noise;
        let text = (i != 11).then(|| profiler(a, b));
        capture(
            &root.join(format!("run-{:03}", i + 1)),
            cpu,
            lag,
            text.as_deref(),
        );
        rows.push(format!(
            r#"{{"center":false,"on":[{a},{b}],"seconds":{}}}"#,
            100 + i
        ));
    }
    rows.push(r#"{"center":false,"on":[true,true],"failure_kind":"oom","seconds":7}"#.into());
    fs::write(
        root.join("design.json"),
        format!(
            r#"{{"design":"pb","seed":1,"metric":"cpu-s","switches":["a","b"],"runs":[{}]}}"#,
            rows.join(",")
        ),
    )
    .unwrap();
    root
}

fn analyze(dirs: &[&Path]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_stilra-bench"))
        .arg("stress-batch")
        .arg("--analyze")
        .args(dirs)
        .output()
        .unwrap()
}

fn text(output: &Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn one_batch_reports_mde_hits_timing_phases_and_failures() {
    let first = batch("one", 0.0);
    let report = text(&analyze(&[&first]));
    let written = fs::read_to_string(first.join("batch.md")).unwrap();
    assert_eq!(written.trim(), report.trim());
    for needle in [
        "MDE (2 SE)",
        "`neutral` means no effect above the MDE",
        "## Switch hits",
        "| a | 240 | 200 | 22 |",
        "## Input lag by phase",
        "| spawn |",
        "## Run times",
        "13 runs timed",
        "## Failed runs",
        "run-013: [oom]",
        "No profiler.json in run-012",
    ] {
        assert!(report.contains(needle), "missing {needle:?} in\n{report}");
    }
    let summary = report
        .lines()
        .find(|l| l.starts_with("| a | wm"))
        .unwrap_or_else(|| panic!("no summary row for a in\n{report}"));
    assert!(summary.ends_with("| gain |"), "{summary}");
    let b = report.lines().find(|l| l.starts_with("| b | ")).unwrap();
    assert!(b.contains("not exercised"), "{b}");
    let _ = fs::remove_dir_all(&first);
}

#[test]
fn instructions_fallback_keeps_the_cpu_verdict() {
    let first = batch("fallback", 0.0);
    let cpu_report = text(&analyze(&[&first]));
    let fallback = Command::new(env!("CARGO_BIN_EXE_stilra-bench"))
        .args(["stress-batch", "--analyze"])
        .arg(&first)
        .args(["--metric", "instructions"])
        .output()
        .unwrap();
    let fallback = text(&fallback);
    assert!(fallback.contains("falls back to wm+panel CPU s"));
    let verdict = |report: &str| {
        report
            .lines()
            .find(|row| row.starts_with("| a | wm"))
            .unwrap()
            .to_owned()
    };
    assert_eq!(verdict(&cpu_report), verdict(&fallback));
    assert!(verdict(&fallback).ends_with("| gain |"));
    fs::remove_dir_all(&first).unwrap();
}

#[test]
fn corrupt_profiler_data_is_reported_as_a_failed_run() {
    let first = batch("corrupt-profiler", 0.0);
    let profile = first.join("run-002/captures/stress/profiler.json");
    fs::write(&profile, "{").unwrap();
    let report = text(&analyze(&[&first]));
    assert!(report.contains("11 of 13 runs finished"));
    assert!(report.contains(&format!("run-002: [{}:", profile.display())));
    assert!(report.contains("No profiler.json in run-012"));
    fs::remove_dir_all(&first).unwrap();
}

#[test]
fn captures_without_their_manifest_completion_are_excluded() {
    let first = batch("missing-completion", 0.0);
    let runs = (2..=12)
        .map(|index| format!(r#"{{"index":{index},"success":{}}}"#, index != 2))
        .collect::<Vec<_>>()
        .join(",");
    fs::write(
        first.join("manifest.json"),
        format!(r#"{{"state":"complete","runs_requested":12,"runs":[{runs}]}}"#),
    )
    .unwrap();
    let report = text(&analyze(&[&first]));
    assert!(report.contains("10 of 13 runs finished"));
    assert!(report.contains("run-001: [run completion metadata missing]"));
    assert!(report.contains("run-002: [run failed or incomplete]"));
    fs::remove_dir_all(&first).unwrap();
}

#[test]
fn several_batches_pool_into_one_report_beside_the_first() {
    let (first, second) = (batch("pool-a", 0.0), batch("pool-b", 0.3));
    let report = text(&analyze(&[&first, &second]));
    assert!(report.contains("pooled from 2 directories"), "{report}");
    assert!(report.contains("24 of 26 runs finished") || report.contains("of 26 runs"));
    assert!(first.join("batch-pooled.md").is_file());
    assert!(!first.join("batch.md").exists());
    let other = dir("pool-other");
    fs::write(
        other.join("design.json"),
        r#"{"design":"pb","metric":"cpu-s","switches":["a","z"],"runs":[]}"#,
    )
    .unwrap();
    let mismatch = analyze(&[&first, &other]);
    assert!(!mismatch.status.success());
    assert!(String::from_utf8_lossy(&mismatch.stderr).contains("same switches"));
    for d in [first, second, other] {
        let _ = fs::remove_dir_all(d);
    }
}
