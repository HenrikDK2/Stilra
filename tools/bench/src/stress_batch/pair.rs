//! ABBA blocks: one switch off, on, on, off back to back on the same host with every other
//! switch off. Drift that is linear over the block cancels in the on-minus-off difference, so
//! the paired log-ratio is far less noisy than comparing runs scattered over a long batch.

use super::design::Run;
use super::stats::{Est, trimmed};
use std::collections::BTreeMap;

/// The four runs of block `block` for `switch` (of `switches`), in ABBA order.
pub fn abba(switch: usize, block: usize, switches: usize) -> Vec<Run> {
    [false, true, true, false]
        .into_iter()
        .map(|on| {
            let mut states = vec![false; switches];
            states[switch] = on;
            Run {
                on: states,
                center: false,
                pair: Some((switch, block)),
            }
        })
        .collect()
}

/// Raw metric readings in run order for each ABBA block.
#[derive(Default)]
pub struct Blocks(BTreeMap<(usize, usize), Vec<(bool, f64)>>);

impl Blocks {
    pub fn add(&mut self, pair: (usize, usize), on: bool, value: f64) {
        self.0.entry(pair).or_default().push((on, value));
    }

    pub fn arms(&self, switch: usize) -> impl Iterator<Item = [f64; 4]> + '_ {
        self.0.iter().filter_map(move |((owner, _), runs)| {
            if *owner != switch {
                return None;
            }

            let [(false, first), (true, second), (true, third), (false, last)] = runs.as_slice()
            else {
                return None;
            };

            let values = [*first, *second, *third, *last];
            values
                .iter()
                .all(|value| value.is_finite())
                .then_some(values)
        })
    }

    pub fn diffs(&self, switch: usize, transform: impl Fn(f64) -> f64) -> Vec<f64> {
        self.arms(switch)
            .filter_map(|values| {
                let [off, on, next_on, last_off] = values.map(&transform);
                let delta = f64::midpoint(on, next_on) - f64::midpoint(off, last_off);
                delta.is_finite().then_some(delta)
            })
            .collect()
    }
}

/// Paired log-ratio estimate: trimmed mean of block differences, one block trimmed per end from
/// eight blocks on, so an outlier block cannot decide it. At least three blocks.
pub fn estimate(diffs: &[f64]) -> Option<Est> {
    if diffs.len() < 3 {
        return None;
    }
    trimmed(diffs, diffs.len() / 8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abba_runs_toggle_only_the_candidate_in_a_palindromic_order() {
        let runs = abba(1, 4, 3);
        let order: Vec<bool> = runs.iter().map(|r| r.on[1]).collect();
        assert_eq!(order, [false, true, true, false]);
        assert!(runs.iter().all(|r| !r.on[0] && !r.on[2] && !r.center));
        assert!(runs.iter().all(|r| r.pair == Some((1, 4))));
    }

    #[test]
    fn incomplete_or_misordered_blocks_are_not_pairs() {
        let mut blocks = Blocks::default();
        for (index, states) in [
            vec![false, true, false],
            vec![true, false, false, true],
            vec![false, true, true, false, true],
            vec![false, true, true, false],
        ]
        .into_iter()
        .enumerate()
        {
            for on in states {
                blocks.add((0, index), on, if on { 2.0 } else { 1.0 });
            }
        }

        assert_eq!(blocks.diffs(0, f64::ln), [2.0_f64.ln()]);
    }

    #[test]
    fn pairing_cancels_drift_that_swamps_an_unpaired_comparison() {
        // True effect: -4% on a base that drifts +30% across the batch.
        let mut blocks = Blocks::default();
        for b in 0..6 {
            let base = 100.0 * (1.0 + 0.05 * b as f64);
            // ABBA positions 0..3 with a drift of 1% per run
            for (i, on) in [false, true, true, false].into_iter().enumerate() {
                let drift = 1.0 + 0.01 * i as f64 - 0.015;
                blocks.add((0, b), on, base * drift * if on { 0.96 } else { 1.0 });
            }
        }

        let d = blocks.diffs(0, f64::ln);
        assert_eq!(d.len(), 6);
        let est = estimate(&d).unwrap();
        assert!((est.value - 0.96_f64.ln()).abs() < 1e-3, "{}", est.value);
        assert!(est.z() > 5.0, "tiny SE after pairing: {}", est.z());
        assert!(estimate(&d[..2]).is_none());
    }
}
