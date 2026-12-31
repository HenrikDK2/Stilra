use super::{FENCE_TIMEOUT_NS, VK_SUCCESS, VK_TIMEOUT};

/// Fence wait bound that shrinks after a timeout and recovers on progress.
#[derive(Default)]
pub(super) struct FenceBudget(std::cell::Cell<bool>);

impl FenceBudget {
    /// Wait bound after a timeout: enough for the compositor's own short
    /// submissions, too short to stall the main thread again.
    const WEDGED_TIMEOUT_NS: u64 = 20_000_000;

    #[inline]
    pub(super) fn timeout(&self) -> u64 {
        if self.0.get() {
            Self::WEDGED_TIMEOUT_NS
        } else {
            FENCE_TIMEOUT_NS
        }
    }

    /// A timeout shrinks the bound; any signalled fence restores it.
    #[inline]
    pub(super) fn record(&self, code: i32) {
        match code {
            VK_TIMEOUT => self.0.set(true),
            VK_SUCCESS => self.0.set(false),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeout_shrinks_the_bound_until_a_fence_signals() {
        let budget = FenceBudget::default();
        assert_eq!(budget.timeout(), FENCE_TIMEOUT_NS);

        budget.record(VK_TIMEOUT);
        assert_eq!(budget.timeout(), FenceBudget::WEDGED_TIMEOUT_NS);

        budget.record(VK_TIMEOUT);
        assert_eq!(budget.timeout(), FenceBudget::WEDGED_TIMEOUT_NS);

        budget.record(VK_SUCCESS);
        assert_eq!(budget.timeout(), FENCE_TIMEOUT_NS);
    }
}
