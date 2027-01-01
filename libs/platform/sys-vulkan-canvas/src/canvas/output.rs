//! Output targets, screens, shared-memory sources and timing of a canvas.

use super::*;

/// Fence check duration, then the times before submission and before export, in ns.
type SubmissionTiming = (u64, u64, u64);

impl Canvas {
    /// Rebuilds size-dependent resources when a nested window changes size.
    #[inline]
    pub fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        self.0.resize(width, height)
    }

    /// Replaces the output target with `count` exportable images of `format`, each
    /// with a modifier from `allowed` (the scanout plane's modifiers for the format;
    /// `None` allows every exportable one). Textures stay; the first frame into each
    /// image must repaint the whole output.
    ///
    /// Images are released to the foreign queue family after every frame, so KMS may
    /// scan them out while the next frame renders into another one.
    #[inline]
    pub fn make_scanout(
        &mut self,
        format: Format,
        allowed: Option<&[u64]>,
        count: usize,
    ) -> Result<()> {
        self.0.make_scanout(format, allowed, count)
    }

    /// Appends one more exportable image of `format` to a scanout swapchain; its first
    /// frame repaints the whole output. Returns the new image's index.
    #[inline]
    pub fn grow_scanout(&mut self, format: Format, allowed: Option<&[u64]>) -> Result<usize> {
        self.0.grow_scanout(format, allowed)
    }

    /// Frees the last swapchain image when the caller knows KMS no longer shows it and
    /// at least `keep` images remain. Returns whether one was freed.
    #[inline]
    pub fn shrink_scanout(&mut self, keep: usize) -> bool {
        self.0.shrink_scanout(keep)
    }

    /// Swapchain images; zero for a single headless target.
    #[inline]
    pub fn targets(&self) -> usize {
        self.0.targets()
    }

    /// Renders the next frame into image `index`. Its previous contents stay: the frame
    /// must repaint everything that changed since that image was last rendered.
    #[inline]
    pub fn select(&mut self, index: usize) {
        self.0.select(index)
    }

    /// Exports image `index` with its modifier and memory plane layout.
    #[inline]
    pub fn export(&self, index: usize) -> Result<ScanoutImage> {
        self.0.export(index)
    }

    /// Images for the monitor that shows `area` of the desktop.
    #[inline]
    pub fn new_screen(&self, area: Area) -> Result<Screen> {
        self.0.new_screen(area)
    }

    /// Exchanges the current images with those of `screen`. Call between frames; the last
    /// one may still run.
    #[inline]
    pub fn swap_screen(&mut self, screen: &mut Screen) {
        self.0.swap_screen(screen)
    }

    /// Frees the images of a monitor that is gone, once no frame uses them.
    #[inline]
    pub fn drop_screen(&self, screen: Screen) -> Result<()> {
        self.0.drop_screen(screen)
    }

    /// Copies a pattern from a fresh udmabuf into a texture of a scratch canvas on
    /// this canvas's device and compares the readback.
    #[inline]
    pub fn probe_shm_source(&self, device: &Udmabuf) -> std::result::Result<(), ProbeFailure> {
        self.0.probe_shm_source(device)
    }

    /// Imports `len` bytes of `dmabuf` as a transfer source. Fails when the device
    /// cannot import dma-bufs into buffers; callers then copy on the CPU.
    #[inline]
    pub fn import_shm_source(&self, dmabuf: BorrowedFd<'_>, len: u64) -> Result<ShmSource> {
        self.0.import_shm_source(dmabuf, len)
    }

    /// [`Self::import_shm_source`] naming the failing step and its errno.
    #[inline]
    pub fn import_shm_step(
        &self,
        dmabuf: BorrowedFd<'_>,
        len: u64,
    ) -> std::result::Result<ShmSource, ShmFailure> {
        self.0.import_shm_step(dmabuf, len)
    }

    /// Time fence readiness, CPU submission and fence export for the next frame.
    #[inline]
    pub fn start_submission_timing(&mut self) {
        self.0.start_submission_timing()
    }

    /// Stop timing and, if export was reached, return the fence check duration
    /// and the monotonic times before submission and before export, all in ns.
    #[inline]
    pub fn take_submission_timing(&mut self) -> Option<SubmissionTiming> {
        self.0.take_submission_timing()
    }

    /// Configure GPU measurements for the next command recording.
    #[inline]
    pub fn profile_gpu(&mut self, enabled: bool) {
        self.0.profile_gpu(enabled)
    }

    /// Read ready intervals after a completion notification without waiting for the GPU.
    #[inline]
    pub fn gpu_timings(&mut self, report: impl FnMut(GpuTiming)) {
        self.0.gpu_timings(report)
    }

    /// Host timing for the last submitted frame if detailed measurement was active.
    #[inline]
    pub fn gpu_submit_timing(&self) -> Option<GpuSubmitTiming> {
        self.0.gpu_submit_timing()
    }

    /// Also measure host submission and retain pending dependency fences for inspection.
    #[inline]
    pub fn profile_gpu_jobs(&mut self, enabled: bool) {
        self.0.profile_gpu_jobs(enabled)
    }

    /// Whether upload or effect scratch storage exceeds the retained budget.
    #[inline]
    pub fn has_transient_uploads(&self) -> bool {
        self.0.has_transient_uploads()
    }

    /// After reaping the frame, use the short deadline only for storage a trim
    /// can release. Commit spares have their own, longer reuse window.
    #[inline]
    pub fn idle_upload_deadline(&self, short: u64) -> Option<u64> {
        self.0.idle_upload_deadline(short)
    }

    /// Release excess staging and idle effect images once the queue has finished
    /// using them. `Some(ns)` asks for another call that much later: the queue is
    /// busy, or a commit spare is still inside its retention.
    #[inline]
    pub fn trim_idle_uploads(&mut self, retry_ns: u64) -> Result<Option<u64>> {
        self.0.trim_idle_uploads(retry_ns)
    }

    /// After a KMS flip or headless completion, unmap one stale upload chunk
    /// that neither the previous nor the submitted frame needs.
    #[inline]
    pub fn release_unused_upload(&mut self) {
        self.0.release_unused_upload()
    }
}
