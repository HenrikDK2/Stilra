use std::os::fd::OwnedFd;
use stilra_sys_dmabuf::fence_info::fence_signal_ns;

pub struct Dependency {
    pub surface: u32,
    pub observed_ns: u64,
    pub fence: Option<OwnedFd>,
}

impl super::Canvas {
    /// When the last client write fence this frame waited on signalled; `None`
    /// when none was pending or one is unreadable. Not profiler-gated: pacing.
    /// ```
    /// # fn pace(canvas: &stilra_sys_vulkan_frame::canvas::Canvas) {
    /// println!("{:?}", canvas.client_wait_ns());
    /// # }
    /// ```
    pub fn client_wait_ns(&self) -> Option<u64> {
        use std::os::fd::AsFd;

        self.dmabufs
            .client_waits
            .iter()
            .map(|fd| fence_signal_ns(fd.as_fd()))
            .try_fold(0, |latest: u64, signal| signal.map(|s| latest.max(s)))
            .filter(|latest| *latest != 0)
    }

    /// Drain the observed dependencies of the last submitted frame.
    /// ```
    /// # fn report(canvas: &mut stilra_sys_vulkan_frame::canvas::Canvas) {
    /// canvas.gpu_dependencies(|surface, _, _, signal| println!("{surface}: {signal:?}"));
    /// # }
    /// ```
    pub fn gpu_dependencies(&mut self, mut report: impl FnMut(u32, u32, u64, Option<u64>)) {
        use std::os::fd::AsFd;

        for dependency in self.dmabufs.profile_dependencies.drain(..) {
            report(
                dependency.surface,
                super::external::PRODUCER_FENCE_WAIT_STAGE,
                dependency.observed_ns,
                dependency
                    .fence
                    .as_ref()
                    .and_then(|fd| fence_signal_ns(fd.as_fd())),
            );
        }
    }
}
