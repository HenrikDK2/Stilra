//! Per-switch effects from a finished batch: mean(on) - mean(off) with SE = sigma * sqrt(1/n_on + 1/n_off).
//! For a balanced design that is 2 sigma / sqrt(R). Every metric is lower-is-better.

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
}

fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

fn sd(values: &[f64]) -> f64 {
    let m = mean(values);
    (values.iter().map(|v| (v - m).powi(2)).sum::<f64>() / (values.len() as f64 - 1.0)).sqrt()
}

/// Run-to-run sigma: the all-off center runs when there are three or more, otherwise every
/// run together (larger, so it never claims a gain that noise could explain).
pub fn sigma(obs: &[Obs]) -> f64 {
    let centers: Vec<f64> = obs.iter().filter(|o| o.center).map(|o| o.value).collect();
    if centers.len() >= 3 {
        sd(&centers)
    } else {
        sd(&obs.iter().map(|o| o.value).collect::<Vec<_>>())
    }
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
    let s = sigma(obs);
    Some(Effect {
        effect: mean(&on) - mean(&off),
        se: s * (1.0 / on.len() as f64 + 1.0 / off.len() as f64).sqrt(),
        off_mean: mean(&off),
    })
}

/// gain / regression beyond 2 SE and at least 1% of the off mean, else neutral.
pub fn verdict(effect_row: &Effect) -> &'static str {
    let big = effect_row.effect.abs() > 2.0 * effect_row.se
        && effect_row.effect.abs() >= 0.01 * effect_row.off_mean.abs();
    match (big, effect_row.effect < 0.0) {
        (false, _) => "neutral",
        (true, true) => "gain",
        (true, false) => "regression",
    }
}

#[cfg(test)]
mod tests {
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
        assert_eq!(verdict(&e), "gain");
        assert_eq!(verdict(&effect(&all, 1, false).unwrap()), "neutral");
    }

    #[test]
    fn noise_wider_than_the_effect_stays_neutral() {
        let vals = [100.0, 130.0, 125.0, 98.0, 101.0, 129.0];
        let all: Vec<Obs> = vals
            .iter()
            .enumerate()
            .map(|(i, v)| obs(&[i % 2 == 0], false, *v))
            .collect();
        assert_eq!(verdict(&effect(&all, 0, false).unwrap()), "neutral");
        assert!(effect(&all[..2], 0, false).is_none());
    }
}
