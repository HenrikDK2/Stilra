//! Per-switch effects from a finished batch: mean(on) - mean(off) with SE = sigma * sqrt(1/n_on + 1/n_off).
//! For a balanced design that is 2 sigma / sqrt(R). Every metric is lower-is-better.

use super::stats::Est;

/// One finished run: switch states, whether it is an all-off center run, and the metric value.
pub struct Obs {
    pub on: Vec<bool>,
    pub center: bool,
    pub value: f64,
}

pub struct Effect {
    pub effect: f64,
    pub se: f64,
    pub off_mean: f64,
    /// Degrees of freedom of the noise estimate behind `se`.
    pub df: f64,
}

impl Effect {
    pub fn est(&self) -> Est {
        Est {
            value: self.effect,
            se: self.se,
            df: self.df,
        }
    }
}

fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

fn sd(values: &[f64]) -> f64 {
    let m = mean(values);
    (values.iter().map(|v| (v - m).powi(2)).sum::<f64>() / (values.len() as f64 - 1.0)).sqrt()
}

/// Run-to-run sigma and its degrees of freedom: the all-off center runs when there are three or
/// more, otherwise every run together (larger, so it never claims a gain that noise could
/// explain). The pooled estimate has the residual df of a main-effects fit: one for the mean and
/// one per switch are spent, so the t-CI and the z rule see the df the sigma really has.
pub fn sigma_df(obs: &[Obs]) -> (f64, f64) {
    let centers: Vec<f64> = obs.iter().filter(|o| o.center).map(|o| o.value).collect();
    if centers.len() >= 3 {
        (sd(&centers), centers.len() as f64 - 1.0)
    } else {
        let all: Vec<f64> = obs.iter().map(|o| o.value).collect();
        let fitted = obs.first().map_or(0, |o| o.on.len());
        (sd(&all), (all.len() as f64 - 1.0 - fitted as f64).max(1.0))
    }
}

pub fn sigma(obs: &[Obs]) -> f64 {
    sigma_df(obs).0
}

/// Effect of `switch`. Center runs join the off side only when `centers_off` (one-factor designs).
pub fn effect(obs: &[Obs], switch: usize, centers_off: bool) -> Option<Effect> {
    let (mut on, mut off) = (Vec::new(), Vec::new());
    for o in obs {
        if o.on[switch] {
            on.push(o.value);
        } else if centers_off || !o.center {
            off.push(o.value);
        }
    }
    if on.is_empty() || off.is_empty() || obs.len() < 3 {
        return None;
    }
    let (s, df) = sigma_df(obs);
    Some(Effect {
        effect: mean(&on) - mean(&off),
        se: s * (1.0 / on.len() as f64 + 1.0 / off.len() as f64).sqrt(),
        off_mean: mean(&off),
        df,
    })
}

#[cfg(test)]
mod tests {
    use super::super::tier::{Tier, classify};
    use super::*;

    fn obs(on: &[bool], center: bool, value: f64) -> Obs {
        Obs {
            on: on.to_vec(),
            center,
            value,
        }
    }

    #[test]
    fn an_exact_effect_is_recovered_and_judged_against_noise() {
        // Switch 0 saves 10 of 100; switch 1 does nothing; tiny noise.
        let mut all = Vec::new();
        for (i, (a, b)) in [(true, true), (true, false), (false, true), (false, false)]
            .into_iter()
            .enumerate()
        {
            for rep in 0..3 {
                let noise = f64::from(i as u32 + rep) * 0.1;
                all.push(obs(
                    &[a, b],
                    false,
                    100.0 - if a { 10.0 } else { 0.0 } + noise,
                ));
            }
        }
        let e = effect(&all, 0, false).unwrap();
        assert!((e.effect + 10.0).abs() < 0.5, "{}", e.effect);
        assert_eq!(
            classify(e.effect, e.se, e.effect / e.off_mean, false, None),
            Tier::Gain
        );
        let other = effect(&all, 1, false).unwrap();
        let rel = other.effect / other.off_mean;
        assert_eq!(
            classify(other.effect, other.se, rel, false, None),
            Tier::Neutral
        );
    }

    #[test]
    fn noise_wider_than_the_effect_stays_neutral() {
        let vals = [100.0, 130.0, 125.0, 98.0, 101.0, 129.0];
        let all: Vec<Obs> = vals
            .iter()
            .enumerate()
            .map(|(i, v)| obs(&[i % 2 == 0], false, *v))
            .collect();
        let e = effect(&all, 0, false).unwrap();
        assert_eq!(
            classify(e.effect, e.se, e.effect / e.off_mean, false, None),
            Tier::Neutral
        );
        assert!(effect(&all[..2], 0, false).is_none());
    }
}
