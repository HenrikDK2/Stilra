use crate::State;
use stilra_sys::time::monotonic_ns;
pub(crate) use wm_view_model::slow_frames::{Frames, VulkanStages};

/// Diagnostics frames behaviour of the compositor.
pub(crate) trait DiagnosticsFramesState {
    fn log_compose(&mut self, start: Option<u64>);
    fn record_compose(&mut self, start: u64, now: u64, stages: Option<VulkanStages>);
}

impl DiagnosticsFramesState for State {
    fn log_compose(&mut self, start: Option<u64>) {
        let Some(start) = start else {
            return;
        };

        self.record_compose(start, monotonic_ns(), None);
    }

    fn record_compose(&mut self, start: u64, now: u64, stages: Option<VulkanStages>) {
        let elapsed = now.saturating_sub(start);
        let refresh = self
            .outputs
            .iter()
            .map(|o| o.refresh_mhz)
            .max()
            .unwrap_or(0);
        let budget = 1_000_000_000_000 / refresh.max(1) as u64;

        if self.diagnostics.frames.record(now, elapsed, budget, stages) {
            self.diagnostics.mapping.reschedule();
        }
    }
}
