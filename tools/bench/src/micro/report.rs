//! Per-benchmark statistics and the side-by-side table.
//!
//! Each side keeps every sample (ns per iteration). The spread is half the interquartile range
//! relative to the median. A change counts only beyond the noise threshold: twice the larger
//! spread of the two sides, and never under 1%.

use super::metrics::{self, Metric};
use crate::common::Result;
use crate::common::json::Json;
use std::collections::BTreeMap;

/// Samples of one benchmark on one side.
#[derive(Default, Debug)]
pub struct Side {
    pub iters: u64,
    pub ns: Vec<f64>,
    /// `--counters` values per sample, by metric name.
    pub counters: BTreeMap<String, Vec<f64>>,
    /// Samples the scheduler interrupted.
    pub preempted: u64,
}

impl Side {
    pub fn extend(&mut self, other: Side) {
        self.iters = other.iters;
        self.ns.extend(other.ns);
        self.preempted += other.preempted;

        for (name, values) in other.counters {
            self.counters.entry(name).or_default().extend(values);
        }
    }
}

pub struct Row {
    pub name: String,
    pub base: f64,
    pub head: f64,
    /// Head relative to base, in percent; negative is faster.
    pub delta: f64,
    /// Larger relative spread of the two sides, in percent.
    pub spread: f64,
    pub threshold: f64,
    pub verdict: &'static str,
    /// Arm names of a pair or switch (`off`, `on`); the sides of plain benchmarks are base/head.
    pub arms: Option<[String; 2]>,
    /// Host load disturbed the measurement; see `note`.
    pub contended: bool,
    pub note: String,
    pub metrics: Vec<Metric>,
}

impl Row {
    /// The name, with the arm names of a pair or switch.
    fn label(&self) -> String {
        match &self.arms {
            Some([first, second]) => format!("{} [{first}→{second}]", self.name),
            None => self.name.clone(),
        }
    }

    fn verdict_text(&self) -> String {
        if self.contended {
            format!("{} (contended)", self.verdict)
        } else {
            self.verdict.into()
        }
    }
}

/// Counters and scheduler interruptions of a bench line's member `{prefix}counters`.
fn parse_extras(json: &Json, prefix: &str) -> (BTreeMap<String, Vec<f64>>, u64) {
    let counters = json
        .get(&format!("{prefix}counters"))
        .fields()
        .iter()
        .map(|(name, values)| {
            let values = values.items().iter().filter_map(Json::as_f64).collect();
            (name.clone(), values)
        })
        .collect();
    let preempted = json
        .get(&format!("{prefix}preempted"))
        .as_f64()
        .unwrap_or(0.0) as u64;

    (counters, preempted)
}

/// One benchmark JSON row with both arms when the program measured a pair.
pub fn parse_line(line: &str) -> Result<(Side, Option<Side>)> {
    let json = Json::parse(line).map_err(|error| format!("bench output: {error}"))?;
    let iters = json
        .get("iters")
        .as_f64()
        .filter(|value| *value >= 1.0 && *value < u64::MAX as f64 && value.fract() == 0.0)
        .ok_or("bench output needs a positive integer iteration count")? as u64;
    let read_side = |key: &str, prefix: &str| -> Result<Side> {
        let ns = json
            .get(key)
            .items()
            .iter()
            .map(|value| {
                value
                    .as_f64()
                    .filter(|value| value.is_finite() && *value > 0.0)
                    .ok_or_else(|| format!("invalid {key} timing sample"))
            })
            .collect::<Result<Vec<_>>>()?;
        if ns.is_empty() {
            return Err(format!("bench output has no {key} samples"));
        }

        let (counters, preempted) = parse_extras(&json, prefix);
        Ok(Side {
            iters,
            ns,
            counters,
            preempted,
        })
    };
    let new = read_side("ns", "")?;
    let old = if json.fields().iter().any(|(key, _)| key == "old") {
        let old = read_side("old", "old_")?;
        if new.ns.len() != old.ns.len() {
            return Err("unmatched old and new timing samples".into());
        }
        Some(old)
    } else {
        None
    };
    Ok((new, old))
}

fn quantile(values: &[f64], fraction: f64) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_unstable_by(f64::total_cmp);
    let position = fraction * (sorted.len().saturating_sub(1)) as f64;
    let (low, high) = (position.floor() as usize, position.ceil() as usize);

    sorted[low] + (sorted[high] - sorted[low]) * (position - low as f64)
}

/// Median and relative half-IQR.
pub(crate) fn summary(values: &[f64]) -> (f64, f64) {
    let median = quantile(values, 0.5);
    let half_iqr = (quantile(values, 0.75) - quantile(values, 0.25)) / 2.0;

    (median, if median > 0.0 { half_iqr / median } else { 0.0 })
}

pub fn row(name: &str, [base, head]: &[Side; 2]) -> Row {
    let (base_median, base_spread) = summary(&base.ns);
    let (head_median, head_spread) = summary(&head.ns);
    let delta = (head_median / base_median - 1.0) * 100.0;
    let spread = base_spread.max(head_spread) * 100.0;
    let threshold = (2.0 * spread).max(1.0);
    let verdict = match delta {
        d if d <= -threshold => "faster",
        d if d >= threshold => "slower",
        _ => "no change",
    };

    Row {
        name: name.to_owned(),
        base: base_median,
        head: head_median,
        delta,
        spread,
        threshold,
        verdict,
        arms: None,
        contended: false,
        note: String::new(),
        metrics: Vec::new(),
    }
}

