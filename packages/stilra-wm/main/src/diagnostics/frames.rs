use std::cell::Cell;

use crate::State;
use stilra_sys::time::monotonic_ns;

const WINDOW_NS: u64 = 10_000_000_000;

pub(crate) struct Frames {
    deadline: u64,
    buckets: [u32; 64],
    count: u32,
    worst_ns: u64,
    worst_vulkan: Option<VulkanStages>,
    surface_cost: Cell<Option<SurfaceCost>>,
    sampled: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct VulkanStages {
    pub upload: u64,
    pub blur: u64,
    pub draw: u64,
    pub submit: u64,
    pub fence_export: u64,
    pub wait: u64,
}

#[derive(Clone, Copy)]
struct SurfaceCost {
    id: u32,
    elapsed_ns: u64,
}

pub(crate) struct SurfaceTimer<'a> {
    cost: &'a Cell<Option<SurfaceCost>>,
    id: u32,
    started: u64,
}

impl Drop for SurfaceTimer<'_> {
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
    pub(crate) fn start(presentation_clock: bool) -> Option<u64> {
        (presentation_clock && stilra_log::enabled(stilra_log::Level::Warn, "frame"))
            .then(monotonic_ns)
    }

    pub(crate) fn time_surface(&self, id: u32) -> Option<SurfaceTimer<'_>> {
        (self.deadline != 0 && !self.sampled).then(|| SurfaceTimer {
            cost: &self.surface_cost,
            id,
            started: monotonic_ns(),
        })
    }

    pub(super) fn deadline(&self) -> Option<u64> {
        (self.deadline != 0).then_some(self.deadline)
    }

    pub(super) fn expire(&mut self, now: u64) {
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

    pub(crate) fn report(&mut self) {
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
}

impl State {
    pub(crate) fn log_compose(&mut self, start: Option<u64>) {
        let Some(start) = start else {
            return;
        };

        self.record_compose(start, monotonic_ns(), None);
    }

    pub(crate) fn record_compose(&mut self, start: u64, now: u64, stages: Option<VulkanStages>) {
        let elapsed = now.saturating_sub(start);
        let refresh = self
            .outputs
            .iter()
            .map(|o| o.refresh_mhz)
            .max()
            .unwrap_or(0);
        let budget = 1_000_000_000_000 / refresh.max(1) as u64;
        let frames = &mut self.diagnostics.frames;
        frames.sampled |= frames.surface_cost.get().is_some();

        if elapsed <= budget {
            return;
        }

        if frames.deadline == 0 {
            frames.deadline = now + WINDOW_NS;
            self.diagnostics.mapping.reschedule();
        }

        let micros = (elapsed / 1000).max(1);
        frames.buckets[micros.ilog2() as usize] += 1;
        frames.count += 1;

        if elapsed > frames.worst_ns {
            frames.worst_ns = elapsed;
            frames.worst_vulkan = stages;
        }
    }
}
