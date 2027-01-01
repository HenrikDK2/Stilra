//! Compose times over the refresh budget, reported in ten-second windows. No `State`.

use std::cell::Cell;

use stilra_sys::time::monotonic_ns;
pub use wm_trace_model::VulkanStages;

const WINDOW_NS: u64 = 10_000_000_000;

pub struct Frames {
    deadline: u64,
    buckets: [u32; 64],
    count: u32,
    worst_ns: u64,
    worst_vulkan: Option<VulkanStages>,
    surface_cost: Cell<Option<SurfaceCost>>,
    sampled: bool,
}

#[derive(Clone, Copy)]
struct SurfaceCost {
    id: u32,
    elapsed_ns: u64,
}

pub struct SurfaceTimer<'a> {
    cost: &'a Cell<Option<SurfaceCost>>,
    id: u32,
    started: u64,
}

impl Drop for SurfaceTimer<'_> {
    #[inline]
    fn drop(&mut self) {
        let elapsed_ns = monotonic_ns().saturating_sub(self.started);

        if self
            .cost
            .get()
            .is_none_or(|cost| elapsed_ns > cost.elapsed_ns)
        {
            self.cost.set(Some(SurfaceCost {
                id: self.id,
                elapsed_ns,
            }));
        }
    }
}

impl Default for Frames {
    fn default() -> Self {
        Self {
            deadline: 0,
            buckets: [0; 64],
            count: 0,
            worst_ns: 0,
            worst_vulkan: None,
            surface_cost: Cell::new(None),
            sampled: false,
        }
    }
}

impl Frames {
    #[must_use]
    pub fn start(presentation_clock: bool) -> Option<u64> {
        (presentation_clock && stilra_log::enabled(stilra_log::Level::Warn, "frame"))
            .then(monotonic_ns)
    }

    #[inline]
    #[must_use]
    pub fn time_surface(&self, id: u32) -> Option<SurfaceTimer<'_>> {
        (self.deadline != 0 && !self.sampled).then(|| SurfaceTimer {
            cost: &self.surface_cost,
            id,
            started: monotonic_ns(),
        })
    }

    #[must_use]
    pub fn deadline(&self) -> Option<u64> {
        (self.deadline != 0).then_some(self.deadline)
    }

    pub fn expire(&mut self, now: u64) {
        if self.deadline().is_some_and(|deadline| deadline <= now) {
            self.report();
        }
    }

    fn percentile_us(&self, percentile: u64) -> u64 {
        let rank = (u64::from(self.count) * percentile).div_ceil(100);
        let mut total = 0;

        for (index, count) in self.buckets.iter().enumerate() {
            total += u64::from(*count);

            if total >= rank {
                return (1u64 << index).saturating_mul(2).saturating_sub(1);
            }
        }

        0
    }

    pub fn report(&mut self) {
        if self.count > 0 {
            let surface = self.surface_cost.get();
            stilra_log::warn!(
                "frame",
                slow_frames = self.count,
                p50_us = self.percentile_us(50),
                p99_us = self.percentile_us(99),
                worst_us = self.worst_ns / 1000,
                upload_us = self.worst_vulkan.map(|stage| stage.upload / 1000),
                blur_us = self.worst_vulkan.map(|stage| stage.blur / 1000),
                draw_us = self.worst_vulkan.map(|stage| stage.draw / 1000),
                submit_us = self.worst_vulkan.map(|stage| stage.submit / 1000),
                fence_export_us = self.worst_vulkan.map(|stage| stage.fence_export / 1000),
                wait_us = self.worst_vulkan.map(|stage| stage.wait / 1000),
                worst_surface = surface.map(|cost| cost.id),
                worst_surface_paint_us = surface.map(|cost| cost.elapsed_ns / 1000),
                "compose time exceeded refresh budget"
            );
            *self = Self::default();
        }
    }

    /// Counts one composed frame against `budget`. Returns whether this opened a report
    /// window, whose deadline the caller has to schedule.
    #[inline]
    pub fn record(
        &mut self,
        now: u64,
        elapsed: u64,
        budget: u64,
        stages: Option<VulkanStages>,
    ) -> bool {
        self.sampled |= self.surface_cost.get().is_some();

        if elapsed <= budget {
            return false;
        }

        let opened = self.deadline == 0;

        if opened {
            self.deadline = now + WINDOW_NS;
        }

        let micros = (elapsed / 1000).max(1);
        self.buckets[micros.ilog2() as usize] += 1;
        self.count += 1;

        if elapsed > self.worst_ns {
            self.worst_ns = elapsed;
            self.worst_vulkan = stages;
        }

        opened
    }
}
