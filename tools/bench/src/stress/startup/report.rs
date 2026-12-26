//! Tables and JSON of startup samples: medians, noise, and base against head.

use super::sample::{Run, median_noise};
use super::{Options, Samples};
use crate::micro::report::{Side, row};

fn column(runs: &[Run], pick: impl Fn(&Run) -> Option<f64>) -> Vec<f64> {
    runs.iter().filter_map(pick).collect()
}

fn instructions(run: &Run) -> Option<f64> {
    run.instructions.map(|count| count as f64 / 1e6)
}

/// Warm cost metric: million user instructions with perf, else CPU milliseconds.
fn cost(samples: &[(&str, Vec<Samples>)]) -> (&'static str, fn(&Run) -> Option<f64>) {
    let counted = samples
        .iter()
        .flat_map(|(_, lanes)| lanes)
        .any(|lane| lane.warm.iter().any(|run| run.instructions.is_some()));

    if counted {
        ("Minstr", instructions)
    } else {
        ("client CPU ms", |run| run.cpu_ms)
    }
}

fn side(values: &[f64]) -> Side {
    Side {
        iters: 0,
        ns: values.to_vec(),
        ..Side::default()
    }
}

/// `base -> head (+x.x% verdict)` for one metric of two lanes.
fn compare(name: &str, head: &[f64], base: &[f64]) -> String {
    if head.is_empty() || base.is_empty() || head.len() != base.len() {
        return "-".into();
    }

    let row = row(name, &[side(base), side(head)]);

    format!(
        "{:.1} -> {:.1} ({:+.1}% {})",
        row.base, row.head, row.delta, row.verdict
    )
}

pub(super) fn table(
    labels: &[&str],
    results: &[(&str, Vec<Samples>)],
    options: &Options,
) -> String {
    let (unit, pick) = cost(results);
    let mut lines = vec![format!(
        "{:<13} {:<5} {:>9} {:>9} {:>7} {:>11} {:>10}",
        "app", "lane", "cold ms", "warm ms", "noise", unit, "WM CPU ms"
    )];

    for (app, lanes) in results {
        for (label, lane) in labels.iter().zip(lanes) {
            let wall = column(&lane.warm, |run| Some(run.wall_ms));
            let (median, noise) = median_noise(&wall);
            let cold = column(&lane.cold, |run| Some(run.wall_ms));

            let cost = observed_median(&lane.warm, pick);
            let compositor = observed_median(&lane.warm, |run| run.wm_cpu_ms);
            lines.push(format!(
                "{app:<13} {label:<5} {:>9} {median:>9.1} {noise:>6.1}% {cost:>11} {compositor:>10}",
                if cold.is_empty() { "-".into() } else { format!("{:.1}", median_noise(&cold).0) },
            ));
        }

        if let [head, base] = lanes.as_slice() {
            let wall = |lane: &Samples| column(&lane.warm, |run| Some(run.wall_ms));
            let cold = |lane: &Samples| column(&lane.cold, |run| Some(run.wall_ms));

            lines.push(format!(
                "{:<13} warm ms {}",
                "",
                compare("warm", &wall(head), &wall(base))
            ));
            lines.push(format!(
                "{:<13} cold ms {}",
                "",
                compare("cold", &cold(head), &cold(base))
            ));
            lines.push(format!(
                "{:<13} {unit} {}",
                "",
                compare_cost(head, base, pick)
            ));
        }

        for (label, lane) in labels.iter().zip(lanes) {
            let mut rows: Vec<String> = Vec::new();

            for row in lane.warm.iter().flat_map(|run| &run.settle) {
                if !rows.contains(&row.name) {
                    rows.push(row.name.clone());
                }
            }

            if !rows.is_empty() {
                let medians: Vec<String> = rows
                    .iter()
                    .map(|name| {
                        let values = column(&lane.warm, |run| {
                            run.settle
                                .iter()
                                .find(|row| &row.name == name)
                                .map(|row| row.wall_ms)
                        });
                        format!("{name} {:.1}", median_noise(&values).0)
                    })
                    .collect();

                lines.push(format!(
                    "{app:<13} {label:<5} after the mapped event (excluded), ms: {}",
                    medians.join(", ")
                ));
            }
        }

        lines.extend(super::breakdown::lines(labels, app, lanes));
    }

    lines.push(format!(
        "median of {} warm runs ({} cold); noise is half the interquartile range; a change counts beyond twice the larger noise (min 1%)",
        options.runs, options.cold_runs
    ));
    lines.push(
        "cold: fresh session and XDG cache, page cache dropped where permitted; first mapped frame = the wm's applied-commit event (panel and wallpaper: the scene dump); panel and wallpaper = compositor start to their frame".into(),
    );
    lines.push("phases: time from the previous app-logged mark; commit→mapped = first buffer commit to the compositor applying it (event from the wm); unaccounted = last mark to it".into());

    lines.push("CPU is sampled when the bench observes the applied commit. WM CPU belongs to compositor-start runs. A dash means no complete set of observations.".into());

    lines.join("\n")
}

