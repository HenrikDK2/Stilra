//! Failure timeouts of the harness: how long a wait or a whole case may take before it
//! fails. `STILRA_JOURNEY_TIMEOUT_SCALE` (a positive factor, default 1) scales every one,
//! so a local iteration loop can fail a broken case sooner (`0.5`) and a slow host can
//! allow more (`2`). Passing cases never reach these limits: the longest quiet wait of a
//! passing app journey measured 2 s of virtual time against the 4 s wait limit.

use std::{sync::OnceLock, time::Duration};

/// The scale factor, read once per process; kept across the case re-exec (`env.rs`).
pub(crate) const SCALE: &str = "STILRA_JOURNEY_TIMEOUT_SCALE";

/// Virtual time of quiet frames a single wait may advance before the case fails.
pub(crate) fn wait() -> Duration {
    scaled(Duration::from_secs(4))
}

/// What one wait has used of its limits. Only frames in which every program slept count as
/// quiet, so a program still starting on a loaded machine or a slow disk does not fail a wait;
/// one that works forever does at three times the limit.
#[derive(Debug)]
pub(crate) struct Spent {
    deadline: stilra_test::Deadline,
    quiet: Duration,
    total: Duration,
}

impl Default for Spent {
    fn default() -> Self {
        Self {
            deadline: stilra_test::Deadline::after(3 * wait()),
            quiet: Duration::ZERO,
            total: Duration::ZERO,
        }
    }
}

impl Spent {
    pub(crate) fn quiet(&mut self, time: Duration) {
        self.quiet += time;
        self.total += time;
    }

    pub(crate) fn working(&mut self, time: Duration) {
        self.total += time;
    }

    pub(crate) fn expired(&self) -> bool {
        self.quiet > wait() || self.total >= 3 * wait() || self.deadline.remaining().is_zero()
    }
}

impl std::fmt::Display for Spent {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "timed out after {:?} quiet, {:?} in all",
            self.quiet,
            self.total
                .max((3 * wait()).saturating_sub(self.deadline.remaining()))
        )
    }
}

/// Wall time of a whole case before its watchdog fails it: waits fail well before it.
pub(crate) fn case() -> Duration {
    scaled(Duration::from_secs(30))
}

pub(crate) fn scaled(limit: Duration) -> Duration {
    static FACTOR: OnceLock<f64> = OnceLock::new();
    let factor = *FACTOR.get_or_init(|| {
        let value = std::env::var(SCALE).ok();
        parse(value.as_deref())
            .unwrap_or_else(|| panic!("{SCALE}={value:?}: expected a factor from 0.1 to 10"))
    });

    limit.mul_f64(factor)
}

/// The factor `value` names, 1 when unset; `None` when it is not a number in 0.1..=10.
fn parse(value: Option<&str>) -> Option<f64> {
    let Some(value) = value else {
        return Some(1.0);
    };

    value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|factor| (0.1..=10.0).contains(factor))
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn continuous_wakeups_still_expire() {
        use super::*;
        for working in [true, false] {
            let mut spent = Spent::default();
            if working {
                spent.working(Duration::ZERO);
            } else {
                spent.quiet(Duration::ZERO);
            }

            assert!(!spent.expired());
            spent.deadline = stilra_test::Deadline::after(Duration::ZERO);
            assert!(spent.expired());
        }
    }

    #[test]
    fn factor_parses_and_bounds() {
        assert_eq!(parse(None), Some(1.0));
        assert_eq!(parse(Some("0.5")), Some(0.5));
        assert_eq!(parse(Some(" 2 ")), Some(2.0));
        assert_eq!(parse(Some("0")), None);
        assert_eq!(parse(Some("NaN")), None);
        assert_eq!(parse(Some("11")), None);
        assert_eq!(parse(Some("fast")), None);
    }
}
