//! Verify one stress invocation: its manifest, per-run captures and the ZIP archive.

use super::command::inner_command;
use super::hidden::hidden_evidence;
use super::timing::{command_phases, phase, runner_phases};
use super::worktree::{cache_base, verify_worktree};
use super::{HIDDEN_PHASES, MAIN_PHASES};
use crate::ensure;
use crate::jv::{Field, check, checks, n, parse_file, parse_lines, s, same, show, strings};
use crate::memory::memory_evidence;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use stilra_tool_common::Result;
use stilra_tool_common::json::Json;
use stilra_tool_common::rx::re;

fn read(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn find_all(directory: &Path, name: &str, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(directory).into_iter().flatten().flatten() {
        let path = entry.path();

        if path.is_dir() {
            find_all(&path, name, found);
        } else if path.file_name().is_some_and(|file| file == name) {
            found.push(path);
        }
    }
}

fn harness(directory: &Path, run: &Json, hidden: bool) -> Result<PathBuf> {
    let path = directory.join(run.at("harness_log")?.text()?);
    let text = read(&path)?;
    ensure!(
        re(r"bench slot \d+: cpus [\d,]+, waited ").is_match(&text),
        "no bench slot line in {}",
        path.display()
    );
    let fillers = "1 windows (0 firefox, 0 files, 0 terminals, 1 fillers)";
    ensure!(
        hidden || text.contains(fillers),
        "no filler summary in {}",
        path.display()
    );
    ensure!(
        text.contains("bench-stress workload "),
        "no workload line in {}",
        path.display()
    );
    ensure!(
        !text.contains("fillers had no keyboard enter"),
        "fillers lacked keyboard enter"
    );

    Ok(path)
}

fn trace_rows(trace: &Path, revision: &str) -> Result<(PathBuf, PathBuf)> {
    let parsed = parse_file(trace)?;
    let events = if matches!(parsed, Json::Obj(_)) {
        parsed.at("traceEvents")?.list()?
    } else {
        parsed.list()?
    };
    let names: std::collections::HashSet<&str> = events
        .iter()
        .filter_map(|event| event.get("name").as_str())
        .collect();
    ensure!(
        ["surface-commit", "output-frame"]
            .iter()
            .all(|name| names.contains(name)),
        "trace events lack frames"
    );
    let frames = trace.with_file_name("frames.jsonl");
    let rows = parse_lines(&frames)?;
    ensure!(!rows.is_empty(), "no frame rows in {}", frames.display());

    for row in &rows {
        ensure!(
            row.at("frame_ns")?.as_f64().is_some_and(|ns| ns > 0.0),
            "bad frame_ns: {}",
            show(row)
        );
        row.at("frame")?.uint()?;
    }

    let composed = rows.iter().any(|row| {
        row.at("stages_ns")
            .and_then(|stages| stages.at("compose"))
            .is_ok_and(|v| v.as_f64().is_some_and(|ns| ns > 0.0))
    });
    ensure!(composed, "no composed frame in {}", frames.display());
    let report = trace.with_file_name("report.json");
    check(parse_file(&report)?.at("session")?, "git_rev", &s(revision))?;
    ensure!(
        trace.with_file_name("stress.md").is_file(),
        "missing stress.md beside {}",
        trace.display()
    );

    Ok((frames, report))
}

fn verify_run(
    directory: &Path,
    reference: &str,
    revision: &str,
    workload: &[&str],
    run: &Json,
) -> Result<Vec<PathBuf>> {
    let hidden = workload.contains(&"--hidden-workspace");
    let index = run.at("index")?.uint()?;
    checks(
        run,
        &[
            ("success", Json::Bool(true)),
            ("exit_code", n(0)),
            ("error", Json::Null),
        ],
    )?;
    let console = directory.join(run.at("console_log")?.text()?);
    ensure!(
        !re(r"error \(ignored\):.*bash-interactive").is_match(&read(&console)?),
        "ignored bash-interactive error in {}",
        console.display()
    );
    let command: Vec<String> = run
        .at("command")?
        .list()?
        .iter()
        .map(|word| word.text().map(String::from))
        .collect::<Result<_>>()?;
    ensure!(
        command
            .iter()
            .any(|word| word == "STILRA_BENCH_PROFILE=release"),
        "not a release command: {command:?}"
    );
    inner_command(&command, workload, index)?;
    let captures = directory.join(run.at("captures")?.text()?);
    let log = harness(directory, run, hidden)?;
    let mut traces = Vec::new();
    find_all(&captures, "wm.trace.json", &mut traces);
    ensure!(traces.len() == 1, "expected one trace: {traces:?}");
    let (frames, report_path) = trace_rows(&traces[0], revision)?;
    let report = parse_file(&report_path)?;
    let mut artifacts = vec![traces[0].clone(), frames, report_path, log, console];
    let parent = traces[0].parent().unwrap_or(&captures);

    if hidden {
        artifacts.extend(hidden_evidence(&captures)?);
        artifacts.extend(memory_evidence(parent, &report, &HIDDEN_PHASES)?);
    } else if reference == "HEAD" {
        artifacts.extend(memory_evidence(parent, &report, &MAIN_PHASES)?);
    }

    artifacts.extend(command_phases(
        &directory.join(format!("run-{index:03}")),
        reference == "HEAD",
    )?);

    Ok(artifacts)
}

fn member_bytes(archive: &Path, member: &str) -> Result<Vec<u8>> {
    let escaped: String = member
        .chars()
        .flat_map(|c| {
            if "*?[]\\".contains(c) {
                vec!['\\', c]
            } else {
                vec![c]
            }
        })
        .collect();
    let done = Command::new("unzip")
        .arg("-p")
        .arg(archive)
        .arg(escaped)
        .output()
        .map_err(|error| format!("unzip: {error}"))?;
    ensure!(done.status.success(), "archive lacks {member}");

    Ok(done.stdout)
}

fn verify_archive(directory: &Path, manifest: &Json, artifacts: &[PathBuf]) -> Result<()> {
    let archive = directory.with_extension("zip");
    let tested = Command::new("unzip")
        .arg("-tq")
        .arg(&archive)
        .output()
        .map_err(|error| format!("unzip: {error}"))?;
    ensure!(
        tested.status.success(),
        "corrupt archive {}",
        archive.display()
    );
    let name = directory
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stored = Json::parse(&String::from_utf8_lossy(&member_bytes(
        &archive,
        &format!("{name}/manifest.json"),
    )?))?;
    ensure!(same(&stored, manifest), "archived manifest differs");

    for path in artifacts {
        let relative = path
            .strip_prefix(directory)
            .map_err(|_| format!("{} is outside the run", path.display()))?;
        let member = format!("{name}/{}", relative.display());
        let saved = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
        ensure!(
            member_bytes(&archive, &member)? == saved,
            "archived {member} differs"
        );
    }

    Ok(())
}

fn check_manifest(
    manifest: &Json,
    reference: &str,
    revision: &str,
    workloads: &[Vec<&str>],
) -> Result<()> {
    let wants = [
        ("requested_ref", s(reference)),
        ("resolved_revision", s(revision)),
        ("profile", s("release")),
        ("state", s("complete")),
        ("error", Json::Null),
        ("runs_requested", n(workloads.len() as u64)),
    ];
    checks(manifest, &wants)?;
    ensure!(
        manifest.at("runs")?.list()?.len() == workloads.len(),
        "run count: {}",
        show(manifest)
    );
    let expected = expected_workloads(workloads);

    if workloads.len() == 1 {
        checks(
            manifest,
            &[("schema_version", n(1)), ("workload", expected[0].clone())],
        )
    } else {
        let all = Json::Arr(expected);
        checks(
            manifest,
            &[
                ("schema_version", n(2)),
                ("workload", Json::Null),
                ("runs_per_workload", n(1)),
            ],
        )?;
        ensure!(
            same(manifest.at("workloads")?, &all),
            "workloads differ: {}",
            show(manifest)
        );

        Ok(())
    }
}

fn expected_workloads(workloads: &[Vec<&str>]) -> Vec<Json> {
    let row = |args: &Vec<&str>| {
        Json::Obj(vec![
            ("recipe".into(), s("bench-stress")),
            ("args".into(), strings(args)),
        ])
    };

    workloads.iter().map(row).collect()
}

pub fn verify(
    directory: &Path,
    reference: &str,
    revision: &str,
    workloads: &[Vec<&str>],
) -> Result<()> {
    verify_with(directory, reference, revision, workloads, verify_run)
}

/// `verify` with the per-run evidence check supplied by the caller.
pub fn verify_with(
    directory: &Path,
    reference: &str,
    revision: &str,
    workloads: &[Vec<&str>],
    mut run_check: impl FnMut(&Path, &str, &str, &[&str], &Json) -> Result<Vec<PathBuf>>,
) -> Result<()> {
    let manifest = parse_file(&directory.join("manifest.json"))?;
    check_manifest(&manifest, reference, revision, workloads)?;
    let expected = expected_workloads(workloads);
    let (results, mut artifacts) = (directory.parent().unwrap_or(directory), Vec::new());
    let mut label = String::new();

    for (index, (workload, run)) in (1u64..).zip(workloads.iter().zip(manifest.at("runs")?.list()?))
    {
        check(run, "index", &n(index))?;

        if workloads.len() > 1 {
            check(run, "workload_index", &n(index))?;
            ensure!(
                same(run.at("workload")?, &expected[index as usize - 1]),
                "run workload: {}",
                show(run)
            );
        }

        label.clear();
        let _ = write!(label, "{reference}:{index}");
        artifacts.extend(phase(results, "verify-workload", Some(&label), || {
            run_check(directory, reference, revision, workload, run)
        })?);
    }

    phase(results, "verify-archive", Some(reference), || {
        verify_archive(directory, &manifest, &artifacts)
    })?;
    runner_phases(directory, workloads.len() as u64)?;
    verify_worktree(&manifest, revision, cache_base())?;
    println!(
        "stress-vm: {reference} {revision}: {} release workloads, captures and ZIP verified",
        workloads.len()
    );

    Ok(())
}
