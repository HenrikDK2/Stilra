//! Input lag per phase: the worst-phase and steady medians hide which phase a switch slows, so
//! this table gives each switch's effect on the wm lag p95 of every phase.

use super::analyze::{Obs, effect};
use super::batch::Batch;
use super::stats::t95;
use std::collections::BTreeSet;

/// One cell: the on-minus-off effect in ms with its SE, starred when the CI excludes zero.
fn cell(batch: &Batch, phase: &str, switch: usize) -> String {
    let obs: Vec<Obs<'_>> = batch
        .runs
        .iter()
        .filter(|r| r.pair.is_none())
        .filter_map(|r| {
            r.phase_lag.get(phase).map(|v| Obs {
                on: &r.on,
                one_factor: r.one_factor,
                center: r.center,
                value: *v,
            })
        })
        .collect();
    let Some(e) = effect(&obs, switch) else {
        return "-".into();
    };
    let star = if e.se > 0.0 && e.effect.abs() / e.se > t95(e.df) {
        "*"
    } else {
        ""
    };
    format!("{:+.1}±{:.1}{star}", e.effect, e.se)
}

/// The per-phase table, empty when no run recorded per-phase lag.
pub fn section(batch: &Batch) -> Vec<String> {
    let phases: BTreeSet<&str> = batch
        .runs
        .iter()
        .flat_map(|r| r.phase_lag.keys().map(String::as_str))
        .collect();
    if phases.is_empty() {
        return Vec::new();
    }
    let mut md = vec![
        "## Input lag by phase".into(),
        "Effect on the wm input lag p95 in ms (on minus off, negative is a gain) ± SE; `*` where the 95% CI excludes zero. Single phases are noisy samples: they explain a lag veto, they do not earn a gain.".into(),
        format!("| phase | {} |", batch.names.join(" | ")),
        format!("|---|{}", "---:|".repeat(batch.names.len())),
    ];
    for phase in phases {
        let cells: Vec<String> = (0..batch.names.len())
            .map(|s| cell(batch, phase, s))
            .collect();
        md.push(format!("| {phase} | {} |", cells.join(" | ")));
    }
    md.push(String::new());
    md
}
