//! The weighted per-switch verdict of `batch.md`: each metric's effect joins its score area
//! (`stilra-score` owns the table), areas average their metrics, and the areas weigh in by the
//! table. The per-metric tiers and the veto rules stay as they are.

use super::metrics::Metric;
use super::tier::Tier;
use std::collections::HashMap;
use stilra_score::{AREAS, Area, classify, weight};

/// Effects within this fraction of the off side count as neutral.
const NEUTRAL: f64 = 0.01;

/// One metric of one switch: its relative effect and tier.
#[derive(Clone, Copy)]
pub struct Reading {
    pub key: &'static str,
    pub rel: Option<f64>,
    pub tier: Tier,
}

/// The score area of a stress-batch metric key.
pub fn area_of(key: &str) -> Option<&'static Area> {
    classify(&format!("batch:{key}")).map(|(area, _)| area)
}

struct Verdict {
    net: Option<f64>,
    word: String,
    parts: Vec<String>,
}

#[derive(Default)]
struct AreaReadings {
    sum: f64,
    count: usize,
    regression: bool,
}

fn verdict(readings: &[Reading]) -> Verdict {
    let mut scores: HashMap<_, AreaReadings> = HashMap::new();
    for reading in readings {
        let Some((area, key)) = classify(&format!("batch:{}", reading.key)) else {
            continue;
        };

        let score = scores.entry(area.id).or_default();
        score.regression |= reading.tier == Tier::Regression;
        if let Some(rel) = reading.rel {
            let sign = if key.higher_is_better { -1.0 } else { 1.0 };
            score.sum += sign * rel;
            score.count += 1;
        }
    }

    let (mut sum, mut weights) = (0.0, 0.0);
    let (mut parts, mut vetoed) = (Vec::new(), Vec::new());
    for area in AREAS {
        let Some(score) = scores.get(area.id) else {
            continue;
        };
        if score.regression {
            vetoed.push(area.label);
        }
        if score.count == 0 {
            continue;
        }

        let mean = score.sum / score.count as f64;
        let w = f64::from(weight(area, None));
        sum += w * mean;
        weights += w;
        parts.push(format!(
            "{} ×{w} {:+.1}% ({})",
            area.label,
            100.0 * mean,
            score.count
        ));
    }
    if weights == 0.0 {
        return Verdict {
            net: None,
            word: if vetoed.is_empty() {
                "no data".into()
            } else {
                format!("metric regression in {}", vetoed.join(", "))
            },
            parts,
        };
    }
    let net = sum / weights;
    let mut word = match net {
        n if n <= -NEUTRAL => "weighted gain",
        n if n >= NEUTRAL => "weighted regression",
        _ => "weighted neutral",
    }
    .to_owned();
    if !vetoed.is_empty() {
        word.push_str("; metric regression in ");
        word.push_str(&vetoed.join(", "));
    }
    Verdict {
        net: Some(net),
        word,
        parts,
    }
}

