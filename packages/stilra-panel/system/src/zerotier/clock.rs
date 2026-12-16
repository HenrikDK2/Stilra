//! Monotonic time from `stilra_sys`, so journeys on the virtual clock can skip it.
use std::{ops::Add, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Moment(u64);

impl Moment {
    pub(super) fn now() -> Self {
        Self(stilra_sys::time::monotonic_ns())
    }

    /// Time since `earlier`, or None when `earlier` is later.
    pub(super) fn checked_duration_since(self, earlier: Self) -> Option<Duration> {
        self.0.checked_sub(earlier.0).map(Duration::from_nanos)
    }

    pub(super) fn duration_since(self, earlier: Self) -> Duration {
        self.checked_duration_since(earlier).unwrap_or_default()
    }

    pub(super) fn checked_sub(self, span: Duration) -> Option<Self> {
        self.0
            .checked_sub(u64::try_from(span.as_nanos()).ok()?)
            .map(Self)
    }

    pub(super) fn elapsed(self) -> Duration {
        Self::now().duration_since(self)
    }
}

impl Add<Duration> for Moment {
    type Output = Self;

    fn add(self, span: Duration) -> Self {
        Self(
            self.0
                .saturating_add(u64::try_from(span.as_nanos()).unwrap_or(u64::MAX)),
        )
    }
}

impl std::ops::AddAssign<Duration> for Moment {
    fn add_assign(&mut self, span: Duration) {
        *self = *self + span;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moments_add_subtract_and_never_go_negative() {
        let start = Moment(1_000);
        let later = start + Duration::from_nanos(500);
        assert_eq!(later.duration_since(start), Duration::from_nanos(500));
        assert_eq!(start.duration_since(later), Duration::ZERO);
        assert_eq!(start.checked_duration_since(later), None);
        assert_eq!(later.checked_sub(Duration::from_nanos(500)), Some(start));
        assert_eq!(start.checked_sub(Duration::from_nanos(1_001)), None);
        assert_eq!(start + Duration::MAX, Moment(u64::MAX));
        assert!(Moment::now().elapsed() < Duration::from_secs(60));
    }
}
