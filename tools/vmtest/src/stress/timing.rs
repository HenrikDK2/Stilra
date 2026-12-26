//! Record orchestration durations and validate revision-owned command measurements.

use crate::ensure;
use crate::jsonout::Value;
use crate::jv::{Field, check, checks, n, parse_lines, s, show};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;
use stilra_tool_common::Result;
use stilra_tool_common::json::Json;

fn record(directory: &Path, text: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(directory)?;
    let mut output = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(directory.join("vm-timings.jsonl"))?;

    writeln!(output, "{text}")
}

/// Run `body`, then print and append its duration row, whether or not it succeeded.
pub fn phase<T>(
    directory: &Path,
    name: &str,
    reference: Option<&str>,
    body: impl FnOnce() -> Result<T>,
) -> Result<T> {
    let started = Instant::now();
    let result = body();
    let row = Value::obj([
        ("schema_version", 1usize.into()),
        ("clock", "monotonic-duration".into()),
        ("phase", name.into()),
        ("reference", reference.map_or(Value::Null, Value::from)),
        ("seconds", Value::Float(started.elapsed().as_secs_f64())),
        ("success", result.is_ok().into()),
    ]);
    let text = row.compact();
    println!("stress-vm-timing: {text}");

    if let Err(error) = record(directory, &text) {
        println!("stress-vm: cannot record {name} timing: {error}");
    }

    result
}

fn nonnegative(value: &Json) -> Result<()> {
    ensure!(
        value
            .as_f64()
            .is_some_and(|number| number.is_finite() && number >= 0.0),
        "not a duration: {}",
        show(value)
    );

    Ok(())
}

pub fn runner_phases(directory: &Path, runs: u64) -> Result<()> {
    ensure!(runs > 0, "no stress runs");
    let rows = parse_lines(&directory.with_extension("timings.jsonl"))?;
    let mut expected: Vec<(String, Option<u64>)> = vec![("prepare".into(), None)];

    for index in 1..=runs {
        expected.extend(
            ["invoke", "verify-source", "collect"].map(|name| (name.to_string(), Some(index))),
        );
    }

    expected.extend([("archive".to_string(), None), ("cleanup".to_string(), None)]);
    let observed: Vec<(String, Option<u64>)> = rows
        .iter()
        .map(|row| {
            Ok((
                row.at("phase")?.text()?.to_string(),
                match row.at("run_index")? {
                    Json::Null => None,
                    index => Some(index.uint()?),
                },
            ))
        })
        .collect::<Result<_>>()?;
    ensure!(observed == expected, "runner phases {observed:?}");
    let name = directory
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();

    for row in &rows {
        let wants = [
            ("schema_version", n(1)),
            ("clock", s("monotonic-duration")),
            ("manifest", s(&format!("{name}/manifest.json"))),
            ("success", Json::Bool(true)),
        ];
        checks(row, &wants)?;
        nonnegative(row.at("seconds")?)?;
    }

    Ok(())
}

pub fn command_phases(directory: &Path, required: bool) -> Result<Vec<PathBuf>> {
    let path = directory.join("logs/command-metrics.jsonl");

    if !path
        .try_exists()
        .map_err(|error| format!("{}: {error}", path.display()))?
    {
        ensure!(!required, "missing {}", path.display());
        println!("stress-vm: selected revision has no command phase metrics");

        return Ok(Vec::new());
    }

    let rows = parse_lines(&path)?;
    let expected = ["stress-release-build", "stress-tool-build", "bench-stress"];
    let observed: Vec<&str> = rows
        .iter()
        .map(|row| row.at("phase")?.text())
        .collect::<Result<_>>()?;

    if required {
        ensure!(observed == expected, "command phases {observed:?}");
    } else {
        let seen: std::collections::HashSet<&str> = observed.iter().copied().collect();
        let missing: Vec<&str> = expected
            .iter()
            .copied()
            .filter(|name| !seen.contains(name))
            .collect();

        if !missing.is_empty() {
            println!("stress-vm: selected revision lacks command phases: {missing:?}");
        }
    }

    for row in &rows {
        check(row, "schema_version", &n(1))?;

        if required {
            check(row, "exit_code", &n(0))?;
        }

        for key in [
            "wall_seconds",
            "child_user_seconds",
            "child_system_seconds",
            "child_peak_rss_kib",
        ] {
            nonnegative(row.at(key)?)?;
        }

        ensure!(
            row.at("available_cpus")?.uint()? > 0,
            "no cpus: {}",
            show(row)
        );
        println!(
            "stress-vm: {} {:.3}s",
            row.at("phase")?.text()?,
            row.at("wall_seconds")?.as_f64().unwrap_or(0.0)
        );
    }

    Ok(vec![path, directory.join("logs/timings.tsv")])
}
