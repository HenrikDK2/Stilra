//! Tables and JSON of startup samples: medians, noise, and base against head.

use super::sample::{Run, hit_rate, median_noise};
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
        ("cpu ms", |run| Some(run.cpu_ms))
    }
}

fn icons(runs: &[Run]) -> String {
    let rates = column(runs, |run| run.icons.as_ref().and_then(hit_rate));
    let loads = column(runs, |run| {
        run.icons.map(|icons| icons.resolver_ms + icons.load_ms)
    });

    if rates.is_empty() {
        return "-".into();
    }

    format!(
        "{:.0}% / {:.1} ms",
        median_noise(&rates).0,
        median_noise(&loads).0
    )
}

fn side(values: &[f64]) -> Side {
    Side {
        iters: 0,
        ns: values.to_vec(),
    }
}

/// `base -> head (+x.x% verdict)` for one metric of two lanes.
fn compare(name: &str, head: &[f64], base: &[f64]) -> String {
    if head.is_empty() || base.is_empty() {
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
        "{:<13} {:<5} {:>9} {:>9} {:>7} {:>11} {:>15}",
        "app", "lane", "cold ms", "warm ms", "noise", unit, "icon hit/load"
    )];

    for (app, lanes) in results {
        for (label, lane) in labels.iter().zip(lanes) {
            let wall = column(&lane.warm, |run| Some(run.wall_ms));
            let (median, noise) = median_noise(&wall);
            let cold = column(&lane.cold, |run| Some(run.wall_ms));

            lines.push(format!(
                "{app:<13} {label:<5} {:>9.1} {median:>9.1} {:>6.1}% {:>11.1} {:>15}",
                median_noise(&cold).0,
                noise,
                median_noise(&column(&lane.warm, pick)).0,
                icons(&lane.warm),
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
                compare("cost", &column(&head.warm, pick), &column(&base.warm, pick))
            ));
        }

        lines.extend(super::breakdown::lines(labels, app, lanes));
    }

    lines.push(format!(
        "median of {} warm runs ({} cold); noise is half the interquartile range; a change counts beyond twice the larger noise (min 1%)",
        options.runs, options.cold_runs
    ));
    lines.push(
        "cold: fresh session and XDG cache, page cache dropped where permitted; first mapped frame via the headless scene dump; panel and wallpaper = compositor start to their frame".into(),
    );
    lines.push("phases: time from the previous app-logged mark; unaccounted = last mark to the mapped frame".into());

    if unit == "cpu ms" {
        lines.push(
            "no perf counters here: cost is CPU time (utime+stime) until the first frame".into(),
        );
    }

    lines.join("\n")
}

pub(super) fn json(labels: &[&str], results: &[(&str, Vec<Samples>)]) -> String {
    let list = |values: Vec<f64>| {
        values
            .iter()
            .map(|v| format!("{v:.3}"))
            .collect::<Vec<_>>()
            .join(",")
    };
    let mut rows = Vec::new();

    for (app, lanes) in results {
        for (label, lane) in labels.iter().zip(lanes) {
            rows.push(format!(
                "{{\"app\":\"{app}\",\"lane\":\"{label}\",\"cold_ms\":[{}],\"warm_ms\":[{}],\"warm_cpu_ms\":[{}],\"warm_minstr\":[{}],\"icon_hit_pct\":[{}]}}",
                list(column(&lane.cold, |run| Some(run.wall_ms))),
                list(column(&lane.warm, |run| Some(run.wall_ms))),
                list(column(&lane.warm, |run| Some(run.cpu_ms))),
                list(column(&lane.warm, instructions)),
                list(column(&lane.warm, |run| run.icons.as_ref().and_then(hit_rate))),
            ));
        }
    }

    format!("[{}]", rows.join(",\n "))
}

#[cfg(test)]
pub(super) fn compare_for_test(head: &[f64], base: &[f64]) -> String {
    compare("t", head, base)
}
