use super::Series;
use std::time::Duration;

/// A range button limits the time axis. Each sensor can start later than
/// the page, e.g. the first rate needs two consecutive counter readings.
#[derive(Clone, Copy)]
pub(crate) struct Axis {
    pub span: f64,
    previous: f64,
    interval: f64,
}

impl Series {
    pub fn axis(&self, seconds: u64, interval: f64) -> Axis {
        let limit = seconds as f64;
        Axis {
            span: self.elapsed.min(limit),
            previous: (self.elapsed - interval).clamp(0., limit),
            interval,
        }
    }
}

impl Axis {
    /// A growing window changes scale around its fixed left edge. Only
    /// after *both* windows are full is the transition a pure translation.
    pub fn scrolling(self) -> bool {
        self.span > 0. && self.previous == self.span
    }

    pub fn x(self, age: Duration, progress: f64) -> f64 {
        if age.is_zero() {
            return 1.;
        }
        if self.span == 0. {
            return -1.;
        }
        let seconds = age.as_secs_f64();
        let target = 1. - seconds / self.span;
        if progress == 1. {
            return target;
        }
        let from = if self.previous == 0. {
            0.
        } else {
            1. - (seconds - self.interval) / self.previous
        };
        from + (target - from) * progress
    }
}
