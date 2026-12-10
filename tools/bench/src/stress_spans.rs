//! bench-stress kept capture: copies it under `.target/stress` and ranks the compositor main
//! thread's costliest CPU spans in its `wm.trace.json`, so a stall names its stage without
//! opening the report.

use crate::common::Result;
use crate::common::json::Json;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

/// Trace thread id of the compositor's event loop.
const MAIN_THREAD: f64 = 1.0;
/// GPU timestamp jobs share the main thread id but measure device time, not CPU.
const GPU_JOB: &str = "gpu-";
/// Spans that contain others; their time is already in the stage spans.
const ENCLOSING: [&str; 2] = ["event-handler", "compose"];

/// Markdown rows of the `limit` main-thread CPU spans with the most total time.
pub fn table(capture: &Path, limit: usize) -> Result<Vec<String>> {
    let path = capture.join("wm.trace.json");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let trace = Json::parse(&text)?;

    let events = match trace.get("traceEvents").items() {
        [] => trace.items(),
        events => events,
    };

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

    let mut ranked: Vec<(&str, Vec<f64>)> = spans.into_iter().collect();

    for (_, durations) in &mut ranked {
        durations.sort_by(f64::total_cmp);
    }

    let total = |durations: &[f64]| durations.iter().sum::<f64>();
    ranked.sort_by(|a, b| total(&b.1).total_cmp(&total(&a.1)));
    let mut rows = vec![
        "| main-thread span | count | total ms | p99 ms | max ms |".to_owned(),
        "|---|---:|---:|---:|---:|".to_owned(),
    ];

    for (name, durations) in ranked.into_iter().take(limit) {
        let p99 = durations[(durations.len() - 1) * 99 / 100];
        rows.push(format!(
            "| {name} | {} | {:.1} | {p99:.1} | {:.1} |",
            durations.len(),
            total(&durations),
            durations.last().copied().unwrap_or(0.0)
        ));
    }

    Ok(rows)
}

/// Copy the capture folder under `out`, print its span table and "At a glance" section.
pub fn keep(folder: &Path, out: &Path) -> Result<()> {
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

    match table(&kept, 10) {
        Ok(rows) => rows.iter().for_each(|row| println!("{row}")),
        Err(error) => println!("no span table: {error}"),
    }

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

    Ok(())
}
