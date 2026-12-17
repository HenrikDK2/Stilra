//! Small-sample statistics for switch batches: robust location, Student t, inverse-variance pooling.

pub fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len().max(1) as f64
}

pub fn median(values: &[f64]) -> f64 {
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    match v.len() {
        0 => 0.0,
        n if n % 2 == 1 => v[n / 2],
        n => (v[n / 2 - 1] + v[n / 2]) / 2.0,
    }
}

/// Pull values beyond 3.5 robust sigmas (1.4826 MAD) of the median back to that fence, so one
/// wild run cannot move a mean. A zero MAD leaves the values alone.
pub fn clip_outliers(values: &mut [f64]) {
    let center = median(values);
    let mad = median(
        &values
            .iter()
            .map(|v| (v - center).abs())
            .collect::<Vec<_>>(),
    );
    let fence = 3.5 * 1.4826 * mad;
    if fence > 0.0 {
        for v in values {
            *v = v.clamp(center - fence, center + fence);
        }
    }
}

fn ln_gamma(x: f64) -> f64 {
    const C: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    let x = x - 1.0;
    let t = x + 7.5;
    let sum = C[0] + (1..9).map(|i| C[i] / (x + i as f64)).sum::<f64>();
    0.5 * (2.0 * std::f64::consts::PI).ln() + (x + 0.5) * t.ln() - t + sum.ln()
}

fn beta_cf(shape_a: f64, shape_b: f64, x: f64) -> f64 {
    let tiny = |v: f64| if v.abs() < 1e-30 { 1e-30 } else { v };
    let (sum, plus, minus) = (shape_a + shape_b, shape_a + 1.0, shape_a - 1.0);
    let mut denom = 1.0 / tiny(1.0 - sum * x / plus);
    let (mut frac, mut result) = (1.0, denom);
    for step in 1..300 {
        let step = f64::from(step);
        let twice = 2.0 * step;
        let even = step * (shape_b - step) * x / ((minus + twice) * (shape_a + twice));
        denom = 1.0 / tiny(1.0 + even * denom);
        frac = tiny(1.0 + even / frac);
        result *= denom * frac;
        let odd = -(shape_a + step) * (sum + step) * x / ((shape_a + twice) * (plus + twice));
        denom = 1.0 / tiny(1.0 + odd * denom);
        frac = tiny(1.0 + odd / frac);
        let delta = denom * frac;
        result *= delta;
        if (delta - 1.0).abs() < 3e-12 {
            break;
        }
    }
    result
}

/// Regularized incomplete beta function.
fn inc_beta(shape_a: f64, shape_b: f64, x: f64) -> f64 {
    if x <= 0.0 || x >= 1.0 {
        return x.clamp(0.0, 1.0);
    }
    let front = (ln_gamma(shape_a + shape_b) - ln_gamma(shape_a) - ln_gamma(shape_b)
        + shape_a * x.ln()
        + shape_b * (1.0 - x).ln())
    .exp();
    if x < (shape_a + 1.0) / (shape_a + shape_b + 2.0) {
        front * beta_cf(shape_a, shape_b, x) / shape_a
    } else {
        1.0 - front * beta_cf(shape_b, shape_a, 1.0 - x) / shape_b
    }
}

/// Two-sided p value of Student's t with `df` degrees of freedom.
pub fn p_value(t_stat: f64, df: f64) -> f64 {
    inc_beta(df / 2.0, 0.5, df / (df + t_stat * t_stat))
}

/// Two-sided 95% critical value of Student's t.
pub fn t95(df: f64) -> f64 {
    let (mut low, mut high) = (0.0, 1000.0);
    for _ in 0..80 {
        let mid = (low + high) / 2.0;
        if p_value(mid, df.max(1.0)) > 0.05 {
            low = mid;
        } else {
            high = mid;
        }
    }
    high
}

/// An estimate with its standard error and degrees of freedom.
#[derive(Clone, Copy, Debug)]
pub struct Est {
    pub value: f64,
    pub se: f64,
    pub df: f64,
}

impl Est {
    pub fn z(&self) -> f64 {
        if self.se > 0.0 {
            self.value.abs() / self.se
        } else if self.value == 0.0 {
            0.0
        } else {
            f64::INFINITY
        }
    }

    pub fn p(&self) -> f64 {
        p_value(self.z(), self.df.max(1.0))
    }

    pub fn ci95(&self) -> (f64, f64) {
        let half = t95(self.df) * self.se;
        (self.value - half, self.value + half)
    }

    /// Whether the 95% CI excludes zero: the same test as `z() > t95(df)`.
    #[cfg(test)]
    pub fn significant(&self) -> bool {
        self.z() > t95(self.df)
    }

