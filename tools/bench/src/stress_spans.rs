//! bench-stress kept capture: copies it under `.target/stress` and ranks the compositor main
//! thread's costliest wall spans in its `wm.trace.json`, so a stall names its stage without
//! opening the report.

use crate::common::Result;
use crate::common::json::Json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Trace thread id of the compositor's event loop.
const MAIN_THREAD: f64 = 1.0;
/// GPU timestamp jobs share the main thread id but measure device time, not CPU.
const GPU_JOB: &str = "gpu-";
/// Spans that contain others; their time is already in the stage spans.
const ENCLOSING: [&str; 2] = ["event-handler", "compose"];

pub fn trace(capture: &Path) -> Result<Json> {
    let path = capture.join("wm.trace.json");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    Json::parse(&text)
}

/// Markdown rows of the `limit` main-thread wall spans with the most total time.
pub fn table(events: &[Json], limit: usize) -> Vec<String> {
    let mut spans: BTreeMap<&str, Vec<f64>> = BTreeMap::new();

    for event in events {
        let name = event.get("name").as_str().unwrap_or_default();

        if event.get("ph").as_str() != Some("X")
            || event.get("tid").as_f64() != Some(MAIN_THREAD)
            || ENCLOSING.contains(&name)
            || name.starts_with(GPU_JOB)
        {
            continue;
        }

        let ms = event.get("dur").as_f64().unwrap_or(0.0) / 1000.0;
        spans.entry(name).or_default().push(ms);
    }

    let mut ranked: Vec<(&str, f64, Vec<f64>)> = spans
        .into_iter()
        .map(|(name, mut durations)| {
            durations.sort_unstable_by(f64::total_cmp);
            (name, durations.iter().sum::<f64>(), durations)
        })
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut rows = vec![
        "| main-thread span | count | total ms | p99 ms | max ms |".to_owned(),
        "|---|---:|---:|---:|---:|".to_owned(),
    ];

    for (name, total, durations) in ranked.into_iter().take(limit) {
        let p99 = durations[(durations.len() - 1) * 99 / 100];
        rows.push(format!(
            "| {name} | {} | {:.1} | {p99:.1} | {:.1} |",
            durations.len(),
            total,
            durations.last().copied().unwrap_or(0.0)
        ));
    }

    rows
}

/// Copy the capture folder under `out`.
pub fn keep(folder: &Path, out: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let name = folder.file_name().ok_or("capture folder has no name")?;
    let kept = out.join(name);
    let status = Command::new("cp")
        .arg("-r")
        .arg(folder)
        .arg(&kept)
        .status()
        .map_err(|e| e.to_string())?;

    if !status.success() {
        return Err(format!("could not copy {}", folder.display()));
    }

    Ok(kept)
}

pub fn glance(kept: &Path) {
    let report = kept.join("report.md");
    let text = std::fs::read_to_string(&report).unwrap_or_default();
    let glance: Vec<&str> = text
        .lines()
        .skip_while(|line| !line.starts_with("## At a glance"))
        .skip(1)
        .take_while(|line| !line.starts_with("## "))
        .filter(|line| !line.is_empty())
        .collect();
    println!("profile: {}", report.display());

    for line in glance {
        println!("{line}");
    }
}
