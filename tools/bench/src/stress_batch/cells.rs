//! One switch on one metric: the pooled estimate, and the tier a switch earns on each metric.

use super::analyze::{Obs, effect, eligible, off};
use super::batch::{Batch, blocks, observations};
use super::metrics::{Metric, PRIMARY};
use super::pair::{self, Blocks};
use super::stats::{Est, clip_outliers};
use super::tier::{Tier, classify_df};

/// One switch on one metric: log-ratio estimate, off-side mean, paired blocks and their p.
pub struct Cell {
    pub est: Est,
    off_mean: f64,
    additive: bool,
    pub pairs: usize,
    pub paired_p: Option<f64>,
}

impl Cell {
    pub fn relative(&self, estimate: f64) -> Option<f64> {
        if self.additive {
            (self.off_mean > 0.0).then_some(estimate / self.off_mean)
        } else {
            Some(estimate.exp_m1())
        }
    }

    pub fn rel(&self) -> Option<f64> {
        self.relative(self.est.value)
    }

    pub fn delta(&self) -> f64 {
        if self.additive {
            self.est.value
        } else {
            self.off_mean * self.est.value.exp_m1()
        }
    }

    pub fn se(&self) -> f64 {
        if self.additive {
            self.est.se
        } else {
            self.off_mean * self.est.se
        }
    }

    pub fn mde(&self) -> Option<f64> {
        self.relative(self.est.mde())
    }
}

/// Read metric values and group paired blocks once, then borrow their switch states.
pub struct Samples<'a> {
    raw: Vec<Obs<'a>>,
    paired: Blocks,
    gauge: bool,
}

impl<'a> Samples<'a> {
    pub fn new(batch: &'a Batch, (process, key, _): Metric) -> Self {
        Self {
            raw: observations(batch, process, key),
            paired: blocks(batch, process, key),
            gauge: super::gauges::VETO
                .iter()
                .any(|(name, metric, _)| *name == process && *metric == key),
        }
    }

    pub fn cell(&self, switch: usize) -> Option<Cell> {
        let eligible = self.raw.iter().filter(|o| eligible(o, switch));
        let additive = self.gauge
            && (eligible.clone().any(|o| o.value <= 0.0)
                || self.paired.arms(switch).flatten().any(|value| value <= 0.0));
        let transform = |value: f64| if additive { value } else { value.ln() };
        let observed: Vec<_> = eligible.filter(|o| additive || o.value > 0.0).collect();
        let mut values: Vec<_> = observed.iter().map(|o| transform(o.value)).collect();
        clip_outliers(&mut values);
        let transformed: Vec<_> = observed
            .iter()
            .zip(values)
            .map(|(o, value)| Obs { value, ..**o })
            .collect();

        let screen = effect(&transformed, switch).map(|estimate| estimate.est());
        let diffs = self.paired.diffs(switch, transform);
        let paired = pair::estimate(&diffs);
        let est = match (screen, paired) {
            (Some(screen), Some(paired)) => Est::pool(screen, paired),
            (screen, paired) => screen.or(paired)?,
        };
        let off_mean =
            mean(observed.iter().filter(|o| off(o, switch)).map(|o| o.value)).or_else(|| {
                mean(
                    self.paired
                        .arms(switch)
                        .filter(|arms| additive || arms.iter().all(|value| *value > 0.0))
                        .map(|[first, _, _, last]| f64::midpoint(first, last)),
                )
            })?;
        Some(Cell {
            est,
            off_mean,
            additive,
            pairs: diffs.len(),
            paired_p: paired.map(|p| p.p()),
        })
    }
}

fn mean(values: impl Iterator<Item = f64>) -> Option<f64> {
    let (sum, count) = values.fold((0.0, 0), |(sum, count), value| (sum + value, count + 1));
    (count != 0).then(|| sum / f64::from(count))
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
            out[m][s] = Some(classify_df(
                c.delta(),
                c.se(),
                c.rel(),
                same,
                c.paired_p,
                c.est.df,
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ofat_uses_only_all_off_controls_and_the_named_treatment() {
        let raw = [
            (false, false, 10.0),
            (false, false, 10.0),
            (true, false, 10.0),
            (true, false, 10.0),
            (false, true, 40.0),
            (false, true, 40.0),
        ];
        let states = raw.map(|(a, b, _)| [a, b]);
        let raw = states
            .iter()
            .zip(raw)
            .map(|(on, (_, _, value))| Obs {
                center: !on.iter().any(|active| *active),
                one_factor: true,
                on,
                value,
            })
            .collect();
        let screen = Samples {
            raw,
            paired: Blocks::default(),
            gauge: false,
        };
        let a = screen.cell(0).unwrap();
        assert_eq!(a.rel(), Some(0.0));
        assert_eq!(a.off_mean, 10.0);
        let b = screen.cell(1).unwrap();
        assert!((b.rel().unwrap() - 3.0).abs() < 1e-12);
    }

    #[test]
    fn a_paired_only_estimate_uses_its_own_complete_controls() {
        let mut paired = Blocks::default();
        for block in 0..3 {
            for (on, value) in [(false, 10.0), (true, 20.0), (true, 20.0), (false, 10.0)] {
                paired.add((0, block), on, value);
                paired.add((1, block), on, 40.0);
            }
        }

        let other = Obs {
            on: &[false, true],
            center: false,
            one_factor: true,
            value: 40.0,
        };
        let samples = Samples {
            raw: vec![other],
            paired,
            gauge: false,
        };
        let a = samples.cell(0).unwrap();
        assert_eq!(a.pairs, 3);
        assert_eq!(a.off_mean, 10.0);
        assert!((a.delta() - 10.0).abs() < 1e-12);
    }

    #[test]
    fn a_measured_zero_uses_an_absolute_effect_without_a_percent() {
        let raw = [
            (false, 0.0),
            (false, 0.0),
            (false, 0.0),
            (true, 2.0),
            (true, 2.0),
        ];
        let raw = raw
            .into_iter()
            .map(|(on, value)| Obs {
                on: if on { &[true] } else { &[false] },
                center: !on,
                one_factor: true,
                value,
            })
            .collect();
        let samples = Samples {
            raw,
            paired: Blocks::default(),
            gauge: true,
        };
        let effect = samples.cell(0).unwrap();
        assert_eq!(effect.rel(), None);
        assert_eq!(effect.delta(), 2.0);
        assert_eq!(
            classify_df(
                effect.delta(),
                effect.se(),
                effect.rel(),
                false,
                None,
                effect.est.df
            ),
            Tier::Regression
        );
    }
}
