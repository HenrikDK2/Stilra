//! Compile-bench results: per-scenario medians for base and head, and the per-change table of
//! `--prefixes`.

use super::measure::Sample;
use std::fmt::Write;

pub struct Row {
    pub scenario: String,
    pub base: Vec<Sample>,
    pub head: Vec<Sample>,
}

/// One commit of a `--prefixes` run, built on top of the previous one.
pub struct Step {
    pub commit: String,
    pub subject: String,
    pub sample: Sample,
}

pub fn median(values: &mut [f64]) -> f64 {
    values.sort_unstable_by(f64::total_cmp);
    match values.len() {
        0 => f64::NAN,
        n if n % 2 == 1 => values[n / 2],
        n => (values[n / 2 - 1] + values[n / 2]) / 2.0,
    }
}

fn giga(samples: &[Sample]) -> Option<f64> {
    let mut values: Vec<f64> = samples
        .iter()
        .map(|s| s.instructions.map(|i| i as f64 / 1e9))
        .collect::<Option<_>>()?;
    Some(median(&mut values))
}

fn seconds(samples: &[Sample]) -> f64 {
    median(&mut samples.iter().map(|s| s.wall).collect::<Vec<_>>())
}

fn percent(base: f64, head: f64) -> String {
    format!("{:+.1}%", (head / base - 1.0) * 100.0)
}

/// Spread of the primary metric across runs as `(max-min)/median`, in percent.
fn noise(samples: &[Sample]) -> f64 {
    let values: Vec<f64> = samples
        .iter()
        .map(|s| s.instructions.map_or(s.wall, |i| i as f64))
        .collect();
    let (low, high) = values
        .iter()
        .fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
    100.0 * (high - low) / median(&mut values.clone())
}

/// Median seconds of the slowest units across runs, for the no-perf fallback.
fn slowest(samples: &[Sample]) -> Vec<(String, f64)> {
    let mut names: Vec<&String> = samples
        .iter()
        .flat_map(|s| s.units.iter().map(|u| &u.0))
        .collect();
    names.sort_unstable();
    names.dedup();
    let mut rows: Vec<(String, f64)> = names
        .into_iter()
        .map(|name| {
            let mut times: Vec<f64> = samples
                .iter()
                .map(|s| s.units.iter().filter(|u| &u.0 == name).map(|u| u.1).sum())
                .collect();
            (name.clone(), median(&mut times))
        })
        .collect();
    rows.sort_by(|a, b| b.1.total_cmp(&a.1));
    rows.truncate(5);
    rows
}

pub fn compare(rows: &[Row], perf: bool, context: &str) -> String {
    let mut out = format!("# Compile bench\n\n{context}\n\n");
    if perf {
        out += "Primary metric: user instructions of the cargo process tree (perf stat), billions; wall seconds secondary.\n\n";
        out += "| scenario | base Ginstr | head Ginstr | Δ instr | base s | head s | Δ wall | noise % (base/head) |\n|---|---:|---:|---:|---:|---:|---:|---:|\n";
    } else {
        out += "perf is unavailable: wall time is primary and is disturbed by other load; per-unit timings below.\n\n";
        out += "| scenario | base s | head s | Δ wall | noise % (base/head) |\n|---|---:|---:|---:|---:|\n";
    }
    for row in rows {
        let (bw, hw) = (seconds(&row.base), seconds(&row.head));
        let spread = format!("{:.1}/{:.1}", noise(&row.base), noise(&row.head));
        match (perf.then(|| giga(&row.base)).flatten(), giga(&row.head)) {
            (Some(b), Some(h)) => {
                let _ = writeln!(
                    out,
                    "| {} | {b:.2} | {h:.2} | {} | {bw:.1} | {hw:.1} | {} | {spread} |",
                    row.scenario,
                    percent(b, h),
                    percent(bw, hw)
                );
            }
            _ => {
                let _ = writeln!(
                    out,
                    "| {} | {bw:.1} | {hw:.1} | {} | {spread} |",
                    row.scenario,
                    percent(bw, hw)
                );
            }
        }
    }
    if !perf {
        for row in rows {
            let _ = writeln!(
                out,
                "\n{}: slowest units, median s (base | head)",
                row.scenario
            );
            for (side, samples) in [("base", &row.base), ("head", &row.head)] {
                let list: Vec<String> = slowest(samples)
                    .iter()
                    .map(|(n, t)| format!("{n} {t:.1}"))
                    .collect();
                let _ = writeln!(out, "- {side}: {}", list.join(", "));
            }
        }
    }
    out
}

pub fn prefixes(steps: &[Step], perf: bool) -> String {
    let mut out = String::from(
        "\n## Per-change cost (each commit built on the previous one in the warm head lane)\n\n",
    );
    out += "| commit | Ginstr | wall s | subject |\n|---|---:|---:|---|\n";
    for step in steps {
        let instructions = step
            .sample
            .instructions
            .filter(|_| perf)
            .map_or("-".to_owned(), |i| format!("{:.2}", i as f64 / 1e9));
        let _ = writeln!(
            out,
            "| {} | {instructions} | {:.1} | {} |",
            step.commit,
            step.sample.wall,
            step.subject.replace('|', "\\|")
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(instructions: u64, wall: f64) -> Sample {
        Sample {
            instructions: Some(instructions),
            wall,
            units: Vec::new(),
        }
    }

    #[test]
    fn medians_and_deltas() {
        assert_eq!(median(&mut [3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&mut [1.0, 2.0, 3.0, 4.0]), 2.5);
        let rows = [Row {
            scenario: "touch wm".into(),
            base: vec![sample(10_000_000_000, 5.0), sample(10_200_000_000, 5.5)],
            head: vec![sample(9_000_000_000, 4.0), sample(9_200_000_000, 4.5)],
        }];
        let text = compare(&rows, true, "base a, head b");
        assert!(
            text.contains("| touch wm | 10.10 | 9.10 | -9.9% |"),
            "{text}"
        );
    }
}
