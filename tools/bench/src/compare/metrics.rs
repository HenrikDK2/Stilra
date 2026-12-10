//! Pair two loaded runs, then gate regressions or sum a round's gain (port of bench_compare).

use super::load::{Key, Loaded};
use crate::common::Result;
use crate::stats::median;
use std::collections::BTreeMap;

/// One compared metric: row label, metric name, values of the "before" and "after" repeats.
pub struct Pair {
    pub label: String,
    pub metric: String,
    pub left: Vec<f64>,
    pub right: Vec<f64>,
}

/// Floors in ns per workload, KiB at its end, switches per workload and bytes.
fn floor(metric: &str) -> Result<f64> {
    Ok(match metric {
        "p50" | "p95" | "p99" | "max" => 1_000.0,
        "cpu_ns" | "gpu_ns" => 100_000.0,
        "rss_kib" | "pss_kib" => 64.0,
        "wakeups" | "missed" => 1.0,
        "binary_bytes" => 0.0,
        "cpu_ns_per_frame" | "cpu_ns_per_event" => 1_000.0,
        other => return Err(format!("unknown metric {other:?}")),
    })
}

/// Metrics summarized for each round. Binary size is reported but never counted.
fn category(metric: &str) -> Option<&'static str> {
    Some(match metric {
        "p99" => "latency",
        "cpu_ns" | "cpu_ns_per_frame" | "cpu_ns_per_event" => "CPU",
        "pss_kib" => "RAM",
        "gpu_ns" => "GPU",
        "wakeups" => "wakeups",
        _ => return None,
    })
}

type Rows<'a> = BTreeMap<&'a Key, &'a BTreeMap<usize, super::load::Metrics>>;

fn in_area<'a>(loaded: &'a Loaded, area: Option<&str>) -> Rows<'a> {
    loaded
        .rows
        .iter()
        .filter(|(key, _)| {
            area.is_none_or(|a| loaded.areas.get(*key).map(String::as_str) == Some(a))
        })
        .collect()
}

pub fn comparison(
    old: &Loaded,
    new: &Loaded,
    selectors: &[String],
    area: Option<&str>,
) -> Result<Vec<Pair>> {
    let (old_rows, new_rows) = (in_area(old, area), in_area(new, area));

    if let Some(area) = area
        && (old_rows.is_empty() || new_rows.is_empty())
    {
        return Err(format!("no rows for area {area}"));
    }

    for field in ["schema", "machine", "samples", "repeats", "expanded"] {
        if old.report.get(field) != new.report.get(field) {
            return Err(format!("runs differ in {field}"));
        }
    }

    let executable: Key = vec!["wm executable".into()];
    let differ = old_rows.keys().chain(new_rows.keys()).any(|key| {
        **key != executable && old_rows.contains_key(*key) != new_rows.contains_key(*key)
    });

    if selectors.is_empty() && differ {
        return Err("runs have different workload rows".into());
    }

    let labels: BTreeMap<String, &Key> = old_rows
        .keys()
        .filter(|key| new_rows.contains_key(**key))
        .map(|key| (key.join(" / "), *key))
        .collect();
    let mut unknown: Vec<&String> = selectors
        .iter()
        .filter(|s| !labels.contains_key(*s))
        .collect();

    if !unknown.is_empty() {
        unknown.sort();
        let names: Vec<&str> = unknown.iter().map(|s| s.as_str()).collect();

        return Err(format!("unknown rows: {}", names.join(", ")));
    }

    let mut wanted: Vec<&String> = if selectors.is_empty() {
        labels.keys().collect()
    } else {
        selectors.iter().collect()
    };
    wanted.sort();
    wanted.dedup();
    let mut pairs = Vec::new();

    for label in wanted {
        let key = labels[label];
        let old_runs: Vec<_> = old_rows[key].values().collect();
        let new_runs: Vec<_> = new_rows[key].values().collect();
        let screenshot =
            ["Local screenshot to file", "Portal screenshot to file"].contains(&key[0].as_str());
        let optional = screenshot
            || ["files", "panel", "swipe"].contains(&old.areas.get(key).map_or("", String::as_str));

        for (metric, _) in old_runs[0] {
            let pick = |runs: &[&Vec<(String, Option<f64>)>]| -> Result<Vec<Option<f64>>> {
                runs.iter()
                    .map(|run| {
                        run.iter()
                            .find(|(name, _)| name == metric)
                            .map(|(_, value)| *value)
                            .ok_or_else(|| format!("missing {metric:?}"))
                    })
                    .collect()
            };

            let (left, right) = (pick(&old_runs)?, pick(&new_runs)?);
            let values: Vec<Option<f64>> = left.iter().chain(&right).copied().collect();

            if values.iter().flatten().any(|v| !v.is_finite() || *v < 0.0) {
                return Err(format!("{label}: invalid {metric}"));
            }

            if values.iter().all(Option::is_some) {
                pairs.push(Pair {
                    label: label.clone(),
                    metric: metric.clone(),
                    left: left.into_iter().flatten().collect(),
                    right: right.into_iter().flatten().collect(),
                });
            } else if (metric == "pss_kib" || optional) && values.iter().all(Option::is_none) {
                continue;
            } else if metric != "gpu_ns" || left.iter().any(Option::is_some) {
                return Err(format!("{label}: incomplete {metric} coverage"));
            }
        }
    }

    Ok(pairs)
}

