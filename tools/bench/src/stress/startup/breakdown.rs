//! Per-phase tables: wall and CPU time, share of the total, and base against head per phase.

use super::Samples;
use super::phase::{EXEC, GAP, MAPPED, Phase};
use super::sample::{Run, median_noise};
use crate::micro::report::{Side, row};

/// Phase names in launch order, as the runs saw them.
fn names(runs: &[Run]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();

    for phase in runs.iter().flat_map(|run| &run.phases) {
        if !names.contains(&phase.name) {
            names.push(phase.name.clone());
        }
    }

    names.sort_by_key(|name| name == GAP || name == MAPPED);
    names
}

fn values(runs: &[Run], name: &str, pick: fn(&Phase) -> Option<f64>) -> Vec<f64> {
    runs.iter()
        .flat_map(|run| {
            run.phases
                .iter()
                .filter(|phase| phase.name == name)
                .filter_map(pick)
        })
        .collect()
}

fn wall(phase: &Phase) -> Option<f64> {
    Some(phase.wall_ms)
}

fn cpu(phase: &Phase) -> Option<f64> {
    phase.cpu_ms
}

fn mega(phase: &Phase) -> Option<f64> {
    phase.mega
}

/// Only a full entry-to-commit interval can be compared across launches.
pub(super) fn covered(run: &Run) -> bool {
    run.phases.first().is_some_and(|phase| phase.name == EXEC)
        && run.phases.last().is_some_and(|phase| phase.name == MAPPED)
}

/// One block: every phase with median wall ms, noise, CPU ms and share of the median total.
fn block(kind: &str, runs: &[Run]) -> Vec<String> {
    let names = names(runs);

    if names.is_empty() {
        return Vec::new();
    }

    let total = median_noise(
        &runs
            .iter()
            .map(|run| run.phases.iter().filter_map(wall).sum())
            .collect::<Vec<_>>(),
    )
    .0;
    let mut lines = vec![format!(
        "  {kind}  {:<12} {:>9} {:>7} {:>9} {:>7} {:>9}",
        "phase", "wall ms", "noise", "cpu ms", "share", "Minstr"
    )];

    let complete = runs.iter().filter(|run| covered(run)).count();
    lines.push(format!(
        "  {kind}  startup mark coverage {complete}/{}",
        runs.len()
    ));

    for name in &names {
        let observed = values(runs, name, wall);
        if observed.len() != runs.len() {
            lines.push(format!(
                "        {name} incomplete ({}/{})",
                observed.len(),
                runs.len()
            ));
            continue;
        }

        let (median, noise) = median_noise(&observed);
        let share = if total > 0.0 {
            median / total * 100.0
        } else {
            0.0
        };

        let spent = values(runs, name, cpu);
        let spent = if spent.len() == runs.len() {
            format!("{:.1}", median_noise(&spent).0)
        } else {
            "-".into()
        };

        let counted = values(runs, name, mega);
        let instructions = if counted.len() != runs.len() {
            "-".to_owned()
        } else {
            format!("{:.1}", median_noise(&counted).0)
        };

        lines.push(format!("  {:<4}  {name:<12} {median:>9.1} {noise:>6.1}% {spent:>9} {share:>6.1}% {instructions:>9}", ""));
    }

    lines.push(format!("  {:<4}  {:<12} {total:>9.1}", "", "total"));
    lines
}

/// Per-phase wall ms of head against base, one row per phase seen by both.
fn compare(head: &[Run], base: &[Run], kind: &str) -> Vec<String> {
    let Some(first) = head.first() else {
        return Vec::new();
    };

    // An omitted intermediate mark changes the starting point of the next phase.
    let order = |run: &Run| {
        run.phases
            .iter()
            .map(|phase| phase.name.as_str())
            .eq(first.phases.iter().map(|phase| phase.name.as_str()))
    };
    if base.is_empty() || first.phases.is_empty() && base.iter().all(|run| run.phases.is_empty()) {
        return Vec::new();
    }

    if !head
        .iter()
        .chain(base)
        .all(|run| covered(run) && order(run))
    {
        return vec![format!(
            "  {kind} phase comparison unavailable (incomplete or different startup marks)"
        )];
    }

    let side = |runs: &[Run], name: &str| Side {
        iters: 0,
        ns: values(runs, name, wall),
        ..Side::default()
    };

    names(head)
        .iter()
        .filter(|name| !values(base, name, wall).is_empty())
        .map(|name| {
            let row = row(name, &[side(base, name), side(head, name)]);

            format!(
                "  {kind} {name:<12} {:.1} -> {:.1} ms ({:+.1}% {})",
                row.base, row.head, row.delta, row.verdict
            )
        })
        .collect()
}

pub(super) fn lines(labels: &[&str], app: &str, lanes: &[Samples]) -> Vec<String> {
    let mut out = Vec::new();

    for (label, lane) in labels.iter().zip(lanes) {
        let (cold, warm) = (block("cold", &lane.cold), block("warm", &lane.warm));

        if !cold.is_empty() || !warm.is_empty() {
            out.push(format!("{app} phases ({label})"));
            out.extend(cold);
            out.extend(warm);
        }
    }

    if let [head, base] = lanes {
        out.extend(compare(&head.warm, &base.warm, "warm"));
        out.extend(compare(&head.cold, &base.cold, "cold"));
    }

    out
}

#[cfg(test)]
pub(super) fn lines_for_test(runs: Vec<Run>) -> Vec<String> {
    lines(
        &["head"],
        "files",
        &[Samples {
            cold: Vec::new(),
            warm: runs,
        }],
    )
}
