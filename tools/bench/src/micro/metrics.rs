//! The `--counters` metrics of a benchmark, compared per arm like the timings: allocations,
//! bytes, peak live bytes per call, voluntary context switches and syscalls per iteration.

use super::report::{Side, summary};
use crate::common::json::Json;

/// Report order and the smallest absolute change per iteration worth a verdict.
const METRICS: [(&str, f64); 6] = [
    ("allocs", 0.05),
    ("bytes", 1.0),
    ("peak", 1.0),
    ("vcsw", 0.005),
    ("syscalls", 0.05),
    // Simulated device-memory bytes (software driver on cloud hosts).
    ("vram_sim", 1.0),
];

/// Smallest change in a simulated GPU counter per iteration worth a verdict.
const GPU_FLOOR: f64 = 0.5;

pub struct Metric {
    pub name: &'static str,
    pub base: f64,
    pub head: f64,
    /// Head relative to base, in percent; a change from zero reads +100%.
    pub delta: f64,
    pub threshold: f64,
    pub verdict: &'static str,
}

/// Metrics both sides measured.
pub fn compare([base, head]: &[Side; 2]) -> Vec<Metric> {
    let simulated = crate::stress_compare::gpu_sim::METRICS
        .iter()
        .map(|(name, _)| (name, &GPU_FLOOR));

    METRICS
        .iter()
        .map(|(name, floor)| (name, floor))
        .chain(simulated)
        .filter_map(|(name, floor)| {
            let (base, head) = (base.counters.get(*name)?, head.counters.get(*name)?);
            let ((base, base_spread), (head, head_spread)) = (summary(base), summary(head));
            let delta = match (base, head) {
                (0.0, 0.0) => 0.0,
                (0.0, _) => 100.0,
                _ => (head / base - 1.0) * 100.0,
            };
            let threshold = (200.0 * base_spread.max(head_spread)).max(1.0);
            let verdict = match delta {
                _ if (head - base).abs() < *floor => "no change",
                d if d <= -threshold => "less",
                d if d >= threshold => "more",
                _ => "no change",
            };

            Some(Metric {
                name,
                base,
                head,
                delta,
                threshold,
                verdict,
            })
        })
        .collect()
}

/// One line per metric, `name  metric  base → head  delta  verdict`.
pub fn lines(name: &str, metrics: &[Metric]) -> Vec<String> {
    metrics
        .iter()
        .map(|metric| {
            format!(
                "{name}  {}  {} → {}  {:+.1}%  {}",
                metric.name,
                number(metric.base),
                number(metric.head),
                metric.delta,
                metric.verdict
            )
        })
        .collect()
}

fn number(value: f64) -> String {
    if value >= 100.0 || value.fract() == 0.0 {
        format!("{value:.0}")
    } else {
        format!("{value:.2}")
    }
}

pub fn json(metrics: &[Metric]) -> Json {
    Json::Arr(
        metrics
            .iter()
            .map(|metric| {
                Json::Obj(vec![
                    ("metric".into(), Json::Str(metric.name.into())),
                    ("base".into(), Json::Num(metric.base)),
                    ("head".into(), Json::Num(metric.head)),
                    ("delta_percent".into(), Json::Num(metric.delta)),
                    ("threshold_percent".into(), Json::Num(metric.threshold)),
                    ("verdict".into(), Json::Str(metric.verdict.into())),
                ])
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side(allocs: &[f64], vcsw: &[f64]) -> Side {
        let mut side = Side::default();
        side.counters.insert("allocs".into(), allocs.to_vec());
        side.counters.insert("vcsw".into(), vcsw.to_vec());
        side
    }

    #[test]
    fn counters_get_their_own_verdicts() {
        let base = side(&[10.0; 5], &[0.0; 5]);
        let head = side(&[6.0; 5], &[0.001; 5]);
        let metrics = compare(&[base, head]);
        assert_eq!(metrics.len(), 2, "only metrics both sides measured");
        assert_eq!((metrics[0].name, metrics[0].verdict), ("allocs", "less"));
        assert_eq!(metrics[0].delta, -40.0);
        // 0.001 switches per iteration is under the floor: no change, though it is from zero.
        assert_eq!((metrics[1].name, metrics[1].verdict), ("vcsw", "no change"));
        let more = compare(&[side(&[0.0; 5], &[0.0; 5]), side(&[3.0; 5], &[0.0; 5])]);
        assert_eq!((more[0].verdict, more[0].delta), ("more", 100.0));
        assert_eq!(more[1].verdict, "no change");
        assert!(lines("x", &metrics)[0].ends_with("10 → 6  -40.0%  less"));
    }
}
