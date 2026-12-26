//! One capture directory as per-process, per-phase metrics.

use super::table;
mod phases;
pub use super::table::Rows;
use crate::common::{Result, json::Json};
use crate::micro::report::summary;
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

fn optional_json(path: &Path) -> Result<Option<Json>> {
    match fs::read_to_string(path) {
        Ok(text) => Json::parse(&text)
            .map(Some)
            .map_err(|error| format!("{}: {error}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

struct Frames {
    /// Composed frames and applied commits inside each phase window.
    counts: Vec<(f64, f64)>,
    /// Compositor time of each composed frame.
    durations_ms: Vec<f64>,
}

fn frames(text: &str, windows: &[(String, f64, f64)]) -> Result<Frames> {
    let mut durations_ms = Vec::new();
    let mut counts = vec![(0.0, 0.0); windows.len()];
    let mut seen = HashSet::new();
    for line in text.lines() {
        let frame = Json::parse(line)?;
        let at = |ns: f64| {
            windows
                .iter()
                .position(|(_, start, end)| ns >= *start && ns < *end)
        };
        if let (Some(ns), Some(duration)) = (
            frame.get("frame_ns").as_f64(),
            frame.get("duration_ns").as_f64(),
        ) && let Some(i) = at(ns)
        {
            counts[i].0 += 1.0;
            durations_ms.push(duration / 1e6);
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
    Ok(Frames {
        counts,
        durations_ms,
    })
}

fn max_of(left: Option<f64>, right: Option<f64>) -> Option<f64> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.max(right)),
        (left, right) => left.or(right),
    }
}

/// The whole run's lag. A phase has 3 to 88 probes, so its p95 is close to its highest value and
/// the worst phase of a run says little; the middle phase and all probes together say more.
fn lag(rows: &mut Rows, windows: &[(String, f64, f64)]) {
    let (mut p95, mut probes, mut slow) = (Vec::new(), 0.0, 0.0);
    for (phase, ..) in windows {
        let Some(row) = rows.get(&("wm".to_owned(), phase.clone())) else {
            continue;
        };
        p95.extend(row.get("lag_p95_ms").copied());
        probes += row.get("lag_probes").copied().unwrap_or(0.0);
        slow += row.get("lag_slow").copied().unwrap_or(0.0);
    }
    let all = rows.entry(("wm".into(), "all".into())).or_default();
    if !p95.is_empty() {
        all.insert("lag_middle_ms", summary(&p95).0);
    }
    if probes > 0.0 {
        all.insert("lag_slow_pct", 100.0 * slow / probes);
    }
}

fn per(rows: &mut Rows, process: &str, phase: &str, metric: &'static str, cpu: f64, count: f64) {
    if count > 0.0
        && let Some(entry) = rows.get_mut(&(process.to_owned(), phase.to_owned()))
    {
        entry.insert(metric, cpu * 1000.0 / count);
    }
}

pub struct Capture {
    pub rows: Rows,
    pub phases: Json,
    pub report: Json,
    pub profiler: Option<Json>,
}

/// Load the metrics and the shared source documents once.
pub fn capture(dir: &Path) -> Result<Capture> {
    let phases = Json::parse(&read(&dir.join("stress.phases.json"))?)?;
    let mut rows = table::parse(&read(&dir.join("stress.md"))?);
    let windows = phases::windows(&phases, &mut rows)?;
    let frames = frames(&read(&dir.join("frames.jsonl"))?, &windows)?;
    aggregate(&mut rows, &windows, &frames.counts);
    lag(&mut rows, &windows);
    if !frames.durations_ms.is_empty() {
        rows.entry(("wm".into(), "all".into()))
            .or_default()
            .insert("compose_p50_ms", summary(&frames.durations_ms).0);
    }

    instructions(dir, &mut rows)?;
    let profiler = optional_json(&dir.join("profiler.json"))?;
    if let Some(profiler) = &profiler {
        super::input_trace::add(&mut rows, profiler);
    }

    let report = optional_json(&dir.join("report.json"))?.unwrap_or(Json::Null);
    work(&report, &mut rows);
    Ok(Capture {
        rows,
        phases,
        report,
        profiler,
    })
}

fn aggregate(rows: &mut Rows, windows: &[(String, f64, f64)], counts: &[(f64, f64)]) {
    let processes: HashSet<String> = rows.keys().map(|(p, _)| p.clone()).collect();
    let (mut frames_all, mut commits_all) = (0.0, 0.0);
    for ((phase, ..), (frames, commits)) in windows.iter().zip(counts) {
        frames_all += frames;
        commits_all += commits;
        for process in &processes {
            let cpu = rows
                .get(&(process.clone(), phase.clone()))
                .and_then(|m| m.get("cpu_s").copied());
            if let Some(cpu) = cpu {
                per(rows, process, phase, "cpu_ms_per_frame", cpu, *frames);
                per(rows, process, phase, "cpu_ms_per_commit", cpu, *commits);
            }
        }
    }
    for process in &processes {
        let mut cpu = (!windows.is_empty()).then_some(0.0);
        let mut wakeups = Some((0.0, 0.0));
        let (mut worst_lag, mut worst_pss) = (None, None);
        for (phase, ..) in windows {
            let row = rows.get(&(process.clone(), phase.clone()));
            let metric = |key| row.and_then(|m| m.get(key).copied());
            cpu = cpu.zip(metric("cpu_s")).map(|(sum, value)| sum + value);
            let wall = rows
                .get(&("wm".to_owned(), phase.clone()))
                .and_then(|wm| wm.get("wall_s").copied());
            wakeups = wakeups.zip(metric("wakeups_s")).zip(wall).map(
                |(((count, elapsed), rate), seconds)| (count + rate * seconds, elapsed + seconds),
            );
            worst_lag = max_of(worst_lag, metric("lag_p95_ms"));
            worst_pss = max_of(worst_pss, metric("pss_mib"));
        }
        let mut all = std::collections::BTreeMap::new();
        if let Some(v) = worst_lag {
            all.insert("lag_p95_ms", v);
        }
        if let Some(v) = worst_pss {
            all.insert("pss_mib", v);
        }
        if let Some((count, elapsed)) = wakeups
            && elapsed > 0.0
        {
            all.insert("wakeups_s", count / elapsed);
        }
        if let Some(value) = cpu {
            all.insert("cpu_s", value);
        }
        rows.insert((process.clone(), "all".into()), all);
        if let Some(value) = cpu {
            per(rows, process, "all", "cpu_ms_per_frame", value, frames_all);
            per(
                rows,
                process,
                "all",
                "cpu_ms_per_commit",
                value,
                commits_all,
            );
        }
    }
}

/// Whole-run user instructions in billions per process, when the run had perf.
fn instructions(dir: &Path, rows: &mut Rows) -> Result<()> {
    let name = crate::stress::instructions::FILE;
    let path = dir.join(name);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            // Old bench-stress wrote whole-run counters beside the capture.
            let Some(parent) = dir.parent() else {
                return Ok(());
            };

            let legacy = parent.join(name);
            match std::fs::read_to_string(&legacy) {
                Ok(text) if text.is_empty() => return Ok(()),
                Ok(text) => text,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                Err(error) => return Err(format!("{}: {error}", legacy.display())),
            }
        }
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };

    for (process, count) in crate::stress::instructions::parse(&text)? {
        rows.entry((process, "all".into()))
            .or_default()
            .insert("instructions_g", count as f64 / 1e9);
    }
    Ok(())
}

fn work(costs: &Json, rows: &mut Rows) {
    if *costs == Json::Null {
        return;
    }

    let wall: f64 = rows
        .iter()
        .filter(|((process, phase), _)| process == "wm" && phase != "all")
        .filter_map(|(_, m)| m.get("wall_s"))
        .sum();
    let rates = super::gpu_sim::rates(costs, wall);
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_cpu_and_wakeups_are_independent_of_measured_zero() {
        let windows = [("a".into(), 0., 1.), ("b".into(), 1., 2.)];
        let mut rows = table::parse(
            "| phase | wall s | wm CPU s |\n|---|---|---|\n|a|2|1|\n|b|1|1|\n| phase | process | CPU s | wakeups/s |\n|---|---|---|---|\n|a|panel|2|0|\n|b|panel|-|0|\n|a|bar|0|1|\n|b|bar|0|-|\n|a|single|2|3|\n",
        );
        aggregate(&mut rows, &windows, &[(10., 2.), (10., 2.)]);
        let all = |name: &str| &rows[&(name.to_owned(), "all".into())];
        assert!(!all("panel").contains_key("cpu_s"));
        assert!(!all("panel").contains_key("cpu_ms_per_frame"));
        assert_eq!(all("panel")["wakeups_s"], 0.);
        assert_eq!(all("bar")["cpu_ms_per_commit"], 0.);
        assert!(!all("bar").contains_key("wakeups_s"));
        assert!(all("single").is_empty());
        assert_eq!(all("wm")["cpu_ms_per_frame"], 100.);
    }
    #[test]
    fn the_whole_runs_lag_is_its_middle_phase_and_all_its_probes() {
        let windows: Vec<_> = ["a", "b", "idle", "c"].map(|n| (n.into(), 0., 1.)).into();
        let mut rows = table::parse(
            "| phase | wm CPU s | probes | p95 | max | > 50 ms |\n|---|---|---|---|---|---|\n|a|1|3|7.5|7.5|0|\n|b|1|17|300|300|6|\n|idle|1|0|-|-|0|\n|c|1|80|40|90|4|\n",
        );
        lag(&mut rows, &windows);
        let all = &rows[&("wm".to_owned(), "all".to_owned())];
        assert_eq!((all["lag_middle_ms"], all["lag_slow_pct"]), (40., 10.));

        let mut quiet = table::parse("| phase | wm CPU s |\n|---|---|\n|a|1|\n");
        lag(&mut quiet, &windows);
        assert!(quiet[&("wm".to_owned(), "all".to_owned())].is_empty());
    }
    #[test]
    fn composed_frames_inside_the_phases_give_counts_and_durations() {
        let line = |at: u32, ms: u32| {
            format!("{{\"frame_ns\":{at},\"duration_ns\":{ms}000000,\"surfaces\":[]}}\n")
        };
        let text = [line(1, 5), line(2, 6), line(9, 50)].concat()
            + "{\"frame_ns\":3,\"duration_ns\":null,\"surfaces\":[]}\n";
        let found = frames(&text, &[("a".into(), 0., 4.)]).unwrap();
        assert_eq!(found.counts, [(2., 0.)]);
        assert_eq!(found.durations_ms, [5., 6.]);
    }

    #[test]
    fn a_phase_visited_twice_counts_once_per_visit() {
        let mut rows = table::parse(
            "| phase | wall s | wm CPU s |\n|---|---|---|\n|idle|8|5|\n|act|1|1|\n|idle|2|0.5|\n",
        );
        let mut visits = table::Visits::default();
        let windows = ["idle", "act", "idle"].map(|name| (visits.name("", name), 0., 1.));
        aggregate(&mut rows, &windows, &[(1., 1.), (1., 1.), (1., 1.)]);
        assert_eq!(rows[&("wm".into(), "all".into())]["cpu_s"], 6.5);
        assert_eq!(rows[&("wm".into(), "idle".into())]["cpu_s"], 5.);
        assert_eq!(rows[&("wm".into(), "idle #2".into())]["cpu_s"], 0.5);
    }
}