fn observed_median(runs: &[Run], pick: fn(&Run) -> Option<f64>) -> String {
    let values = column(runs, pick);
    if values.is_empty() || values.len() != runs.len() {
        "-".into()
    } else {
        format!("{:.1}", median_noise(&values).0)
    }
}

fn compare_cost(head: &Samples, base: &Samples, pick: fn(&Run) -> Option<f64>) -> String {
    let head_values = column(&head.warm, pick);
    let base_values = column(&base.warm, pick);
    if head_values.len() != head.warm.len() || base_values.len() != base.warm.len() {
        return "-".into();
    }
    compare("cost", &head_values, &base_values)
}

pub(super) fn json(labels: &[&str], results: &[(&str, Vec<Samples>)]) -> String {
    let list = |values: Vec<f64>| {
        values
            .iter()
            .map(|v| format!("{v:.3}"))
            .collect::<Vec<_>>()
            .join(",")
    };
    let optional = |runs: &[Run], pick: fn(&Run) -> Option<f64>| {
        runs.iter()
            .map(|run| pick(run).map_or_else(|| "null".into(), |value| format!("{value:.3}")))
            .collect::<Vec<_>>()
            .join(",")
    };
    let coverage = |runs: &[Run]| {
        runs.iter()
            .map(|run| {
                if run.phases.is_empty() {
                    "null"
                } else if super::breakdown::covered(run) {
                    "true"
                } else {
                    "false"
                }
            })
            .collect::<Vec<_>>()
            .join(",")
    };
    let mut rows = Vec::new();

    for (app, lanes) in results {
        for (label, lane) in labels.iter().zip(lanes) {
            rows.push(format!(
                concat!(
                    "{{\"app\":\"{}\",\"lane\":\"{}\",\"cold_ms\":[{}],\"warm_ms\":[{}],",
                    "\"cold_phase_coverage\":[{}],\"warm_phase_coverage\":[{}],",
                    "\"warm_cpu_ms\":[{}],\"warm_wm_cpu_ms\":[{}],\"warm_cpu_observation_delay_ms\":[{}],\"warm_minstr\":[{}]}}"
                ),
                app,
                label,
                list(column(&lane.cold, |run| Some(run.wall_ms))),
                list(column(&lane.warm, |run| Some(run.wall_ms))),
                coverage(&lane.cold),
                coverage(&lane.warm),
                optional(&lane.warm, |run| run.cpu_ms),
                optional(&lane.warm, |run| run.wm_cpu_ms),
                optional(&lane.warm, |run| run.cpu_observation_delay_ms),
                optional(&lane.warm, instructions),
            ));
        }
    }

    format!("[{}]", rows.join(",\n "))
}

#[cfg(test)]
pub(super) fn compare_for_test(head: &[f64], base: &[f64]) -> String {
    compare("t", head, base)
}
