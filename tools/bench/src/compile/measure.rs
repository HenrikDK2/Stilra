//! One measured cargo build: instructions over the whole process tree (`perf stat`, robust to
//! other agents compiling at the same time), wall time, and per-unit durations as the fallback
//! when perf is unavailable (cargo's `--timings` report).

use crate::common::Result;
use crate::common::json::Json;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

#[derive(Clone, Debug, Default)]
pub struct Sample {
    /// User-space instructions of cargo and every child; `None` without perf.
    pub instructions: Option<u64>,
    pub wall: f64,
    /// Per-unit (target, seconds), slowest first; empty when perf measured.
    pub units: Vec<(String, f64)>,
}

/// Whether `perf stat` can count user instructions here (not in most cloud containers).
pub fn perf_available() -> bool {
    let probe = std::env::temp_dir().join(format!("compile-bench-perf-{}", std::process::id()));
    let status = Command::new("perf")
        .args(["stat", "-x,", "-e", "instructions:u", "-o"])
        .arg(&probe)
        .args(["--", "true"])
        .output();
    let counted = fs::read_to_string(&probe)
        .ok()
        .and_then(|text| parse_perf(&text))
        .is_some();
    let _ = fs::remove_file(&probe);
    status.is_ok_and(|out| out.status.success()) && counted
}

/// The instruction count of `perf stat -x,` output (`VALUE,UNIT,EVENT,...`).
pub fn parse_perf(text: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        let mut fields = line.split(',');
        let value = fields.next()?.trim().parse().ok()?;
        fields
            .any(|field| field.starts_with("instructions"))
            .then_some(value)
    })
}

/// Per-unit (name, seconds) from the `UNIT_DATA` array of cargo's `--timings` report, slowest
/// first.
pub fn parse_timings(html: &str) -> Vec<(String, f64)> {
    let Some((_, rest)) = html.split_once("const UNIT_DATA = ") else {
        return Vec::new();
    };
    let array = rest.split_once(";\n").map_or(rest, |(array, _)| array);
    let Ok(data) = Json::parse(array) else {
        return Vec::new();
    };
    let mut units: Vec<(String, f64)> = data
        .items()
        .iter()
        .filter_map(|unit| {
            let name = unit.get("name").as_str()?.to_owned();
            Some((name, unit.get("duration").as_f64()?))
        })
        .collect();
    units.sort_by(|a, b| b.1.total_cmp(&a.1));
    units
}

/// Run `cargo ARGS` in `root` with `env`; `perf` wraps it in `perf stat`.
pub fn build(root: &Path, args: &[String], env: &[(String, String)], perf: bool) -> Result<Sample> {
    let counts = std::env::temp_dir().join(format!("compile-bench-{}.csv", std::process::id()));
    let mut command;
    if perf {
        command = Command::new("perf");
        command
            .args(["stat", "-x,", "-e", "instructions:u", "-o"])
            .arg(&counts)
            .args(["--", "cargo"]);
    } else {
        command = Command::new("cargo");
    }
    command
        .args(args)
        .current_dir(root)
        .envs(env.iter().cloned());
    if !perf {
        command.arg("--timings");
    }
    let start = Instant::now();
    let output = command.output().map_err(|error| format!("{error}"))?;
    let wall = start.elapsed().as_secs_f64();
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let tail: Vec<&str> = stderr.lines().rev().take(15).collect();
        return Err(format!(
            "cargo {} failed in {}:\n{}",
            args.join(" "),
            root.display(),
            tail.into_iter().rev().collect::<Vec<_>>().join("\n")
        ));
    }
    let mut sample = Sample {
        wall,
        ..Sample::default()
    };
    if perf {
        sample.instructions = fs::read_to_string(&counts)
            .ok()
            .and_then(|text| parse_perf(&text));
        let _ = fs::remove_file(&counts);
        if sample.instructions.is_none() {
            return Err("perf stat printed no instruction count".into());
        }
    } else {
        let target = env.iter().find(|(name, _)| name == "CARGO_TARGET_DIR");
        let report = target.map(|(_, dir)| Path::new(dir).join("cargo-timings/cargo-timing.html"));
        sample.units = report
            .and_then(|path| fs::read_to_string(path).ok())
            .map(|html| parse_timings(&html))
            .unwrap_or_default();
    }
    Ok(sample)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perf_csv_gives_the_instruction_count() {
        let text = "# started on Tue\n\n123456789,,instructions:u,5000,100.00,,\n";
        assert_eq!(parse_perf(text), Some(123_456_789));
        assert_eq!(parse_perf("<not supported>,,instructions:u,0,0,,\n"), None);
        assert_eq!(parse_perf(""), None);
    }

    #[test]
    fn timing_report_units_sort_slowest_first() {
        let html = "<script>\nconst UNIT_DATA = [{\"name\":\"a\",\"duration\":1.5},{\"name\":\"b\",\"duration\":4.0}];\nconst X = 1;";
        assert_eq!(
            parse_timings(html),
            vec![("b".to_owned(), 4.0), ("a".to_owned(), 1.5)]
        );
        assert!(parse_timings("nothing").is_empty());
    }
}
