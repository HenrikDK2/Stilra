//! Data exchanged with the compositor, KMS scanout and the surface profiler.

pub use crate::values::*;
use std::io::Result;
use std::os::fd::{BorrowedFd, OwnedFd};
use std::rc::Rc;
use stilra_sys_dmabuf::dmabuf::Udmabuf;

/// Largest surface texture edge accepted, in pixels.
pub const MAX_TEXTURE_EDGE: u32 = 8192;

/// One exported swapchain image: what `DRM_IOCTL_MODE_ADDFB2` needs.
pub struct ScanoutImage {
    pub fd: OwnedFd,
    pub width: u32,
    pub height: u32,
    /// The modifier the driver picked among the allowed ones.
    pub modifier: u64,
    /// `(offset, pitch)` of each memory plane, first plane first; all in `fd`.
    pub planes: Vec<(u32, u32)>,
}

/// What the commits of one texture reserved since the stats were last taken.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CommitStats {
    pub bytes: u64,
    pub rects: u64,
    /// Reservations served by an idle pooled buffer.
    pub pool_hits: u64,
    /// Reservations that allocated a new staging buffer.
    pub pool_misses: u64,
    /// Bytes copied on the GPU straight from pinned client pages, with no staging.
    pub pinned_bytes: u64,
}

/// Y'CbCr to R'G'B' matrix.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum YcbcrModel {
    Bt601,
    Bt709,
    Bt2020,
}

/// Position of chroma samples along one axis, relative to luma samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChromaSite {
    /// On the even luma sample.
    CositedEven,
    /// Halfway between two luma samples.
    Midpoint,
}

/// How the renderer converts a Y'CbCr image to R'G'B' when sampling it.
///
/// ```text
/// use stilra_sys_vulkan_api::vk::{ChromaSite, Ycbcr, YcbcrModel};
///
/// let video = Ycbcr {
///     model: YcbcrModel::Bt709,
///     full_range: false,
///     x_site: ChromaSite::CositedEven,
///     y_site: ChromaSite::Midpoint,
/// };
/// assert_ne!(video, Ycbcr { full_range: true, ..video });
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Ycbcr {
    pub model: YcbcrModel,
    /// Full-range samples; otherwise ITU narrow (limited) range.
    pub full_range: bool,
    pub x_site: ChromaSite,
    pub y_site: ChromaSite,
}

/// An event-loop staging pool. Only the borrowed target crosses to the copy
/// thread. The owner keeps the detached rows until cancellation or completion.
pub trait CopyPool: 'static {
    type Rows;
    type Target: Send + 'static;

    fn commit_detach(&mut self, surface: u32, len: usize) -> std::io::Result<Self::Rows>;
    fn commit_return(&mut self, surface: u32, rows: Self::Rows);
    fn reserved_bytes(rows: &Self::Rows) -> usize;
    fn target(rows: &mut Self::Rows) -> Option<Self::Target>;
    fn target_len(target: &Self::Target) -> usize;
    fn target_bytes(target: &mut Self::Target) -> &mut [u8];
}

/// The startup device can be parked once while the compositor drops privileges.
pub trait RenderDevice: Sized {
    fn open_with_profile_wait(node: u64, probes: bool) -> Result<Self>;
    fn park(self, node: u64);
    fn take(node: u64) -> Option<Self>;
    fn discard();
    fn global_priority(&self) -> GlobalPriority;
    fn name(&self) -> &str;
    fn driver(&self) -> &str;
    fn loader(&self) -> &str;
}

/// One statically selected canvas. Its creator owns the graphics and device lifetimes.
pub trait RenderCanvas: Sized {
    type Device: RenderDevice;
    type Pipelines;
    fn pipelines(
        device: Rc<Self::Device>,
        profile: Option<fn(PipelineTiming)>,
    ) -> Result<Self::Pipelines>;
    fn new(graphics: Rc<Self::Pipelines>, width: u32, height: u32) -> Result<Self>;
    fn device(&self) -> &Rc<Self::Device>;
    fn probe_shm_source(&self, device: &Udmabuf) -> std::result::Result<(), ProbeFailure>;
    fn memory(&self) -> CanvasMemory;
    fn effect_cache_memory(&self) -> impl Iterator<Item = (u32, (u32, u32), usize)> + '_;
    fn texture_memory(&self) -> impl Iterator<Item = TextureMemory> + '_;
    fn heap_memory(&self) -> impl Iterator<Item = HeapMemory>;
    fn tagged_memory() -> [(Category, usize); Category::ALL.len()];
    fn frame(&self) -> u64;
    fn reap_completed(&mut self) -> Result<()>;
    fn client_wait_ns(&self) -> Option<u64>;
    fn release_unused_upload(&mut self);
    fn size(&self) -> (u32, u32);
    fn captured_output(&self) -> Result<impl Iterator<Item = (Area, &[u8])>>;
    fn captured_codes(&self) -> Result<Option<(Area, &[u8])>>;
    fn mirror(&self) -> Result<Option<&[u8]>>;
    fn gpu_submit_timing(&self) -> Option<GpuSubmitTiming>;
    fn gpu_timings(&mut self, report: impl FnMut(GpuTiming));
    fn gpu_dependencies(&mut self, report: impl FnMut(u32, u32, u64, Option<u64>));
    fn fence_signal_ns(fd: BorrowedFd<'_>) -> Option<u64>;
    fn idle_upload_deadline(&self, deadline: u64) -> Option<u64>;
    fn trim_idle_uploads(&mut self, retry_ns: u64) -> Result<Option<u64>>;
}

/// Readback plans for a single upload pass.
pub trait CaptureUploads: Sized {
    fn has_capture_storage(&self) -> bool;
    fn capture_copy_count(&self) -> usize;
    fn capture_output(
        &mut self,
        planes: CapturePlanes,
        damage: Option<Area>,
        regions: impl Iterator<Item = Area>,
    ) -> Result<Option<Area>>;
    fn mirror_output(
        &mut self,
        codes: bool,
        regions: impl Iterator<Item = Area>,
    ) -> Result<&[Area]>;
}

/// Paint operations needed by the diagnostic backdrop probe.
pub trait ProbePaint: Sized {
    fn gpu_boundary(&mut self, stage: &'static str, surface: u32);
    fn fill(&mut self, area: Area, rgba: [f32; 4]) -> Result<()>;
}
