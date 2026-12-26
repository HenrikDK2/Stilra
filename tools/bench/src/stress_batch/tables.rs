//! The effect tables of `batch.md`: per metric and per switch, with the minimum detectable effect.

use super::batch::Batch;
use super::cells::{Cell, Grid, judged, judged_process};
use super::metrics::{Metric, PRIMARY};
use super::tier::{Tier, overall};
use std::collections::HashMap;

pub(super) fn pct(x: f64) -> String {
    format!("{:+.1}%", 100.0 * x)
}

pub(super) fn unused(batch: &Batch, name: &str) -> bool {
    batch.counters && batch.hits.get(name).is_none_or(|h| h.0 == 0.0)
}

pub(super) fn table(
    batch: &Batch,
    label: &str,
    cells: &[Option<Cell>],
    tiers: &[Option<Tier>],
) -> Vec<String> {
    let mut md = vec![
        format!("## {label}"),
        "| switch | effect | SE | effect % | 95% CI | MDE (2 SE) | pairs | paired p | tier |"
            .into(),
        "|---|---:|---:|---:|---|---:|---:|---:|---|".into(),
    ];
    for (i, name) in batch.names.iter().enumerate() {
        let (Some(c), Some(t)) = (&cells[i], tiers[i]) else {
            md.push(format!("| {name} | - | - | - | - | - | - | - | no data |"));
            continue;
        };
        let (lo, hi) = c.est.ci95();
        let word = if unused(batch, name) {
            "not exercised"
        } else {
            t.word()
        };
        let p = c.paired_p.map_or("-".into(), |p| format!("{p:.2}"));
        let amount = |value| {
            c.relative(value)
                .map_or_else(|| format!("{value:+.3}"), pct)
        };
        let relative = c.rel().map_or_else(|| "-".into(), pct);
        let mde = c.mde().map_or_else(
            || format!("±{:.3}", c.est.mde()),
            |mde| format!("±{:.1}%", 100.0 * mde),
        );
        md.push(format!(
            "| {name} | {:+.3} | ±{:.3} | {relative} | {} to {} | {mde} | {} | {p} | {word} |",
            c.delta(),
            c.se(),
            amount(lo),
            amount(hi),
            c.pairs,
        ));
    }
    md.push(String::new());
    md
}

/// One row per switch: judged process, its primary effect with CI, and the overall tier.
pub(super) fn summary(
    batch: &Batch,
    list: &[Metric],
    grid: &Grid,
    tiers: &[Vec<Option<Tier>>],
) -> Vec<String> {
    let mut md = vec![
        "## Switch summary".into(),
        "| switch | judged on | effect % (95% CI) | MDE (2 SE) | paired blocks | tier |".into(),
        "|---|---|---|---:|---:|---|".into(),
    ];
    let mut first_primary: HashMap<&str, usize> = HashMap::new();
    for (m, (p, k, _)) in list.iter().enumerate() {
        if PRIMARY.iter().any(|x| x.2 == *k) {
            first_primary.entry(*p).or_insert(m);
        }
    }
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
        let main = first_primary
            .get(target)
            .copied()
            .or_else(|| (!list.is_empty()).then_some(0))
            .and_then(|m| grid[m][s].as_ref());
        let word = if unused(batch, name) {
            "not exercised"
        } else if main.is_none() {
            "no data"
        } else {
            overall(&judged_tiers, &all).word()
        };
        let (effect, mde, pairs) = main.map_or(("-".into(), "-".into(), 0), |c| {
            let (lo, hi) = c.est.ci95();
            (
                format!(
                    "{} ({} to {})",
                    c.rel().map_or_else(|| format!("{:+.3}", c.delta()), pct),
                    c.relative(lo).map_or_else(|| format!("{lo:+.3}"), pct),
                    c.relative(hi).map_or_else(|| format!("{hi:+.3}"), pct)
                ),
                c.mde().map_or_else(
                    || format!("±{:.3}", c.est.mde()),
                    |mde| format!("±{:.1}%", 100.0 * mde),
                ),
                c.pairs,
            )
        });
        md.push(format!(
            "| {name} | {target} | {effect} | {mde} | {pairs} | {word} |"
        ));
    }
    md.push(String::new());
    md
}
