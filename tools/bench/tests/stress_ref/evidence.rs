//! Assert the saved evidence independently of the runner's copying and ZIP code.

use super::fixture::{Fixture, assert_success, path_text};
use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use stilra_tool_common::json::Json;

pub fn manifest(artifact: &Path) -> Json {
    Json::parse(&fs::read_to_string(artifact.join("manifest.json")).unwrap()).unwrap()
}

pub fn assert_identity(found: &Json, requested: &str, revision: &str, runs: usize) {
    assert_eq!(found.get("schema_version").as_f64(), Some(1.0));
    assert_eq!(found.get("workloads"), &Json::Null);
    assert_eq!(found.get("requested_ref").as_str(), Some(requested));
    assert_eq!(found.get("resolved_revision").as_str(), Some(revision));
    assert_eq!(found.get("worktree_cached"), &Json::Bool(false));
    assert_eq!(found.get("profile").as_str(), Some("release"));
    assert_eq!(found.get("runtime_umask").as_str(), Some("077"));
    assert_eq!(found.get("runs_requested").as_f64(), Some(runs as f64));
    assert_eq!(
        found.get("workload").get("recipe").as_str(),
        Some("bench-stress")
    );
}

pub fn assert_call(fixture: &Fixture, index: usize, revision: &str, args: &[&str]) {
    let mut expected = vec!["bench-stress".to_owned()];
    expected.extend(args.iter().map(|arg| (*arg).to_owned()));
    expected.extend(["--out".into(), format!(".target/stress/run-{index:03}")]);
    assert_eq!(fixture.call_args(index), expected);
    assert_eq!(fixture.call_text(index, "revision").trim(), revision);
    assert_eq!(fixture.call_text(index, "umask"), "0077\n");
    let cwd = fixture.call_text(index, "cwd");
    assert!(Path::new(cwd.trim()).starts_with(fixture.repo.join(".target/stress-worktrees")));
}

pub fn assert_run_files(fixture: &Fixture, artifact: &Path, index: usize) {
    let run = artifact.join(format!("run-{index:03}"));
    let console = fs::read_to_string(run.join("console.log")).unwrap();
    assert!(console.contains(&format!("run {index} stdout")));
    assert!(console.contains(&format!("run {index} stderr")));
    let harness = fs::read_to_string(run.join("bench-stress.log")).unwrap();
    assert!(harness.starts_with(&format!("harness-first-{index}\n")));
    assert!(harness.ends_with(&format!("harness-last-{index}\n")));
    assert_eq!(harness.lines().count(), 402);
    assert_eq!(
        fs::read_to_string(run.join("logs/bench-stress.log")).unwrap(),
        harness
    );
    assert_eq!(
        fs::read_to_string(run.join("logs/wm.log")).unwrap(),
        format!("diagnostic for run {index}\n")
    );
    assert_eq!(
        fs::read_to_string(run.join("captures/profile/report.md")).unwrap(),
        format!("capture for run {index}\n")
    );
    assert_eq!(
        fs::read_to_string(run.join("captures/profile/.hidden/samples")).unwrap(),
        format!("hidden evidence {index}\n")
    );
    let link = run.join("captures/profile/external-link");
    assert!(link.is_symlink());
    assert_eq!(
        fs::read_link(link).unwrap(),
        fixture.root.join("outside-secret.txt")
    );
    assert_eq!(
        fs::read_to_string(fixture.root.join("outside-secret.txt")).unwrap(),
        "outside content\n"
    );
}

pub fn assert_status(found: &Json, index: usize, code: i32) {
    let run = &found.get("runs").items()[index - 1];
    assert_eq!(run.get("index").as_f64(), Some(index as f64));
    assert_eq!(run.get("exit_code").as_f64(), Some(f64::from(code)));
    assert_eq!(run.get("success").as_bool(), Some(code == 0));
    assert_eq!(run.get("signal"), &Json::Null);
    let command = run.get("command").items();
    assert_eq!(command[0].as_str(), Some("nix"));
    assert!(command.iter().any(|arg| arg.as_str() == Some("--command")));
    assert!(command.iter().any(|arg| arg.as_str() == Some("just")));
    for (field, name) in [
        ("console_log", "console.log"),
        ("harness_log", "bench-stress.log"),
        ("captures", "captures"),
    ] {
        let recorded = run.get(field).as_str().unwrap();
        assert!(recorded.ends_with(&format!("run-{index:03}/{name}")));
    }
}

pub fn assert_timings(artifact: &Path, phases: &[(&str, Option<usize>, bool)]) {
    let rows: Vec<_> = fs::read_to_string(artifact.with_extension("timings.jsonl"))
        .unwrap()
        .lines()
        .map(|line| Json::parse(line).unwrap())
        .collect();
    assert_eq!(rows.len(), phases.len());
    for (row, (phase, index, success)) in rows.iter().zip(phases) {
        assert_eq!(row.get("schema_version").as_f64(), Some(1.0));
        assert_eq!(row.get("clock").as_str(), Some("monotonic-duration"));
        assert_eq!(row.get("phase").as_str(), Some(*phase));
        assert_eq!(row.get("run_index").as_f64(), index.map(|i| i as f64));
        assert_eq!(row.get("success").as_bool(), Some(*success));
        let seconds = row.get("seconds").as_f64().unwrap();
        assert!(seconds.is_finite() && seconds >= 0.0, "{row:?}");
        assert_eq!(
            row.get("manifest").as_str().unwrap(),
            format!(
                "{}/manifest.json",
                artifact.file_name().unwrap().to_string_lossy()
            )
        );
    }
}

pub fn assert_zip(artifact: &Path, output: &Output) {
    let mut zip = artifact.as_os_str().to_os_string();
    zip.push(".zip");
    assert!(Path::new(&zip).is_file());
    let reported = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(reported.contains(path_text(Path::new(&zip))), "{reported}");
    let checked = Command::new("python3")
        .args(["-c", VERIFY_ZIP])
        .arg(artifact)
        .output()
        .unwrap();
    assert_success(&checked);
}

const VERIFY_ZIP: &str = r#"
import os
import pathlib
import stat
import sys
import zipfile

root = pathlib.Path(sys.argv[1])
with zipfile.ZipFile(str(root) + '.zip') as archive:
    assert archive.testzip() is None
    expected = set()
    for directory, folders, files in os.walk(root, followlinks=False):
        for name in folders + files:
            path = pathlib.Path(directory) / name
            member = root.name + '/' + path.relative_to(root).as_posix()
            if path.is_symlink():
                expected.add(member)
                info = archive.getinfo(member)
                assert stat.S_ISLNK(info.external_attr >> 16), member
                assert archive.read(member) == os.fsencode(os.readlink(path)), member
            elif path.is_file():
                expected.add(member)
                assert archive.read(member) == path.read_bytes(), member
    actual = {entry.filename for entry in archive.infolist() if not entry.is_dir()}
    assert actual == expected, (actual - expected, expected - actual)
"#;
