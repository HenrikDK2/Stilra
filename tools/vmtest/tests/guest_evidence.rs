//! Ports of the former guest.py cases: batch evidence selection and failure timing without a VM.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use stilra_tool_common::testing::TempDir;
use stilra_vmtest::stress::timing::{command_phases, phase, runner_phases};
use stilra_vmtest::stress::verify::verify_with;
use stilra_vmtest::stress::{HIDDEN_WORKLOAD, WORKLOAD};

const NAME: &str = "HEAD-revision-unique";

fn quoted(args: &[&str]) -> String {
    let items: Vec<String> = args.iter().map(|arg| format!("\"{arg}\"")).collect();

    format!("[{}]", items.join(","))
}

fn timing_rows(phases: &[(&str, Option<u64>)]) -> Vec<String> {
    phases
        .iter()
        .map(|(name, index)| {
            let run = index.map_or("null".to_string(), |index| index.to_string());
            format!(
                "{{\"schema_version\":1,\"clock\":\"monotonic-duration\",\"manifest\":\"{NAME}/manifest.json\",\"phase\":\"{name}\",\"run_index\":{run},\"seconds\":0.125,\"success\":true}}"
            )
        })
        .collect()
}

fn two_run_phases() -> Vec<(&'static str, Option<u64>)> {
    let mut phases = vec![("prepare", None)];

    for index in 1..=2 {
        phases.extend(["invoke", "verify-source", "collect"].map(|name| (name, Some(index))));
    }

    phases.extend([("archive", None), ("cleanup", None)]);
    phases
}

struct Fixture {
    root: TempDir,
    directory: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = TempDir::new("guest-evidence");
        let directory = root.path().join(NAME);
        fs::create_dir(&directory).unwrap();

        Self { root, directory }
    }

    fn save_phases(&self) {
        let text = timing_rows(&two_run_phases()).join("\n") + "\n";
        fs::write(self.directory.with_extension("timings.jsonl"), text).unwrap();
    }

    fn save_batch(&self, corrupt_second: bool) -> Vec<PathBuf> {
        let plans: Vec<String> = [&WORKLOAD[..], &HIDDEN_WORKLOAD[..]]
            .iter()
            .map(|args| format!("{{\"recipe\":\"bench-stress\",\"args\":{}}}", quoted(args)))
            .collect();
        let runs: Vec<String> = plans
            .iter()
            .enumerate()
            .map(|(at, plan)| {
                let index = at + 1;
                format!("{{\"index\":{index},\"workload_index\":{index},\"workload\":{plan}}}")
            })
            .collect();
        let tree = self.root.path().join("removed-worktree");
        let manifest = format!(
            "{{\"schema_version\":2,\"requested_ref\":\"HEAD\",\"resolved_revision\":\"revision\",\"profile\":\"release\",\"state\":\"complete\",\"error\":null,\"runs_requested\":2,\"runs_per_workload\":1,\"workload\":null,\"workloads\":[{}],\"worktree\":\"{}\",\"worktree_cached\":false,\"runs\":[{}]}}",
            plans.join(","),
            tree.display(),
            runs.join(",")
        );
        let stage = self.root.path().join("stage").join(NAME);
        let mut paths = Vec::new();

        for index in 1..=2 {
            let path = self.directory.join(format!("run-{index:03}/evidence"));
            let text = format!("independent workload {index}");
            let archived = if corrupt_second && index == 2 {
                "stale first workload"
            } else {
                &text
            };
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, &text).unwrap();
            let member = stage.join(format!("run-{index:03}/evidence"));
            fs::create_dir_all(member.parent().unwrap()).unwrap();
            fs::write(member, archived).unwrap();
            paths.push(path);
        }

        fs::write(self.directory.join("manifest.json"), &manifest).unwrap();
        fs::write(stage.join("manifest.json"), &manifest).unwrap();
        let archive = self.directory.with_extension("zip");
        let done = Command::new("zip")
            .current_dir(stage.parent().unwrap())
            .arg("-qr")
            .arg(&archive)
            .arg(NAME)
            .status()
            .unwrap();
        assert!(done.success());
        self.save_phases();

        paths
    }

    fn timing_lines(&self) -> Vec<String> {
        fs::read_to_string(self.root.path().join("vm-timings.jsonl"))
            .unwrap()
            .lines()
            .map(|line| line.replace(' ', ""))
            .collect()
    }
}

fn run_batch(
    fixture: &Fixture,
    paths: &[PathBuf],
) -> (stilra_tool_common::Result<()>, Vec<String>) {
    let workloads = vec![WORKLOAD.to_vec(), HIDDEN_WORKLOAD.to_vec()];
    let mut seen = Vec::new();
    let mut calls = 0;
    let result = verify_with(
        &fixture.directory,
        "HEAD",
        "revision",
        &workloads,
        |_, _, _, workload, _| {
            seen.push(workload.join(" "));
            calls += 1;

            Ok(vec![paths[calls - 1].clone()])
        },
    );

    (result, seen)
}

