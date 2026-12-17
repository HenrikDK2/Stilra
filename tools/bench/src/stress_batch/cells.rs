//! One switch on one metric: the pooled estimate, and the tier a switch earns on each metric.

use super::analyze::effect;
use super::batch::{Batch, blocks, observations};
use super::metrics::{Metric, PRIMARY};
use super::pair;
use super::stats::{Est, clip_outliers};
use super::tier::{Tier, classify_df};

/// One switch on one metric: log-ratio estimate, off-side mean, paired blocks and their p.
pub struct Cell {
    pub est: Est,
    pub off_mean: f64,
    pub pairs: usize,
    pub paired_p: Option<f64>,
}

impl Cell {
    pub fn rel(&self) -> f64 {
        self.est.value.exp() - 1.0
    }

    /// Minimum detectable effect (about 2 SE) as a fraction of the off side.
    pub fn mde(&self) -> f64 {
        self.est.mde().exp() - 1.0
    }
}

/// Screening estimate (outliers clipped, log scale) pooled with the paired estimate.
pub fn cell(batch: &Batch, (process, key, _): Metric, switch: usize) -> Option<Cell> {
    let raw = observations(batch, process, key);
    let ofat = batch.kind == "ofat";
    let off_mean = effect(&raw, switch, ofat).map(|e| e.off_mean);
    let mut logs: Vec<f64> = raw.iter().map(|o| o.value.ln()).collect();
    clip_outliers(&mut logs);
    let logged: Vec<_> = raw
        .iter()
        .zip(logs)
        .map(|(o, v)| super::analyze::Obs {
            on: o.on.clone(),
            center: o.center,
            value: v,
        })
        .collect();
    let screen = effect(&logged, switch, ofat).map(|e| e.est());
    let diffs = blocks(batch, process, key).diffs(switch);
    let paired = pair::estimate(&diffs);
    let est = match (screen, paired) {
        (Some(a), Some(b)) => Est::pool(a, b),
        (a, b) => a.or(b)?,
    };
    let off_mean = off_mean.or_else(|| {
        let off: Vec<f64> = batch
            .runs
            .iter()
            .filter(|r| !r.on.get(switch).copied().unwrap_or(false))
            .filter_map(|r| r.values.get(&(process, key)).copied())
            .collect();
        (!off.is_empty()).then(|| off.iter().sum::<f64>() / off.len() as f64)
    })?;
    Some(Cell {
        est,
        off_mean,
        pairs: diffs.len(),
        paired_p: paired.map(|p| p.p()),
    })
}

/// The process a switch touches: the panel for a site in the panel package, the compositor
/// when its hit counters (recorded in the compositor's profile) are non-zero, else the session.
pub fn judged_process(batch: &Batch, name: &str) -> &'static str {
    match batch.hits.get(name) {
        Some((_, file)) if file.starts_with("packages/stilra-panel") => "panel",
        Some((count, _)) if *count > 0.0 => "wm",
        _ => "wm+panel",
    }
}

/// Whether a primary or veto metric of `process` belongs to the judged set of a switch.
pub fn judged(metric_process: &str, key: &str, target: &str) -> bool {
    // Worst-phase values are single noisy samples: they can veto but never earn a gain.
    if matches!(key, "pss_mib" | "lag_p95_ms") {
        return false;
    }
    // Whole-session gauges guard every switch, whichever process it touches.
    if metric_process == "stilra" {
        return true;
    }
    let primary = PRIMARY.iter().any(|(_, _, k, _)| *k == key);
    match target {
        "wm" => matches!(metric_process, "wm" | "wm+panel"),
        "panel" => primary && matches!(metric_process, "panel" | "wm+panel"),
        _ => true,
    }
}

pub type Grid = Vec<Vec<Option<Cell>>>;

pub fn tiers(batch: &Batch, list: &[Metric], grid: &Grid) -> Vec<Vec<Option<Tier>>> {
    let mut out = vec![vec![None; batch.names.len()]; list.len()];
    for (s, name) in batch.names.iter().enumerate() {
        let target = judged_process(batch, name);
        let signs: Vec<f64> = list
            .iter()
            .enumerate()
            .filter(|(_, (p, k, _))| judged(p, k, target))
            .filter_map(|(m, _)| grid[m][s].as_ref().map(|c| c.est.value))
            .collect();
        for (m, _) in list.iter().enumerate() {
            let Some(c) = &grid[m][s] else { continue };
            let same = signs
                .iter()
                .all(|v| (*v <= 0.0) == (c.est.value <= 0.0) || *v == 0.0);
            let e = c.off_mean * c.rel();
            out[m][s] = Some(classify_df(
                e,
                c.off_mean * c.est.se,
                c.rel(),
                same,
                c.paired_p,
                c.est.df,
            ));
        }
    }
    out
}
