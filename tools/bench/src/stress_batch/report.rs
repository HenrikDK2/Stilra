//! Reads a finished batch directory and writes `batch.md`: per-metric effects with 95% CIs,
//! paired ABBA evidence, and a tier per switch judged on the process it touches.

use super::alias::ambiguous;
use super::batch::{Batch, load, observations};
use super::cells::{Grid, Samples, judged_process, tiers};
use super::hits::Source;
use super::metrics::{Metric, metrics};
use super::pool::load_many;
use super::tables::{summary, table, unused};
use super::tier::Tier;
use super::weighted::Reading;
use crate::common::Result;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub use super::metrics::PRIMARY;

fn has_primary(batch: &Batch) -> bool {
    batch.runs.iter().any(|run| {
        ["wm+panel", "wm", "panel"].iter().any(|process| {
            run.values
                .get(&(*process, "instructions_g"))
                .is_some_and(|value| *value > 0.0)
        })
    })
}

/// Switch names whose main effect is confounded with an interaction above noise, per alias.
pub fn aliases(dir: &Path) -> Result<Vec<String>> {
    let batch = load(dir, None)?;
    let (process, key, _) = metrics(&batch.metric)[0];
    let found = ambiguous(&observations(&batch, process, key));
    Ok(found
        .iter()
        .map(|a| {
            let n = &batch.names;
            format!("{} with {}*{}", n[a.switch], n[a.first], n[a.second])
        })
        .collect())
}

/// Switches in reach of resolution (1 to 2 SE on their judged primary metric), with their z.
pub fn in_reach(dir: &Path, target_se: f64) -> Result<Vec<(usize, f64)>> {
    let batch = load(dir, None)?;
    let list = metrics(&batch.metric);
    let mut found = Vec::new();
    for (s, name) in batch.names.iter().enumerate() {
        let target = judged_process(&batch, name);
        let Some(metric) = list
            .iter()
            .find(|(p, k, _)| *p == target && PRIMARY.iter().any(|x| x.2 == *k))
            .or(list.first())
        else {
            continue;
        };
        if unused(&batch, name) {
            continue;
        }

        if let Some(c) = Samples::new(&batch, *metric).cell(s)
            && super::adaptive::in_reach(&c.est, target_se)
        {
            found.push((s, c.est.z()));
        }
    }
    Ok(found)
}

/// Why some runs gave no counters: no `profiler.json` at all, or one without `opt_switches`.
fn counter_notes(batch: &Batch) -> Vec<String> {
    let list = |source: Source| -> Vec<&str> {
        batch
            .uncounted
            .iter()
            .filter(|(_, s)| *s == source)
            .map(|(label, _)| label.as_str())
            .collect()
    };
    let show = |labels: &[&str]| {
        let head = labels
            .iter()
            .take(6)
            .copied()
            .collect::<Vec<_>>()
            .join(", ");
        match labels.len().saturating_sub(6) {
            0 => head,
            more => format!("{head} and {more} more"),
        }
    };
    let mut notes = Vec::new();
    let missing = list(Source::Missing);
    if !missing.is_empty() {
        notes.push(format!(
            "No profiler.json in {}: those captures cannot count switch hits (the run was cut short or the profiler did not write).",
            show(&missing)
        ));
    }
    let bare = list(Source::NoSwitches);
    if !bare.is_empty() {
        notes.push(format!(
            "profiler.json without opt_switches in {}: the stress build lacked `stilra-sys/test-switches`, so \"not exercised\" cannot be judged there.",
            show(&bare)
        ));
    }
    notes
}

/// The weighted verdict across all score areas, one reading per metric and switch.
fn weighted_section(
    batch: &Batch,
    list: &[Metric],
    grid: &Grid,
    tier_grid: &[Vec<Option<Tier>>],
) -> Vec<String> {
    let readings: Vec<Vec<Reading>> = (0..batch.names.len())
        .map(|s| {
            list.iter()
                .enumerate()
                .filter_map(|(m, (_, key, _))| {
                    let (cell, tier) = (grid[m][s].as_ref()?, tier_grid[m][s]?);
                    Some(Reading {
                        key,
                        rel: cell.rel(),
                        tier,
                    })
                })
                .collect()
        })
        .collect();
    let idle: Vec<bool> = batch.names.iter().map(|name| unused(batch, name)).collect();
    super::weighted::section(&batch.names, &idle, &readings, list)
}

