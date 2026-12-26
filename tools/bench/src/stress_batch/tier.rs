//! Reporting tiers per switch and metric. `gain` / `regression` keep the strict rule (beyond
//! 2 SE and at least 1%); `likely` tiers need at least 1 SE and either every metric moving the
//! same way or a paired test with p < 0.1.

use super::stats::t95;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    Regression,
    LikelyRegression,
    Neutral,
    LikelyGain,
    Gain,
}

impl Tier {
    pub fn word(self) -> &'static str {
        match self {
            Tier::Regression => "regression",
            Tier::LikelyRegression => "likely regression",
            Tier::Neutral => "neutral",
            Tier::LikelyGain => "likely gain",
            Tier::Gain => "gain",
        }
    }
}

/// `effect` and `se` share units; `rel` is the relative change (negative is a gain);
/// `same_way`: every judged metric with data moves with the sign of `effect`; `paired_p` is the
/// paired test's p value when blocks exist.
#[cfg(test)]
pub fn classify(effect: f64, se: f64, rel: f64, same_way: bool, paired_p: Option<f64>) -> Tier {
    classify_df(effect, se, Some(rel), same_way, paired_p, f64::INFINITY)
}

/// `classify` with the strict rule at the Student t critical value of `df`, the same bound the
/// reported 95% CI uses, so "beyond 2 SE" and "CI excludes zero" never disagree.
pub fn classify_df(
    effect: f64,
    se: f64,
    rel: Option<f64>,
    same_way: bool,
    paired_p: Option<f64>,
    df: f64,
) -> Tier {
    let z = if se > 0.0 {
        effect.abs() / se
    } else if effect == 0.0 {
        0.0
    } else {
        f64::INFINITY
    };
    let strict = if df.is_finite() { t95(df) } else { 2.0 };
    let floor = rel.is_none_or(|relative| relative.abs() >= 0.01);
    let pick = |gain, regression| if effect < 0.0 { gain } else { regression };
    if z > strict && floor {
        pick(Tier::Gain, Tier::Regression)
    } else if z >= 1.0 && floor && (same_way || paired_p.is_some_and(|p| p < 0.1)) {
        pick(Tier::LikelyGain, Tier::LikelyRegression)
    } else {
        Tier::Neutral
    }
}

/// A switch's tier: any regression among all reported metrics vetoes (regression before
/// likely regression); otherwise the best tier among the judged metrics.
pub fn overall(judged: &[Tier], all: &[Tier]) -> Tier {
    for veto in [Tier::Regression, Tier::LikelyRegression] {
        if all.contains(&veto) {
            return veto;
        }
    }
    judged
        .iter()
        .copied()
        .max()
        .unwrap_or(Tier::Neutral)
        .max(Tier::Neutral)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// profile-lane-mmap at 47e19bb01 (`--quick`, 18 runs): CPU -3.4% (SE 0.43 s of about 12.6 s),
    /// lag p95 -5.7% (SE 42 ms of about 740 ms), PSS -12.1% (SE 63 MiB of about 520 MiB).
    #[test]
    fn the_profile_lane_mmap_numbers_are_a_likely_gain() {
        let rows = [
            (-0.43, 0.43, 12.6),
            (-42.0, 42.0, 737.0),
            (-63.0, 63.0, 520.0),
        ];
        let tiers: Vec<Tier> = rows
            .iter()
            .map(|(e, se, base)| classify(*e, *se, e / base, true, None))
            .collect();
        assert!(tiers.iter().all(|t| *t == Tier::LikelyGain), "{tiers:?}");
        assert_eq!(overall(&tiers, &tiers), Tier::LikelyGain);
        // Without agreement or a paired test the old rule still calls it neutral.
        assert_eq!(classify(-0.43, 0.43, -0.034, false, None), Tier::Neutral);
        assert_eq!(
            classify(-0.43, 0.43, -0.034, false, Some(0.04)),
            Tier::LikelyGain
        );
    }

    #[test]
    fn the_strict_rule_follows_the_t_critical_value() {
        // z = 2.1: beyond 2 SE, but the CI of 4 df (t = 2.78) still contains zero.
        assert_eq!(classify(-0.21, 0.1, -0.05, false, None), Tier::Gain);
        assert_eq!(
            classify_df(-0.21, 0.1, Some(-0.05), false, None, 4.0),
            Tier::Neutral
        );
        assert_eq!(
            classify_df(-0.3, 0.1, Some(-0.05), false, None, 4.0),
            Tier::Gain
        );
    }

    #[test]
    fn noise_only_effects_stay_neutral() {
        for (e, se, rel, same) in [
            (-0.1, 0.43, -0.008, true),
            (0.2, 0.5, 0.016, true),
            (-0.05, 0.4, -0.004, false),
        ] {
            assert_eq!(classify(e, se, rel, same, Some(0.6)), Tier::Neutral);
        }
    }

    #[test]
    fn strict_tiers_and_the_regression_veto_hold() {
        assert_eq!(classify(-1.0, 0.4, -0.05, false, None), Tier::Gain);
        assert_eq!(classify(1.0, 0.4, 0.05, false, None), Tier::Regression);
        assert_eq!(
            classify(-1.0, 0.4, -0.005, true, None),
            Tier::Neutral,
            "1% floor"
        );
        let (gain, bad) = (Tier::Gain, Tier::LikelyRegression);
        assert_eq!(overall(&[gain], &[gain, bad]), bad);
        assert_eq!(
            overall(&[gain], &[gain, Tier::Regression, bad]),
            Tier::Regression
        );
        assert_eq!(
            overall(&[Tier::LikelyRegression], &[Tier::Neutral]),
            Tier::Neutral
        );
    }
}