fn mad(samples: &[f64], center: f64) -> f64 {
    let deviations: Vec<f64> = samples.iter().map(|s| (s - center).abs()).collect();

    median(&deviations)
}

/// Python `repr` for whole numbers and plain floats.
fn number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e16 {
        format!("{value:.0}")
    } else {
        value.to_string()
    }
}

/// Python `format(value, "g")`: six significant digits, no trailing zeros.
fn general(value: f64) -> String {
    if value == 0.0 {
        return "0".into();
    }

    let exponent = value.abs().log10().floor() as i32;

    if !(-4..6).contains(&exponent) {
        let text = format!("{value:.5e}");
        let (mantissa, power) = text.split_once('e').unwrap_or((&text, "0"));
        let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
        let power: i32 = power.parse().unwrap_or(0);

        return format!(
            "{mantissa}e{}{:02}",
            if power < 0 { '-' } else { '+' },
            power.abs()
        );
    }

    let decimals = (5 - exponent).max(0) as usize;
    let text = format!("{value:.decimals$}");

    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text
    }
}

/// Print regressions beyond noise; the exit code is 1 when there are any.
pub fn gate(pairs: &[Pair]) -> Result<u8> {
    let mut regressions: Vec<(&str, Vec<String>)> = Vec::new();

    for pair in pairs.iter().filter(|p| p.metric != "binary_bytes") {
        let (before, after) = (median(&pair.left), median(&pair.right));
        let noise = 3.0 * mad(&pair.left, before).max(mad(&pair.right, after));
        let threshold = floor(&pair.metric)?.max(before * 0.05).max(noise);

        if after - before > threshold {
            let text = format!(
                "{} {} -> {} (limit +{})",
                pair.metric,
                number(before),
                number(after),
                general(threshold)
            );

            match regressions
                .iter_mut()
                .find(|(label, _)| *label == pair.label)
            {
                Some((_, changes)) => changes.push(text),
                None => regressions.push((&pair.label, vec![text])),
            }
        }
    }

    for (label, changes) in &regressions {
        println!("{label}: {}", changes.join(", "));
    }

    Ok(u8::from(!regressions.is_empty()))
}

pub fn round_report(pairs: &[Pair]) -> u8 {
    let mut gains: Vec<(&str, Vec<f64>)> = Vec::new();

    for pair in pairs {
        let (before, after) = (median(&pair.left), median(&pair.right));

        if before == 0.0 && after > 0.0 {
            println!(
                "{}: {} 0 -> {} (percent undefined)",
                pair.label,
                pair.metric,
                number(after)
            );
            continue;
        }

        let change = if before == 0.0 {
            0.0
        } else {
            100.0 * (after - before) / before
        };
        println!(
            "{}: {} {} -> {} ({change:+.2}%)",
            pair.label,
            pair.metric,
            number(before),
            number(after)
        );

        if let Some(name) = category(&pair.metric) {
            match gains.iter_mut().find(|(n, _)| *n == name) {
                Some((_, values)) => values.push(-change),
                None => gains.push((name, vec![-change])),
            }
        }
    }

    let total: f64 = gains
        .iter()
        .map(|(_, values)| values.iter().sum::<f64>() / values.len() as f64)
        .sum::<f64>()
        + 0.0;
    let names: Vec<&str> = gains.iter().map(|(name, _)| *name).collect();
    println!("Summed gain: {total:+.2}% across {}", names.join(", "));

    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(metric: &str, left: &[f64], right: &[f64]) -> Pair {
        Pair {
            label: "row".into(),
            metric: metric.into(),
            left: left.to_vec(),
            right: right.to_vec(),
        }
    }

    #[test]
    fn general_matches_python_g() {
        assert_eq!(general(100_000.0), "100000");
        assert_eq!(general(1_000_000.0), "1e+06");
        assert_eq!(general(1234.5), "1234.5");
        assert_eq!(general(0.00001234), "1.234e-05");
    }

    #[test]
    fn gate_flags_only_regressions_beyond_noise() {
        assert_eq!(gate(&[pair("p99", &[10_000.0; 3], &[10_400.0; 3])]), Ok(0));
        assert_eq!(gate(&[pair("p99", &[10_000.0; 3], &[20_000.0; 3])]), Ok(1));
        assert_eq!(gate(&[pair("binary_bytes", &[1.0], &[9e9])]), Ok(0));
    }
}