/// `850 ns`, `12.4 µs`, `3.21 ms`, `1.05 s`.
fn time(ns: f64) -> String {
    let (value, unit) = match ns {
        n if n >= 1e9 => (n / 1e9, "s"),
        n if n >= 1e6 => (n / 1e6, "ms"),
        n if n >= 1e3 => (n / 1e3, "µs"),
        n => (n, "ns"),
    };
    let digits = [(100.0, 0), (10.0, 1)]
        .iter()
        .find(|(floor, _)| value >= *floor)
        .map_or(2, |(_, digits)| *digits);

    format!("{value:.digits$} {unit}")
}

pub fn table(rows: &[Row]) -> String {
    let width = rows
        .iter()
        .map(|row| row.label().chars().count())
        .max()
        .unwrap_or(0)
        .max(9);
    let mut lines = vec![format!(
        "{:<width$}  {:>10}  {:>10}  {:>8}  {:>7}  verdict",
        "benchmark", "base", "head", "delta", "spread"
    )];

    for row in rows {
        lines.push(format!(
            "{:<width$}  {:>10}  {:>10}  {:>+7.1}%  {:>6}  {}",
            row.label(),
            time(row.base),
            time(row.head),
            row.delta,
            format!("±{:.1}%", row.spread),
            row.verdict_text(),
        ));
    }

    lines.push(
        "medians of ns per iteration; a change counts beyond 2x the larger spread (min 1%)".into(),
    );

    for row in rows.iter().filter(|row| !row.metrics.is_empty()) {
        lines.extend(metrics::lines(&row.label(), &row.metrics));
    }

    for row in rows.iter().filter(|row| row.contended) {
        lines.push(format!("contended: {}: {}", row.name, row.note));
    }

    lines.join("\n")
}

pub fn json(rows: &[Row]) -> String {
    let lines: Vec<String> = rows
        .iter()
        .map(|row| {
            Json::Obj(vec![
                ("name".into(), Json::Str(row.name.clone())),
                ("base_ns".into(), Json::Num(row.base)),
                ("head_ns".into(), Json::Num(row.head)),
                ("delta_percent".into(), Json::Num(row.delta)),
                ("spread_percent".into(), Json::Num(row.spread)),
                ("threshold_percent".into(), Json::Num(row.threshold)),
                ("verdict".into(), Json::Str(row.verdict.into())),
                ("contended".into(), Json::Bool(row.contended)),
                ("host".into(), Json::Str(row.note.clone())),
                ("counters".into(), metrics::json(&row.metrics)),
                (
                    "arms".into(),
                    Json::Arr(
                        row.arms
                            .iter()
                            .flatten()
                            .map(|arm| Json::Str(arm.clone()))
                            .collect(),
                    ),
                ),
            ])
            .write()
        })
        .collect();

    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timing_json_rejects_malformed_and_unpaired_samples() {
        for row in [
            r#"{"iters":3,"ns":[1,"missing"]}"#,
            r#"{"iters":0,"ns":[1]}"#,
            r#"{"iters":3,"ns":[1e999]}"#,
            r#"{"iters":3,"ns":[1,2],"old":[1]}"#,
            r#"{"iters":3,"ns":[1],"old":[]}"#,
        ] {
            assert!(parse_line(row).is_err(), "{row}");
        }

        let (new, old) = parse_line(r#"{"iters":3,"ns":[1],"old":[2]}"#).unwrap();
        assert_eq!(new.ns, [1.0]);
        assert_eq!(old.unwrap().ns, [2.0]);
    }

    fn side(ns: &[f64]) -> Side {
        Side {
            iters: 1,
            ns: ns.to_vec(),
            ..Side::default()
        }
    }

    #[test]
    fn verdicts_need_a_change_beyond_the_noise() {
        let base = side(&[100.0, 101.0, 99.0, 100.0, 100.5]);
        assert_eq!(
            row("a", &[side(&base.ns), side(&[80.0, 81.0, 79.0, 80.0])]).verdict,
            "faster"
        );
        assert_eq!(
            row("a", &[side(&base.ns), side(&[120.0, 121.0, 119.0])]).verdict,
            "slower"
        );
        assert_eq!(
            row("a", &[side(&base.ns), side(&[100.4, 100.6, 99.9])]).verdict,
            "no change"
        );
        let noisy = side(&[60.0, 100.0, 140.0, 100.0, 80.0, 120.0]);
        assert_eq!(
            row("a", &[noisy, side(&[90.0, 91.0, 89.0])]).verdict,
            "no change"
        );
    }

    #[test]
    fn bench_lines_parse_and_tables_align() {
        let parsed = parse_line(r#"{"name":"x","iters":7,"ns":[1.5,2.5]}"#).unwrap();
        assert_eq!((parsed.0.iters, parsed.0.ns.len()), (7, 2));
        assert!(parsed.1.is_none());
        assert!(parse_line(r#"{"name":"x","iters":7,"ns":[]}"#).is_err());
        let text = table(&[row("parse", &[side(&[1500.0]), side(&[1200.0])])]);
        assert!(text.contains("1.50 µs") && text.contains("-20.0%") && text.contains("faster"));
    }
}
