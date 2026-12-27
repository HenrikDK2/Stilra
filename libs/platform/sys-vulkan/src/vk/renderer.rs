//! Static adapters for the device and canvas operations used outside the Vulkan owner.
use super::{Canvas, Device, Paint, QuadPipelines, Uploads};
use std::cell::RefCell;
use std::io::Result;
use std::os::fd::BorrowedFd;
use std::rc::Rc;
use stilra_sys_dmabuf::dmabuf::Udmabuf;
use stilra_sys_vulkan_api::vk::*;

thread_local! {
    static EARLY: RefCell<Option<(u64, Device)>> = const { RefCell::new(None) };
}

impl RenderDevice for Device {
    #[inline]
    fn open_with_profile_wait(node: u64, probes: bool) -> Result<Self> {
        Self::open_with_profile_wait(node, probes)
    }

    #[inline]
    fn park(self, node: u64) {
        EARLY.with_borrow_mut(|early| *early = Some((node, self)));
    }

    #[inline]
    fn take(node: u64) -> Option<Self> {
        EARLY.with_borrow_mut(|early| match early.take() {
            Some((parked, device)) if parked == node => Some(device),
            other => {
                *early = other;
                None
            }
        })
    }

    #[inline]
    fn discard() {
        EARLY.with_borrow_mut(|early| *early = None);
    }

    #[inline]
    fn global_priority(&self) -> GlobalPriority {
        self.global_priority()
    }

    #[inline]
    fn name(&self) -> &str {
        self.name()
    }

    #[inline]
    fn driver(&self) -> &str {
        self.driver()
    }

    #[inline]
    fn loader(&self) -> &str {
        self.loader()
    }
}

impl RenderCanvas for Canvas {
    type Device = Device;
    type Pipelines = QuadPipelines;
    #[inline]
    fn pipelines(
        device: Rc<Self::Device>,
        profile: Option<fn(PipelineTiming)>,
    ) -> Result<Self::Pipelines> {
        if let Some(report) = profile {
            super::profile_pipelines(0, report, || QuadPipelines::new(device))
        } else {
            QuadPipelines::new(device)
        }
    }

    #[inline]
    fn new(graphics: Rc<Self::Pipelines>, width: u32, height: u32) -> Result<Self> {
        Self::new(graphics, width, height)
    }

    #[inline]
    fn device(&self) -> &Rc<Self::Device> {
        self.device()
    }

    #[inline]
    fn probe_shm_source(&self, device: &Udmabuf) -> std::result::Result<(), ProbeFailure> {
        self.probe_shm_source(device)
    }

    #[inline]
    fn memory(&self) -> CanvasMemory {
        self.memory()
    }

    #[inline]
    fn effect_cache_memory(&self) -> impl Iterator<Item = (u32, (u32, u32), usize)> + '_ {
        self.effect_cache_memory()
    }

    #[inline]
    fn texture_memory(&self) -> impl Iterator<Item = TextureMemory> + '_ {
        self.texture_memory()
    }

    #[inline]
    fn heap_memory(&self) -> impl Iterator<Item = HeapMemory> {
        self.heap_memory()
    }

    #[inline]
    fn tagged_memory() -> [(Category, usize); Category::ALL.len()] {
        super::tagged_memory()
    }

    #[inline]
    fn frame(&self) -> u64 {
        self.frame()
    }

    #[inline]
    fn reap_completed(&mut self) -> Result<()> {
        self.reap_completed()
    }

    #[inline]
    fn client_wait_ns(&self) -> Option<u64> {
        self.client_wait_ns()
    }

    #[inline]
    fn release_unused_upload(&mut self) {
        self.release_unused_upload()
    }

    #[inline]
    fn size(&self) -> (u32, u32) {
        self.size()
    }

    #[inline]
    fn captured_output(&self) -> Result<impl Iterator<Item = (Area, &[u8])>> {
        self.captured_output()
    }

    #[inline]
    fn captured_codes(&self) -> Result<Option<(Area, &[u8])>> {
        self.captured_codes()
    }

    #[inline]
    fn mirror(&self) -> Result<Option<&[u8]>> {
        self.mirror()
    }

    #[inline]
    fn gpu_submit_timing(&self) -> Option<GpuSubmitTiming> {
        self.gpu_submit_timing()
    }

    #[inline]
    fn gpu_timings(&mut self, report: impl FnMut(GpuTiming)) {
        self.gpu_timings(report)
    }

    #[inline]
    fn gpu_dependencies(&mut self, report: impl FnMut(u32, u32, u64, Option<u64>)) {
        self.gpu_dependencies(report)
    }

    #[inline]
    fn fence_signal_ns(fd: BorrowedFd<'_>) -> Option<u64> {
        super::fence_signal_ns(fd)
    }

    #[inline]
    fn idle_upload_deadline(&self, deadline: u64) -> Option<u64> {
        self.idle_upload_deadline(deadline)
    }

    #[inline]
    fn trim_idle_uploads(&mut self, retry_ns: u64) -> Result<Option<u64>> {
        self.trim_idle_uploads(retry_ns)
    }
}

impl CaptureUploads for Uploads<'_> {
    #[inline]
    fn has_capture_storage(&self) -> bool {
        self.has_capture_storage()
    }

    #[inline]
    fn capture_copy_count(&self) -> usize {
        self.capture_copy_count()
    }

    #[inline]
    fn capture_output(
        &mut self,
        planes: CapturePlanes,
        damage: Option<Area>,
        regions: impl Iterator<Item = Area>,
    ) -> Result<Option<Area>> {
        self.capture_output(planes, damage, regions)
    }

    #[inline]
    fn mirror_output(
        &mut self,
        codes: bool,
        regions: impl Iterator<Item = Area>,
    ) -> Result<&[Area]> {
        self.mirror_output(codes, regions)
    }
}

impl ProbePaint for Paint<'_> {
    #[inline]
    fn gpu_boundary(&mut self, stage: &'static str, surface: u32) {
        self.gpu_boundary(stage, surface)
    }

    #[inline]
    fn fill(&mut self, area: Area, rgba: [f32; 4]) -> Result<()> {
        self.fill(area, rgba)
    }
}
