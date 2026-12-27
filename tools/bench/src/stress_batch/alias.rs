//! Alias detection for a screening design: a main effect is ambiguous when the contrast of a
//! two-factor interaction column it is confounded with stands above noise. Main effects are fitted
//! first; noise comes from the center runs, else from Lenth's pseudo standard error.

use super::analyze::{Obs, sigma};

/// Main effect `switch` is confounded with the interaction of `first` and `second`, whose contrast
/// (±1 product column, mean(+) - mean(-)) is `contrast`.
#[derive(Debug, PartialEq)]
pub struct Alias {
    pub switch: usize,
    pub first: usize,
    pub second: usize,
    pub contrast: f64,
}

fn sign(on: bool) -> f64 {
    if on { 1.0 } else { -1.0 }
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or(0.0)
}

/// Lenth's pseudo standard error of the contrasts: robust to the few that are real.
fn lenth(pairs: &[(usize, usize, f64)]) -> f64 {
    let all: Vec<f64> = pairs.iter().map(|p| p.2.abs()).collect();
    let s0 = 1.5 * median(all.clone());
    1.5 * median(all.into_iter().filter(|c| *c < 2.5 * s0).collect())
}

/// Aliases beyond 1.5 noise SE and at least 1% of the mean, from the non-center runs of `obs`.
pub fn ambiguous(obs: &[Obs<'_>]) -> Vec<Alias> {
    let runs: Vec<&Obs<'_>> = obs.iter().filter(|o| !o.center).collect();
    let n = runs.len() as f64;
    let Some(first) = runs.first() else {
        return Vec::new();
    };
    let k = first.on.len();
    if runs.len() < 4 {
        return Vec::new();
    }
    let mean = runs.iter().map(|o| o.value).sum::<f64>() / n;
    // Residuals after the grand mean and every main effect (beta = sum(x y) / n).
    let beta: Vec<f64> = (0..k)
        .map(|i| {
            runs.iter()
                .map(|o| sign(o.on[i]) * (o.value - mean))
                .sum::<f64>()
                / n
        })
        .collect();
    let resid: Vec<f64> = runs
        .iter()
        .map(|o| {
            let fit: f64 = (0..k).map(|i| beta[i] * sign(o.on[i])).sum();
            o.value - mean - fit
        })
        .collect();
    // Contrast of every interaction column on the residuals of the main-effect fit.
    let mut pairs = Vec::new();
    for a in 0..k {
        for b in a + 1..k {
            let side = |plus: bool| {
                let v: Vec<f64> = runs
                    .iter()
                    .zip(&resid)
                    .filter(|(o, _)| (sign(o.on[a]) * sign(o.on[b]) > 0.0) == plus)
                    .map(|(_, r)| *r)
                    .collect();
                (v.iter().sum::<f64>() / v.len().max(1) as f64, v.len())
            };
            let ((plus, np), (minus, nm)) = (side(true), side(false));
            if np > 0 && nm > 0 {
                pairs.push((a, b, plus - minus));
            }
        }
    }
    // Noise: the center runs when there are three, else Lenth's pseudo standard error over all
    // contrasts. The bar is lenient (1.5): a needless foldover costs runs, a missed alias a wrong verdict.
    let spread = if obs.iter().filter(|o| o.center).count() >= 3 {
        sigma(obs) * (4.0 / n).sqrt()
    } else {
        lenth(&pairs)
    };
    let mut found = Vec::new();
    for &(a, b, contrast) in &pairs {
        if contrast.abs() <= 1.5 * spread || contrast.abs() < 0.01 * mean.abs() {
            continue;
        }
        for switch in (0..k).filter(|s| *s != a && *s != b) {
            let corr: f64 = runs
                .iter()
                .map(|o| sign(o.on[switch]) * sign(o.on[a]) * sign(o.on[b]))
                .sum::<f64>()
                / n;
            if corr.abs() > 1e-9 {
                found.push(Alias {
                    switch,
                    first: a,
                    second: b,
                    contrast,
                });
            }
        }
    }
    found
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::design::{Kind, Run, build};
    use super::*;

    /// Noise-free responses for `runs`: `f` maps the ±1 switch states to a value.
    pub fn screen_obs(runs: &[Run], value_of: impl Fn(&[f64]) -> f64) -> Vec<Obs<'_>> {
        runs.iter()
            .map(|run| {
                let s: Vec<f64> = run.on.iter().map(|v| sign(*v)).collect();
                Obs {
                    value: value_of(&s),
                    center: run.center,
                    on: &run.on,
                    one_factor: false,
                }
            })
            .collect()
    }

    #[test]
    fn real_main_effects_alone_are_not_ambiguous() {
        let design = build(Kind::Pb, 8, 1, 3).unwrap();
        let obs = screen_obs(&design, |s| 100.0 - 5.0 * s[0] - 2.0 * s[3] + 0.001 * s[1]);
        assert!(ambiguous(&obs).is_empty());
    }

    #[test]
    fn a_hidden_interaction_is_reported_against_the_switches_it_aliases() {
        let design = build(Kind::Pb, 8, 1, 3).unwrap();
        let obs = screen_obs(&design, |s| {
            100.0 - 5.0 * s[0] + 6.0 * s[1] * s[2] + 0.01 * s[3]
        });
        let found = ambiguous(&obs);
        assert!(!found.is_empty());
        // The residual contrast spreads over every column the interaction partly aliases to.
        assert!(found.iter().any(|a| (a.first, a.second) == (1, 2)));
        assert!(
            found
                .iter()
                .all(|a| a.switch != a.first && a.switch != a.second)
        );
    }
}
