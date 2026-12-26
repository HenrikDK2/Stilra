//! Per-switch effects from a finished batch: mean(on) - mean(off) with SE = sigma * sqrt(1/n_on + 1/n_off).
//! For a balanced design that is 2 sigma / sqrt(R). Every metric is lower-is-better.

use super::stats::Est;

/// One finished run: switch states, whether it is an all-off center run, and the metric value.
#[derive(Clone, Copy)]
pub struct Obs<'a> {
    pub on: &'a [bool],
    pub one_factor: bool,
    pub center: bool,
    pub value: f64,
}

pub struct Effect {
    pub effect: f64,
    pub se: f64,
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
pub fn sigma_df(obs: &[Obs<'_>]) -> (f64, f64) {
    let centers: Vec<f64> = obs.iter().filter(|o| o.center).map(|o| o.value).collect();
    if centers.len() >= 3 {
        (sd(&centers), centers.len() as f64 - 1.0)
    } else {
        let all: Vec<f64> = obs.iter().map(|o| o.value).collect();
        let fitted = obs.first().map_or(0, |o| o.on.len());
        (sd(&all), (all.len() as f64 - 1.0 - fitted as f64).max(1.0))
    }
}

pub fn sigma(obs: &[Obs<'_>]) -> f64 {
    sigma_df(obs).0
}

/// One-factor runs enter only the control or their own treatment. Factorial
/// screen runs use the on/off marginals, and leave all-off center runs for noise.
pub fn eligible(obs: &Obs<'_>, switch: usize) -> bool {
    obs.on.get(switch).is_some()
        && (!obs.one_factor
            || !obs
                .on
                .iter()
                .enumerate()
                .any(|(index, on)| index != switch && *on))
}

pub fn off(obs: &Obs<'_>, switch: usize) -> bool {
    eligible(obs, switch) && !obs.on[switch] && (obs.one_factor || !obs.center)
}

pub fn effect(obs: &[Obs<'_>], switch: usize) -> Option<Effect> {
    let own: Vec<_> = obs
        .iter()
        .copied()
        .filter(|o| eligible(o, switch))
        .collect();
    let (mut treated, mut controls) = (Vec::new(), Vec::new());
    for o in &own {
        if o.on[switch] {
            treated.push(o.value);
        } else if off(o, switch) {
            controls.push(o.value);
        }
    }

    if treated.is_empty() || controls.is_empty() || own.len() < 3 {
        return None;
    }

    let (s, df) = sigma_df(&own);
    Some(Effect {
        effect: mean(&treated) - mean(&controls),
        se: s * (1.0 / treated.len() as f64 + 1.0 / controls.len() as f64).sqrt(),
        df,
    })
}

#[cfg(test)]
mod tests {
    use super::super::tier::{Tier, classify};
    use super::*;

    fn obs(on: &[bool], center: bool, value: f64) -> Obs<'_> {
        Obs {
            on,
            one_factor: false,
            center,
            value,
        }
    }

    #[test]
    fn an_exact_effect_is_recovered_and_judged_against_noise() {
        // Switch 0 saves 10 of 100; switch 1 does nothing; tiny noise.
        let mut all = Vec::new();
        for (i, on) in [[true, true], [true, false], [false, true], [false, false]]
            .iter()
            .enumerate()
        {
            for rep in 0..3 {
                let noise = f64::from(i as u32 + rep) * 0.1;
                all.push(obs(
                    on,
                    false,
                    100.0 - if on[0] { 10.0 } else { 0.0 } + noise,
                ));
            }
        }

        let e = effect(&all, 0).unwrap();
        assert!((e.effect + 10.0).abs() < 0.5, "{}", e.effect);
        assert_eq!(
            classify(e.effect, e.se, e.effect / 100.0, false, None),
            Tier::Gain
        );
        let other = effect(&all, 1).unwrap();
        let rel = other.effect / 100.0;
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
            .map(|(i, v)| obs(if i % 2 == 0 { &[true] } else { &[false] }, false, *v))
            .collect();
        let e = effect(&all, 0).unwrap();
        assert_eq!(
            classify(e.effect, e.se, e.effect / 100.0, false, None),
            Tier::Neutral
        );
        assert!(effect(&all[..2], 0).is_none());
    }
}