#[test]
fn batch_verifies_both_workloads_and_independent_archive_members() {
    let fixture = Fixture::new();
    let paths = fixture.save_batch(false);
    let (result, seen) = run_batch(&fixture, &paths);
    result.unwrap();

    assert_eq!(seen, [WORKLOAD.join(" "), HIDDEN_WORKLOAD.join(" ")]);
    let rows = fixture.timing_lines();
    let references: Vec<&str> = ["\"HEAD:1\"", "\"HEAD:2\"", "\"HEAD\""].to_vec();
    assert_eq!(rows.len(), 3);

    for (row, reference) in rows.iter().zip(references) {
        assert!(row.contains(&format!("\"reference\":{reference}")), "{row}");
    }
}

#[test]
fn second_archive_member_must_match_its_own_workload() {
    let fixture = Fixture::new();
    let paths = fixture.save_batch(true);
    let (result, _) = run_batch(&fixture, &paths);

    assert!(result.is_err());
    let rows = fixture.timing_lines();
    let last = rows.last().unwrap();
    assert!(last.contains("\"phase\":\"verify-archive\""), "{last}");
    assert!(last.contains("\"success\":false"), "{last}");
}

#[test]
fn runner_phases_reject_wrong_run_or_failed_phase() {
    let fixture = Fixture::new();
    fixture.save_phases();
    runner_phases(&fixture.directory, 2).unwrap();
    let path = fixture.directory.with_extension("timings.jsonl");
    let rows = timing_rows(&two_run_phases());

    for (from, to) in [
        ("\"run_index\":2", "\"run_index\":1"),
        ("\"run_index\":2", "\"run_index\":2.5"),
        ("\"success\":true", "\"success\":false"),
        ("\"seconds\":0.125", "\"seconds\":-1"),
    ] {
        let mut altered = rows.clone();
        altered[4] = altered[4].replace(from, to);
        fs::write(&path, altered.join("\n")).unwrap();

        assert!(runner_phases(&fixture.directory, 2).is_err(), "{to}");
    }
}

fn metric_row(name: &str, exit_code: u32) -> String {
    format!(
        "{{\"schema_version\":1,\"phase\":\"{name}\",\"wall_seconds\":0.1,\"exit_code\":{exit_code},\"child_user_seconds\":0.02,\"child_system_seconds\":0.01,\"child_peak_rss_kib\":1024,\"available_cpus\":4}}"
    )
}

#[test]
fn legacy_missing_metrics_are_explicit_but_current_metrics_are_required() {
    let fixture = Fixture::new();
    let directory: &Path = &fixture.directory;
    assert_eq!(
        command_phases(directory, false).unwrap(),
        Vec::<PathBuf>::new()
    );
    assert!(command_phases(directory, true).is_err());
    let path = directory.join("logs/command-metrics.jsonl");
    fs::create_dir(path.parent().unwrap()).unwrap();
    let names = ["stress-release-build", "stress-tool-build", "bench-stress"];
    let rows: Vec<String> = names.iter().map(|name| metric_row(name, 0)).collect();
    fs::write(&path, rows.join("\n")).unwrap();
    assert!(command_phases(directory, true).unwrap().contains(&path));
    fs::write(&path, &rows[2]).unwrap();
    assert!(command_phases(directory, false).unwrap().contains(&path));
    assert!(command_phases(directory, true).is_err());
    let failed = [rows[0].clone(), metric_row(names[1], 23), rows[2].clone()];
    fs::write(&path, failed.join("\n")).unwrap();

    assert!(command_phases(directory, true).is_err());
}

#[test]
fn timing_write_failure_does_not_replace_workload_failure() {
    let fixture = Fixture::new();
    let occupied = fixture.root.path().join("not-a-directory");
    fs::write(&occupied, "occupied").unwrap();
    let result: stilra_tool_common::Result<()> =
        phase(&occupied, "failed", None, || Err("workload failed".into()));

    assert_eq!(result.unwrap_err(), "workload failed");
}

#[test]
fn rejects_borrowed_captures_before_reading_any_logs() {
    use stilra_vmtest::stress::verify::verify;

    let fixture = Fixture::new();
    fixture.save_batch(false);
    let path = fixture.directory.join("manifest.json");
    let manifest = fs::read_to_string(&path).unwrap().replace(
        r#""index":1,"workload_index""#,
        r#""index":1,"success":true,"exit_code":0,"error":null,"captures":"run-002/captures","workload_index""#,
    );
    fs::write(path, manifest).unwrap();
    let verify_batch = |workloads: &[Vec<&str>]| {
        verify(&fixture.directory, "HEAD", "revision", workloads).unwrap_err()
    };
    let error = verify_batch(&[WORKLOAD.to_vec(), HIDDEN_WORKLOAD.to_vec()]);
    assert!(error.contains("captures: expected"), "{error}");
    assert!(verify_batch(&[]).contains("no stress workloads"));
}