    /// Inverse-variance pool of two independent estimates of one effect, with Satterthwaite
    /// degrees of freedom, so the t-CI and the strict `z > t95(df)` rule judge the pooled SE.
    pub fn pool(first: Est, second: Est) -> Est {
        let (wa, wb) = (
            1.0 / first.se.max(1e-12).powi(2),
            1.0 / second.se.max(1e-12).powi(2),
        );
        let total = wa + wb;
        // Each estimate's share of the pooled variance (1 / total): w_i / total^2.
        let parts = [(wa, first.df), (wb, second.df)].map(|(w, df)| (w / total.powi(2), df));
        let squares: f64 = parts.iter().map(|(c, df)| c * c / df.max(1.0)).sum();
        Est {
            value: (first.value * wa + second.value * wb) / total,
            se: (1.0 / total).sqrt(),
            df: (1.0 / total).powi(2) / squares,
        }
    }

    /// Smallest effect this estimate could detect: about two standard errors.
    pub fn mde(&self) -> f64 {
        2.0 * self.se
    }
}

/// Trimmed mean (`trim` dropped per end) with the Tukey-McLaughlin standard error from the
/// winsorized spread; `trim = 0` is the ordinary one-sample t.
pub fn trimmed(values: &[f64], trim: usize) -> Option<Est> {
    let n = values.len();
    if n < 2 * trim + 2 {
        return None;
    }
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let kept = &v[trim..n - trim];
    let wins: Vec<f64> = v
        .iter()
        .map(|x| x.clamp(v[trim], v[n - trim - 1]))
        .collect();
    let m = mean(&wins);
    let var = wins.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (n as f64 - 1.0);
    let shrink = 1.0 - 2.0 * trim as f64 / n as f64;
    Some(Est {
        value: mean(kept),
        se: var.sqrt() / (shrink * (n as f64).sqrt()),
        df: (n - 2 * trim) as f64 - 1.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t_distribution_matches_tables() {
        assert!((t95(1.0) - 12.706).abs() < 0.01, "{}", t95(1.0));
        assert!((t95(10.0) - 2.228).abs() < 0.002);
        assert!((t95(1000.0) - 1.962).abs() < 0.003);
        assert!((p_value(2.228, 10.0) - 0.05).abs() < 0.001);
        assert!((p_value(0.0, 5.0) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn trimming_resists_an_outlier_that_moves_the_plain_mean() {
        let clean = [1.0, 1.1, 0.9, 1.0, 1.05, 0.95, 1.0, 1.02];
        let mut dirty = clean.to_vec();
        dirty[0] = 9.0;
        let plain = trimmed(&dirty, 0).unwrap();
        let robust = trimmed(&dirty, 1).unwrap();
        assert!((robust.value - 1.0).abs() < 0.1, "{}", robust.value);
        assert!(plain.value > 1.9 && plain.se > robust.se);
        assert!(trimmed(&[1.0, 2.0], 1).is_none());
    }

    #[test]
    fn clipping_pulls_one_wild_value_back_and_keeps_clean_data() {
        let mut v = vec![10.0, 10.2, 9.8, 10.1, 9.9, 60.0];
        clip_outliers(&mut v);
        assert!(v[5] < 12.0 && (v[0] - 10.0).abs() < 1e-12);
        let mut flat = vec![5.0; 4];
        clip_outliers(&mut flat);
        assert_eq!(flat, vec![5.0; 4]);
    }

    #[test]
    fn pooling_weights_by_precision() {
        let a = Est {
            value: -0.1,
            se: 0.05,
            df: 8.0,
        };
        let b = Est {
            value: 0.0,
            se: 0.5,
            df: 8.0,
        };
        let p = Est::pool(a, b);
        assert!((p.value + 0.099).abs() < 0.002 && p.se < a.se);
        assert!(p.df >= 8.0 && p.df < 16.0, "Satterthwaite df {}", p.df);
        // Equal estimates add their degrees of freedom; a precise one dominates.
        let same = Est::pool(a, a);
        assert!((same.df - 16.0).abs() < 1e-9, "{}", same.df);
        let rule = |e: Est| (e.significant(), e.ci95().0 > 0.0 || e.ci95().1 < 0.0);
        for value in [0.05, 0.11, 0.13, 0.2] {
            let e = Est {
                value,
                se: 0.05,
                df: 6.0,
            };
            assert_eq!(rule(e).0, rule(e).1, "z {}", e.z());
        }
        let (lo, hi) = a.ci95();
        assert!(lo < a.value && hi > a.value);
    }
}
