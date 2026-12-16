//! Robust summary of per-iteration samples.

/// Median and relative spread of a sample set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Summary {
    pub median: f64,
    /// Half the interquartile range relative to the median: `0.02` reads `±2%`.
    pub spread: f64,
}

/// Median; the mean of the two middle values for an even count, 0 when empty.
pub fn median(values: &[f64]) -> f64 {
    quantile(values, 0.5)
}

pub fn summary(values: &[f64]) -> Summary {
    let median = median(values);
    let half_iqr = (quantile(values, 0.75) - quantile(values, 0.25)) / 2.0;

    Summary {
        median,
        spread: if median > 0.0 { half_iqr / median } else { 0.0 },
    }
}

/// Linear interpolation between the closest ranks.
fn quantile(values: &[f64], fraction: f64) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_unstable_by(f64::total_cmp);

    let Some(last) = sorted.len().checked_sub(1) else {
        return 0.0;
    };

    let position = fraction * last as f64;
    let low = position.floor() as usize;
    let high = position.ceil() as usize;

    sorted[low] + (sorted[high] - sorted[low]) * (position - low as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn medians_and_spread_ignore_outliers() {
        assert_eq!(median(&[3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&[4.0, 1.0, 2.0, 3.0]), 2.5);
        assert_eq!(median(&[]), 0.0);
        let summary = summary(&[98.0, 99.0, 100.0, 101.0, 102.0, 1000.0]);
        assert_eq!(summary.median, 100.5);
        assert!(summary.spread < 0.02, "{summary:?}");
    }
}
