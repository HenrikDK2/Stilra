use super::{Canvas, Paint, Uploads};
pub use stilra_sys_vulkan_device::timestamps::SubmitDiagnostics;
pub use stilra_sys_vulkan_device::timestamps::{GpuSubmitTiming, GpuTiming};

impl Canvas {
    /// Time fence readiness, CPU submission and fence export for the next frame.
    #[inline]
    pub fn start_submission_timing(&mut self) {
        self.slot.timing = Some(SubmitDiagnostics::default());
    }

    /// Stop timing and, if export was reached, return the fence check duration
    /// and the monotonic times before submission and before export, all in ns.
    #[inline]
    pub fn take_submission_timing(&mut self) -> Option<(u64, u64, u64)> {
        let timing = self.slot.timing.take()?;
        let boundaries = (timing.fence_check_ns, timing.submit_ns, timing.export_ns);

        (timing.export_ns != 0).then_some(boundaries)
    }

    /// Configure GPU measurements for the next command recording.
    #[inline]
    pub fn profile_gpu(&mut self, enabled: bool) {
        self.slot.profile_gpu(enabled);
    }

    /// Read ready intervals after a completion notification without waiting for the GPU.
    #[inline]
    pub fn gpu_timings(&mut self, report: impl FnMut(GpuTiming)) {
        self.slot.gpu_timings(report);
    }

    /// Host timing for the last submitted frame if detailed measurement was active.
    #[inline]
    pub fn gpu_submit_timing(&self) -> Option<GpuSubmitTiming> {
        self.slot.gpu_submit_timing()
    }

    /// Also measure host submission and retain pending dependency fences for inspection.
    #[inline]
    pub fn profile_gpu_jobs(&mut self, enabled: bool) {
        self.dmabufs.profile = enabled;
        self.slot.profile_gpu_jobs(enabled);
    }
}

impl Uploads<'_> {
    /// End the current measured GPU interval at this position in the command stream.
    #[inline]
    pub fn gpu_boundary(&mut self, stage: &'static str) {
        self.canvas.slot.gpu_boundary(stage);
    }

    /// End an upload interval attributable to a surface.
    #[inline]
    pub fn gpu_upload_boundary(&mut self, surface: u32) {
        let stage = if surface == 0 {
            "gpu-upload"
        } else {
            "gpu-upload-surface"
        };
        self.canvas.slot.gpu_surface_boundary(stage, surface);
    }
}

impl Paint<'_> {
    /// End a scene interval, optionally attributing it to a surface.
    #[inline]
    pub fn gpu_boundary(&mut self, stage: &'static str, surface: u32) {
        self.canvas.slot.gpu_surface_boundary(stage, surface);
    }
}