/// The `## Weighted verdict` table. `readings[s]` are the metrics of switch `s`; `unused[s]` marks
/// a switch whose code never ran.
pub fn section(
    names: &[String],
    unused: &[bool],
    readings: &[Vec<Reading>],
    list: &[Metric],
) -> Vec<String> {
    let mut md = vec![
        "## Weighted verdict".to_owned(),
        "Each metric joins its score area; an area is the mean of its metrics' effects, and the areas weigh in by the table in `libs/support/score`. Negative is a gain.".to_owned(),
        "| switch | weighted effect | verdict | areas (effect, metrics) |".to_owned(),
        "|---|---:|---|---|".to_owned(),
    ];
    for (s, name) in names.iter().enumerate() {
        if unused.get(s).copied().unwrap_or(false) {
            md.push(format!("| {name} | - | not exercised | - |"));
            continue;
        }
        let v = verdict(readings.get(s).map_or(&[][..], Vec::as_slice));
        let net = v
            .net
            .map_or("-".to_owned(), |n| format!("{:+.1}%", 100.0 * n));
        let parts = if v.parts.is_empty() {
            "-".to_owned()
        } else {
            v.parts.join(", ")
        };
        md.push(format!("| {name} | {net} | {} | {parts} |", v.word));
    }
    let covered: std::collections::HashSet<_> = list
        .iter()
        .filter_map(|(_, key, _)| area_of(key).map(|x| x.id))
        .collect();
    let missing: Vec<&str> = AREAS
        .iter()
        .filter(|a| !covered.contains(&a.id))
        .map(|a| a.label)
        .collect();
    if !missing.is_empty() {
        md.push(String::new());
        md.push(format!(
            "Areas this batch has no metric for: {}.",
            missing.join(", ")
        ));
    }
    md.push(String::new());
    md
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(key: &'static str, rel: f64, tier: Tier) -> Reading {
        Reading {
            key,
            rel: Some(rel),
            tier,
        }
    }

    #[test]
    fn every_stress_batch_metric_has_a_score_area() {
        let mut keys = std::collections::BTreeSet::new();
        for primary in ["cpu-s", "instructions", "cpu-per-frame", "cpu-per-commit"] {
            keys.extend(
                super::super::metrics::metrics(primary)
                    .into_iter()
                    .map(|(_, key, _)| key),
            );
        }
        assert!(keys.len() > 30, "{keys:?}");
        let missing: Vec<&&str> = keys
            .iter()
            .filter(|key| area_of(key).is_none() && !stilra_score::is_info(&format!("batch:{key}")))
            .collect();
        assert!(
            missing.is_empty(),
            "stress-batch metrics with no score area: {missing:?}"
        );
    }

    #[test]
    fn areas_average_their_metrics_and_weigh_by_the_table() {
        // latency ×5 gains 10%, CPU ×2 (two metrics, +10% and +30%) regresses 20%.
        let readings = [
            reading("lag_p95_ms", -0.10, Tier::Gain),
            reading("cpu_s", 0.10, Tier::Neutral),
            reading("instructions_g", 0.30, Tier::Neutral),
        ];
        let v = verdict(&readings);
        let net = v.net.unwrap();
        assert!(
            (net - (5.0 * -0.10 + 2.0 * 0.20) / 7.0).abs() < 1e-12,
            "{net}"
        );
        assert_eq!(v.word, "weighted gain");
        assert_eq!(v.parts.len(), 2);
    }

    #[test]
    fn a_regressed_metric_is_named_beside_the_weighted_word() {
        let readings = [
            reading("lag_p95_ms", -0.20, Tier::Gain),
            reading("rss_steady_mib", 0.05, Tier::Regression),
        ];
        let v = verdict(&readings);
        assert!(
            v.word.starts_with("weighted gain; metric regression in "),
            "{}",
            v.word
        );
        assert_eq!(verdict(&[]).word, "no data");
    }

    #[test]
    fn an_absolute_regression_vetoes_without_a_relative_score() {
        let key = "rss_steady_mib";
        let result = verdict(&[Reading {
            key,
            rel: None,
            tier: Tier::Regression,
        }]);
        assert_eq!(result.net, None);
        assert_eq!(
            result.word,
            format!("metric regression in {}", area_of(key).unwrap().label)
        );
    }

    #[test]
    fn the_section_marks_unused_switches_and_missing_areas() {
        let names = vec!["a".to_owned(), "b".to_owned()];
        let readings = vec![vec![reading("cpu_s", 0.0, Tier::Neutral)], Vec::new()];
        let list: Vec<Metric> = vec![("wm", "cpu_s", "wm CPU s")];
        let md = section(&names, &[false, true], &readings, &list).join("\n");
        assert!(md.contains("| a | +0.0% | weighted neutral |"), "{md}");
        assert!(md.contains("| b | - | not exercised | - |"));
        assert!(md.contains("no metric for:"));
    }
}
