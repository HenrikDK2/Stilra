//! Reads a finished batch directory and writes `batch.md`: per-metric effects with 95% CIs,
//! paired ABBA evidence, and a tier per switch judged on the process it touches.

use super::alias::ambiguous;
use super::batch::{Batch, load, observations};
use super::cells::{Cell, Grid, cell, judged, judged_process, tiers};
use super::metrics::{Metric, metrics};
use super::tier::{Tier, overall};
use crate::common::Result;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub use super::metrics::PRIMARY;

fn pct(x: f64) -> String {
    format!("{:+.1}%", 100.0 * x)
}

fn unused(batch: &Batch, name: &str) -> bool {
    batch.counters && batch.hits.get(name).is_none_or(|h| h.0 == 0.0)
}

fn table(
    batch: &Batch,
    label: &str,
    cells: &[Option<Cell>],
    tiers: &[Option<Tier>],
) -> Vec<String> {
    let mut md = vec![
        format!("## {label}"),
        "| switch | effect | SE | effect % | 95% CI | pairs | paired p | tier |".into(),
        "|---|---:|---:|---:|---|---:|---:|---|".into(),
    ];
    for (i, name) in batch.names.iter().enumerate() {
        let (Some(c), Some(t)) = (&cells[i], tiers[i]) else {
            md.push(format!("| {name} | - | - | - | - | - | - | no data |"));
            continue;
        };
        let (lo, hi) = c.est.ci95();
        let word = if unused(batch, name) {
            "not exercised"
        } else {
            t.word()
        };
        let p = c.paired_p.map_or("-".into(), |p| format!("{p:.2}"));
        md.push(format!(
            "| {name} | {:+.3} | ±{:.3} | {} | {} to {} | {} | {p} | {word} |",
            c.off_mean * c.rel(),
            c.off_mean * c.est.se,
            pct(c.rel()),
            pct(lo.exp() - 1.0),
            pct(hi.exp() - 1.0),
            c.pairs,
        ));
    }
    md.push(String::new());
    md
}

/// One row per switch: judged process, its primary effect with CI, and the overall tier.
fn summary(
    batch: &Batch,
    list: &[Metric],
    grid: &Grid,
    tiers: &[Vec<Option<Tier>>],
) -> Vec<String> {
    let mut md = vec![
        "## Switch summary".into(),
        "| switch | judged on | effect % (95% CI) | paired blocks | tier |".into(),
        "|---|---|---|---:|---|".into(),
    ];
    for (s, name) in batch.names.iter().enumerate() {
        let target = judged_process(batch, name);
        let at = |keep: &dyn Fn(&Metric) -> bool| -> Vec<Tier> {
            (0..list.len())
                .filter(|m| keep(&list[*m]))
                .filter_map(|m| tiers[m][s])
                .collect()
        };
        let judged_tiers = at(&|(p, k, _)| judged(p, k, target));
        let all = at(&|_| true);
        let main = list
            .iter()
            .position(|(p, k, _)| *p == target && PRIMARY.iter().any(|x| x.2 == *k))
            .or_else(|| (!list.is_empty()).then_some(0))
            .and_then(|m| grid[m][s].as_ref());
        let word = if unused(batch, name) {
            "not exercised"
        } else if main.is_none() {
            "no data"
        } else {
            overall(&judged_tiers, &all).word()
        };
        let (effect, pairs) = main.map_or(("-".into(), 0), |c| {
            let (lo, hi) = c.est.ci95();
            (
                format!(
                    "{} ({} to {})",
                    pct(c.rel()),
                    pct(lo.exp() - 1.0),
                    pct(hi.exp() - 1.0)
                ),
                c.pairs,
            )
        });
        md.push(format!(
            "| {name} | {target} | {effect} | {pairs} | {word} |"
        ));
    }
    md.push(String::new());
    md
}

fn has_primary(batch: &Batch) -> bool {
    batch
        .runs
        .iter()
        .any(|r| r.values.contains_key(&("wm+panel", "instructions_g")))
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
        if let Some(c) = cell(&batch, *metric, s)
            && super::adaptive::in_reach(&c.est, target_se)
        {
            found.push((s, c.est.z()));
        }
    }
    Ok(found)
}

pub fn write(dir: &Path, metric: Option<&str>) -> Result<()> {
    let mut batch = load(dir, metric)?;
    let mut note = None;
    if batch.metric == "instructions" && !has_primary(&batch) {
        note = Some(
            "perf instructions were unavailable for these runs; the report falls back to wm+panel CPU s.",
        );
        batch = load(dir, Some("cpu-s"))?;
    }
    let list = metrics(&batch.metric);
    let grid: Grid = list
        .iter()
        .map(|m| {
            (0..batch.names.len())
                .map(|s| cell(&batch, *m, s))
                .collect()
        })
        .collect();
    let tier_grid = tiers(&batch, &list, &grid);
    let paired = batch.runs.iter().filter(|r| r.pair.is_some()).count();
    let mut md = vec![
        format!(
            "# Switch batch: {} design, {} of {} runs finished",
            batch.kind,
            batch.runs.len(),
            batch.planned
        ),
        format!(
            "Primary metric: {}; veto: input lag p95, PSS, RSS. Switches: {}. Effects are on the log scale after clipping outliers (shown as percent of the off side, negative is a gain); screening runs are pooled with paired ABBA blocks. `gain` / `regression`: beyond 2 SE and at least 1%. `likely gain` / `likely regression`: at least 1 SE and every judged metric moving the same way, or a paired p below 0.1. Any regression among the metrics vetoes. Each switch is judged on the process its hit counters are in.",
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
    for (m, (_, _, label)) in list.iter().enumerate() {
        md.extend(table(&batch, label, &grid[m], &tier_grid[m]));
    }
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
    if !batch.counters {
        md.push("No hit counters in profiler.json: the stress build lacked `stilra-sys/test-switches`, so \"not exercised\" cannot be judged.".into());
    }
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
    fs::write(dir.join("batch.md"), md.join("\n") + "\n").map_err(|e| e.to_string())?;
    println!("{}", md.join("\n"));
    Ok(())
}