/// Write `batch.md` (`batch-pooled.md` when several directories are pooled) into the first
/// directory and print it.
pub fn write(dirs: &[PathBuf], metric: Option<&str>) -> Result<()> {
    let dir = dirs.first().ok_or("no batch directory")?.as_path();
    let mut batch = load_many(dirs, metric)?;
    let mut note = None;
    if batch.metric == "instructions" && !has_primary(&batch) {
        note = Some(
            "perf instructions were unavailable for these runs; the report falls back to wm+panel CPU s.",
        );
        batch.metric = "cpu-s".into();
    }
    let list = metrics(&batch.metric);
    let grid: Grid = list
        .iter()
        .map(|m| {
            let samples = Samples::new(&batch, *m);
            (0..batch.names.len()).map(|s| samples.cell(s)).collect()
        })
        .collect();
    let tier_grid = tiers(&batch, &list, &grid);
    let paired = batch.runs.iter().filter(|r| r.pair.is_some()).count();
    let pooled = if dirs.len() > 1 {
        format!(", pooled from {} directories", dirs.len())
    } else {
        String::new()
    };
    let mut md = vec![
        format!(
            "# Switch batch: {} design, {} of {} runs finished{pooled}",
            batch.kind,
            batch.runs.len(),
            batch.planned
        ),
        format!(
            "Primary metric: {}; veto: input lag p95, PSS, RSS, idle wakeups, RSS growth, disk writes, gauge score. Switches: {}. Effects use log ratios after clipping outliers (negative is a gain). Gauges with zero or negative readings use absolute differences. Screening runs are pooled with complete paired ABBA blocks. `gain` / `regression`: beyond the 95% t bound (about 2 SE) and at least 1%. `likely gain` / `likely regression`: at least 1 SE and every judged metric moving the same way, or a paired p below 0.1. Any regression among the metrics vetoes. Each switch is judged on the process its hit counters are in. MDE is the minimum detectable effect, about 2 SE: `neutral` means no effect above the MDE was seen, not that there is none.",
            batch.metric,
            batch.names.join(", ")
        ),
        String::new(),
    ];
    md.extend(super::failures::section(
        dir,
        &batch.failed,
        batch.runs.len(),
    ));
    if let Some((target, max_runs, elapsed)) = batch.budget {
        md.push(format!(
            "Budget: {} screening + {paired} paired runs of at most {max_runs}; {:.0} s adaptive time; target SE {:.1}%.\n",
            batch.runs.len() - paired,
            elapsed,
            100.0 * target
        ));
    }
    md.extend(summary(&batch, &list, &grid, &tier_grid));
    md.extend(weighted_section(&batch, &list, &grid, &tier_grid));
    md.extend(super::hits::section(&batch.names, &batch.tallies));
    for (m, (_, _, label)) in list.iter().enumerate() {
        md.extend(table(&batch, label, &grid[m], &tier_grid[m]));
    }
    md.extend(super::phase_lag::section(&batch));
    md.extend(super::timing::section(&batch.times));
    md.extend(note.map(str::to_owned));
    if let Some(from) = batch.folded {
        md.push(format!(
            "Foldover: runs {} to {} mirror the screen, so main effects are free of two-factor aliases.",
            from + 1,
            batch.planned
        ));
    } else if batch.kind == "pb"
        && let Some((process, key, _)) = list.first().copied()
        && !ambiguous(&observations(&batch, process, key)).is_empty()
    {
        md.push("Aliased: a main effect is confounded with an interaction above noise; rerun with --auto-foldover.".into());
    }
    md.extend(counter_notes(&batch));
    let mut files: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (name, (_, file)) in &batch.hits {
        files.entry(file).or_default().push(name);
    }
    for (file, group) in files.iter().filter(|(_, g)| g.len() > 1) {
        md.push(format!(
            "{} share {file}: their effects can alias; rerun with --design foldover.",
            group.join(", ")
        ));
    }
    let out = dir.join(if dirs.len() > 1 {
        "batch-pooled.md"
    } else {
        "batch.md"
    });
    fs::write(out, md.join("\n") + "\n").map_err(|e| e.to_string())?;
    println!("{}", md.join("\n"));
    Ok(())
}
