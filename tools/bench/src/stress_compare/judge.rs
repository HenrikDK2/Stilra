//! Whether a stress metric changed: identical runs differ by several percent, and a side has few
//! runs, so a verdict needs two tests to agree.
//!
//! 1. The medians differ by more than twice the larger half-IQR spread and at least 1%, the rule
//!    of `bench` (`micro::report`). Alone it called 28% of metrics changed between identical
//!    quick runs, because three runs can land close together by chance.
//! 2. Welch's t test on the means at 95% (`Likely`) or 99% (`Sure`).

use crate::micro::report::{Side, row};

/// Two-sided critical values of Student's t by degrees of freedom, from 1; rounded up.
const T95: [f64; 30] = [
    12.707, 4.303, 3.183, 2.777, 2.571, 2.447, 2.365, 2.307, 2.263, 2.229, 2.201, 2.179, 2.161,
    2.145, 2.132, 2.12, 2.11, 2.101, 2.094, 2.086, 2.08, 2.074, 2.069, 2.064, 2.06, 2.056, 2.052,
    2.049, 2.046, 2.043,
];
const T99: [f64; 30] = [
    63.657, 9.925, 5.841, 4.605, 4.033, 3.708, 3.5, 3.356, 3.25, 3.17, 3.106, 3.055, 3.013, 2.977,
    2.947, 2.921, 2.899, 2.879, 2.861, 2.846, 2.832, 2.819, 2.808, 2.797, 2.788, 2.779, 2.771,
    2.764, 2.757, 2.75,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Evidence {
    /// The medians are within the spread.
    None,
    /// The medians moved beyond the spread, but the runs overlap too much to tell.
    Unclear,
    Likely,
    Sure,
}

pub struct Judged {
    pub base: f64,
    pub head: f64,
    /// Head relative to base, in percent; negative is a gain.
    pub delta: f64,
    pub spread: f64,
    pub evidence: Evidence,
    /// Every head run is above every base run.
    pub apart: bool,
    /// Smallest change of the mean these runs can show at 95%, in percent of the base.
    pub resolution: f64,
}

impl Judged {
    pub fn worse(&self, least: Evidence) -> bool {
        self.delta > 0.0 && self.evidence >= least
    }

    pub fn better(&self, least: Evidence) -> bool {
        self.delta < 0.0 && self.evidence >= least
    }

    pub fn word(&self) -> &'static str {
        match (self.evidence, self.delta > 0.0) {
            (Evidence::None, _) => "neutral",
            (Evidence::Unclear, _) => "unclear",
            (Evidence::Likely, true) => "likely regression",
            (Evidence::Likely, false) => "likely gain",
            (Evidence::Sure, true) => "regression",
            (Evidence::Sure, false) => "gain",
        }
    }
}

fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

/// Squared standard error of the mean.
fn error(values: &[f64]) -> f64 {
    let (n, mean) = (values.len() as f64, mean(values));
    values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0) / n
}

/// Both sides need two or more runs; with fewer nothing is proven.
pub fn judge(base: &[f64], head: &[f64]) -> Judged {
    let side = |ns: &[f64]| Side {
        iters: 1,
        ns: ns.to_vec(),
        ..Side::default()
    };
    let r = row("", &[side(base), side(head)]);
    let moved = r.verdict != "no change";
    let (mut evidence, mut resolution) = (Evidence::None, f64::INFINITY);
    if moved {
        evidence = Evidence::Unclear;
    }
    if base.len() > 1 && head.len() > 1 {
        let (b, h) = (error(base), error(head));
        let total = b + h;
        let difference = mean(head) - mean(base);
        // Identical values on each side leave no degrees of freedom to estimate; any will do.
        let freedom = if total > 0.0 {
            total * total / (b * b / (base.len() - 1) as f64 + h * h / (head.len() - 1) as f64)
        } else {
            1.0
        };
        let index = (freedom as usize).clamp(1, T95.len()) - 1;
        // The mean must have moved the same way as the median.
        let beyond = |t: f64| difference * r.delta > 0.0 && difference.abs() > t * total.sqrt();
        if moved && beyond(T99[index]) {
            evidence = Evidence::Sure;
        } else if moved && beyond(T95[index]) {
            evidence = Evidence::Likely;
        }
        resolution = 100.0 * T95[index] * total.sqrt() / mean(base);
    }
    Judged {
        base: r.base,
        head: r.head,
        delta: r.delta,
        spread: r.spread,
        evidence,
        apart: head.iter().all(|h| base.iter().all(|b| h > b)),
        resolution,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_runs_that_moved_together_are_proven() {
        let slow = judge(&[5.0, 5.1, 4.9], &[6.4, 6.5, 6.6]);
        assert_eq!((slow.evidence, slow.word()), (Evidence::Sure, "regression"));
        assert!(slow.worse(Evidence::Sure) && !slow.better(Evidence::Unclear));
        assert_eq!(judge(&[6.4, 6.5, 6.6], &[5.0, 5.1, 4.9]).word(), "gain");
        assert_eq!(judge(&[10.0, 10.0], &[9.0, 9.0]).word(), "gain");
    }

    /// Runs that land close together by chance shrink the IQR; the t test still sees the outlier.
    #[test]
    fn a_median_that_moved_within_overlapping_runs_is_unclear() {
        let noise = judge(&[10.0, 10.4, 11.0], &[10.2, 10.6, 10.9]);
        assert_eq!(noise.word(), "neutral");
        let noise = judge(&[10.0, 10.1, 10.6], &[10.7, 10.8, 10.2]);
        assert_eq!(
            (noise.evidence, noise.word()),
            (Evidence::Unclear, "unclear")
        );
        assert!(noise.resolution > noise.delta, "{}", noise.resolution);
    }

    #[test]
    fn evidence_grows_with_the_runs() {
        let (base, head) = ([10.0, 10.2, 10.4], [10.6, 10.8, 11.0]);
        assert_eq!(judge(&base, &head).word(), "likely regression");
        assert_eq!(judge(&base.repeat(2), &head.repeat(2)).word(), "regression");
        assert_eq!(judge(&[10.0], &[20.0]).word(), "unclear");
    }
}
