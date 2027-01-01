//! Zero-allocation monotonic slow-operation / stall guard.

/// Times a scoped operation on the monotonic clock and emits an info record
/// plus flight-recorder entry on drop when elapsed time meets or exceeds
/// `threshold_ms`. A slow run is a measurement, not a fault: a busy or
/// software-rendered machine reaches it in normal operation.
///
/// The fast path (elapsed < threshold) performs zero heap allocations.
#[must_use]
pub struct StallGuard {
    category: &'static str,
    op: &'static str,
    threshold_ms: u64,
    start_ns: u64,
}

impl StallGuard {
    /// Start timing `op` under `category`; records on drop if elapsed >= `threshold_ms`.
    #[inline]
    pub fn start(category: &'static str, op: &'static str, threshold_ms: u64) -> Self {
        Self {
            category,
            op,
            threshold_ms,
            start_ns: stilra_sys_runtime::time::monotonic_ns(),
        }
    }

    /// Elapsed time in whole milliseconds since [`Self::start`].
    #[inline]
    pub fn elapsed_ms(&self) -> u64 {
        stilra_sys_runtime::time::monotonic_ns().saturating_sub(self.start_ns) / 1_000_000
    }
}

impl Drop for StallGuard {
    fn drop(&mut self) {
        let duration_ns = stilra_sys_runtime::time::monotonic_ns().saturating_sub(self.start_ns);
        let threshold_ns = self.threshold_ms.saturating_mul(1_000_000);
        if duration_ns < threshold_ns {
            return;
        }

        let elapsed_ms = duration_ns / 1_000_000;
        crate::flight::record(
            self.category,
            self.op,
            elapsed_ms,
            self.threshold_ms,
            "slow operation",
        );
        crate::info!(
            self.category,
            op = self.op,
            elapsed_ms = elapsed_ms,
            threshold_ms = self.threshold_ms,
            "slow operation"
        );
    }
}

#[cfg(test)]
mod tests;
