//! One capture directory as per-process, per-phase metrics.

use super::table;
pub use super::table::Rows;
use crate::common::{Result, json::Json};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

/// Whole-run work counters of `report.json` (`work_costs`), where lower means less work.
const WORK: &[(&str, &str)] = &[
    ("scene", "scene_px"),
    ("scale damage", "scale_damage_px"),
    ("visibility", "visibility_px"),
    ("SHM", "shm_rows"),
];

fn read(path: &Path) -> Result<String> {
    fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

/// Composed frames and applied commits inside each phase window, from `frames.jsonl`.
fn frame_counts(dir: &Path, windows: &[(String, f64, f64)]) -> Result<Vec<(f64, f64)>> {
    let mut counts = vec![(0.0, 0.0); windows.len()];
    let mut seen = HashSet::new();
    for line in read(&dir.join("frames.jsonl"))?.lines() {
        let frame = Json::parse(line)?;
        let at = |ns: f64| {
            windows
                .iter()
                .position(|(_, start, end)| ns >= *start && ns < *end)
        };
        if let (Some(ns), Some(_)) = (
            frame.get("frame_ns").as_f64(),
            frame.get("duration_ns").as_f64(),
        ) && let Some(i) = at(ns)
        {
            counts[i].0 += 1.0;
        }
        for surface in frame.get("surfaces").items() {
            let (Some(id), Some(sequence), Some(ns)) = (
                surface.get("surface_id").as_f64(),
                surface.get("commit_sequence").as_f64(),
                surface.get("commit_applied_ns").as_f64(),
            ) else {
                continue;
            };
            if let Some(i) = at(ns)
                && seen.insert((id as u64, sequence as u64))
            {
                counts[i].1 += 1.0;
            }
        }
    }
    Ok(counts)
}

fn max_of(left: Option<f64>, right: Option<f64>) -> Option<f64> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.max(right)),
        (left, right) => left.or(right),
    }
}

fn per(rows: &mut Rows, process: &str, phase: &str, metric: &'static str, cpu: f64, count: f64) {
    if count > 0.0
        && let Some(entry) = rows.get_mut(&(process.to_owned(), phase.to_owned()))
    {
        entry.insert(metric, cpu * 1000.0 / count);
    }
}

/// Load `dir` (holds `stress.phases.json`); adds `all` rows with whole-run totals.
pub fn capture(dir: &Path) -> Result<Rows> {
    let phases = Json::parse(&read(&dir.join("stress.phases.json"))?)?;
    let windows: Vec<(String, f64, f64)> = phases
        .get("phases")
        .items()
        .iter()
        .filter_map(|p| {
            Some((
                p.get("name").as_str()?.to_owned(),
                p.get("start_ns").as_f64()?,
                p.get("end_ns").as_f64()?,
            ))
        })
        .collect();
    let mut rows = table::parse(&read(&dir.join("stress.md"))?);
    let counts = frame_counts(dir, &windows)?;
    let processes: Vec<String> = rows.keys().map(|(p, _)| p.clone()).collect();
    let (mut frames_all, mut commits_all) = (0.0, 0.0);
    for ((phase, ..), (frames, commits)) in windows.iter().zip(&counts) {
        frames_all += frames;
        commits_all += commits;
        for process in &processes {
            let cpu = rows
                .get(&(process.clone(), phase.clone()))
                .and_then(|m| m.get("cpu_s").copied());
            if let Some(cpu) = cpu {
                per(&mut rows, process, phase, "cpu_ms_per_frame", cpu, *frames);
                per(
                    &mut rows,
                    process,
                    phase,
                    "cpu_ms_per_commit",
                    cpu,
                    *commits,
                );
            }
        }
    }
    for process in &processes {
        let mut total = [0.0; 3];
        let mut wakeups = 0.0;
        let (mut worst_lag, mut worst_pss) = (None::<f64>, None::<f64>);
        for (phase, ..) in &windows {
            let Some(m) = rows.get(&(process.clone(), phase.clone())) else {
                continue;
            };
            total[0] += m.get("cpu_s").unwrap_or(&0.0);
            let wall = rows
                .get(&("wm".to_owned(), phase.clone()))
                .and_then(|w| w.get("wall_s").copied())
                .unwrap_or(0.0);
            total[1] += wall;
            wakeups += m.get("wakeups_s").unwrap_or(&0.0) * wall;
            worst_lag = max_of(worst_lag, m.get("lag_p95_ms").copied());
            worst_pss = max_of(worst_pss, m.get("pss_mib").copied());
        }
        let mut all = std::collections::BTreeMap::from([("cpu_s", total[0])]);
        if let Some(v) = worst_lag {
            all.insert("lag_p95_ms", v);
        }
        if let Some(v) = worst_pss {
            all.insert("pss_mib", v);
        }
        if total[1] > 0.0 && wakeups > 0.0 {
            all.insert("wakeups_s", wakeups / total[1]);
        }
        rows.insert((process.clone(), "all".into()), all);
        per(
            &mut rows,
            process,
            "all",
            "cpu_ms_per_frame",
            total[0],
            frames_all,
        );
        per(
            &mut rows,
            process,
            "all",
            "cpu_ms_per_commit",
            total[0],
            commits_all,
        );
    }
    instructions(dir, &mut rows);
    super::input_trace::add(&mut rows, dir);
    work(dir, &mut rows)?;
    Ok(rows)
}

/// Whole-run user instructions in billions per process, when the run had perf.
fn instructions(dir: &Path, rows: &mut Rows) {
    let text = read(&dir.join(crate::stress::instructions::FILE)).unwrap_or_default();
    for (process, count) in crate::stress::instructions::parse(&text) {
        rows.entry((process, "all".into()))
            .or_default()
            .insert("instructions_g", count / 1e9);
    }
}

fn work(dir: &Path, rows: &mut Rows) -> Result<()> {
    let Ok(text) = read(&dir.join("report.json")) else {
        return Ok(());
    };
    let costs = Json::parse(&text)?;
    let wall: f64 = rows
        .iter()
        .filter(|((process, phase), _)| process == "wm" && phase != "all")
        .filter_map(|(_, m)| m.get("wall_s"))
        .sum();
    let rates = super::gpu_sim::rates(&costs, wall);
    let entry = rows.entry(("work".into(), "all".into())).or_default();
    entry.extend(rates);
    for (group, metric) in WORK {
        let total: f64 = costs
            .get("work_costs")
            .get(group)
            .items()
            .iter()
            .filter_map(|row| row.get("total").as_f64())
            .sum();
        entry.insert(metric, total);
    }
    Ok(())
}
