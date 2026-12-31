use super::commit_pool::CommitCopies;
use super::constants::{
    VK_ACCESS_HOST_READ_BIT, VK_ACCESS_MEMORY_READ_BIT, VK_ACCESS_MEMORY_WRITE_BIT,
    VK_ACCESS_TRANSFER_WRITE_BIT, VK_IMAGE_LAYOUT_UNDEFINED, VK_PIPELINE_STAGE_HOST_BIT,
    VK_PIPELINE_STAGE_TRANSFER_BIT, VK_QUEUE_FAMILY_IGNORED, VK_SUBPASS_CONTENTS_INLINE,
};
use super::dmabuf_frame::DmabufFrame;
use super::effect_pool::EffectImages;
use super::ffi::*;
use super::host_pixels::HostPixels;
use super::output_stage::OutputStage;
use super::readback_state::Readback;
use super::staging::UploadRing;
use super::submission::Submission;
use super::texture::{Texture, color_range, record_image_barrier};

use super::upload::Uploads;
use super::ycbcr::{Ycbcr, YcbcrPipelines};
use super::{Format, OutputTarget, QuadPipelines};
use std::collections::HashMap;
use std::io::{Error, Result};
use std::ptr::null;
use std::rc::Rc;
use stilra_sys_vulkan_device::lease::Lease;

mod bind;
mod resize;
mod retention;
mod setup;

/// Format, modifier and conversion of cached Y'CbCr pipelines.
type YcbcrKey = (Format, u64, (Ycbcr, bool));

pub use stilra_sys_vulkan_api::vk::Area;

/// One output's attachment, command slot and surface textures.
///
/// Fields drop in order: drain the command slot before freeing referenced resources.
pub struct Canvas {
    pub slot: Submission,
    /// The identity its screens are bound to.
    pub(crate) lease: Lease,
    pub graphics: Rc<QuadPipelines>,
    /// Output pixel dimensions of the current screen.
    pub extent: Extent2D,
    /// Desktop coordinate of the target's top-left pixel; nonzero on a second monitor.
    pub origin: (i32, i32),
    /// Lazy private BGRA8 attachment or active SDR scanout image (`chain[current]`).
    /// `None` until the first SDR draw pass, and dropped in HDR (`XR30` / unified HDR scene).
    pub target: Option<OutputTarget>,
    pub effects: EffectImages,
    /// Scanout swapchain: the other targets, by index; `target` is `chain[current]`,
    /// whose slot is empty. Empty for a single headless target.
    pub chain: Vec<Option<OutputTarget>>,
    /// HDR exports rotate independently of the SDR scene attachment.
    pub pq_chain: Vec<OutputTarget>,
    pub current: usize,
    /// Advances only after the previous recording has been reset.
    pub recording: u64,
    pub textures: HashMap<u32, Rc<Texture>>,
    /// Replaced textures kept alive until the in-flight command completes.
    pub retired: Vec<Rc<Texture>>,
    /// Surface pixel pages imported as upload sources, by texture id.
    pub pixels: HashMap<u32, HostPixels>,
    /// Replaced imports kept alive until the in-flight command completes.
    pub retired_pixels: Vec<HostPixels>,
    /// Client shm sources this frame copied from, kept until its command completes.
    pub retired_sources: Vec<super::shm_buffer::ShmSource>,
    /// Client dma-bufs the frame samples in place, kept until it completes.
    pub dmabufs: DmabufFrame,
    pub uploads: UploadRing,
    /// Commit-time copies waiting for their texture upload.
    pub commits: CommitCopies,
    /// Texture ids created by a frame that was never submitted; removed on
    /// the next `uploads` call.
    pub created: Vec<u32>,
    /// Y'CbCr pipelines per (format, modifier, conversion), created on first use.
    pub ycbcr: std::cell::RefCell<Vec<(YcbcrKey, Rc<YcbcrPipelines>)>>,
    /// Light and PQ images of the HDR output stage, made by its first frame.
    pub hdr: Option<OutputStage>,
    /// Code pass recorded this frame, including whether it drew directly.
    pub direct_codes: Option<bool>,
    pub sdr: Option<super::layers::EffectImage>,
    pub capture: Readback,
    /// This recording paints the SDR scene image for tuning or the light pass.
    pub scene_pass: bool,
    /// SDR tuning the light pass runs after its code pass.
    pub tune: super::tune::Tune,
    /// Displayed-frame mirror for CPU scanout buffers, and SDR display sprites.
    pub mirror: super::mirror_state::Mirror,
    /// Ten-bit PQ copies of sampled surfaces for host readers (`Uploads::read_pq`).
    pub pq_reads: super::pq_state::PqReads,
    /// Target layout recorded in the current command buffer, committed on submit.
    pub pending_layout: Option<super::target::Layout>,
    /// PQ swapchain layout recorded in the current command buffer, committed on submit.
    pub pending_pq_layout: Option<(usize, super::target::Layout)>,
    /// Active unified Gamma 2.2 HDR scene parameters for this frame's layers and draws.
    pub hdr_params: Option<super::HdrSceneParams>,
    /// This recording paints into the unified 10-bpc Gamma 2.2 HDR scene image.
    pub hdr_scene_pass: bool,
    /// This recording converted `hdr_scene` into the lazy BGRA8 `sdr_capture` image.
    pub hdr_sdr_captured: bool,
}

pub use resize::validate_extent;

impl Canvas {
    /// The device this canvas renders on, for sharing with other users of the GPU.
    #[inline]
    pub fn device(&self) -> &Rc<super::Device> {
        self.graphics.device()
    }

    /// Whether `sim_counters` instrumentation is active on this canvas.
    #[inline]
    pub fn sim_counters_active(&self) -> bool {
        self.graphics.instrumented()
    }

    /// Unsafe so that safe code never holds this type: its fields and methods expose the
    /// recording state and every resource in-flight frames use.
    /// # Safety
    /// The caller keeps those invariants: no resource a submitted frame still reads is
    /// dropped or replaced, and commands are recorded only while the slot records.
    pub unsafe fn new(graphics: Rc<QuadPipelines>, width: u32, height: u32) -> Result<Self> {
        let extent = validate_extent(width, height)?;

        Ok(Self {
            slot: Submission::new(graphics.clone())?,
            lease: Lease::new(graphics.device()),
            uploads: UploadRing::new(&graphics)?,
            graphics,
            extent,
            origin: (0, 0),
            commits: CommitCopies::default(),
            target: None,
            effects: EffectImages::default(),
            chain: Vec::new(),
            pq_chain: Vec::new(),
            current: 0,
            recording: 0,
            textures: HashMap::new(),
            retired: Vec::new(),
            pixels: HashMap::new(),
            retired_pixels: Vec::new(),
            retired_sources: Vec::new(),
            dmabufs: DmabufFrame::default(),
            created: Vec::new(),
            ycbcr: Default::default(),
            hdr: None,
            direct_codes: None,
            sdr: None,
            capture: Readback::default(),
            scene_pass: false,
            tune: Default::default(),
            mirror: Default::default(),
            pq_reads: Default::default(),
            pending_layout: None,
            pending_pq_layout: None,
            hdr_params: None,
            hdr_scene_pass: false,
            hdr_sdr_captured: false,
        })
    }

    /// Counts cached textures and retired textures held for the in-flight frame.
    #[inline]
    pub fn texture_counts(&self) -> (usize, usize) {
        (self.textures.len(), self.retired.len())
    }

    /// Confirms the last submitted frame finished on the device. Call after its
    /// sync_file signals: a lost device or failed submission reports
    /// `BrokenPipe` for `VK_ERROR_DEVICE_LOST`, which a signalled fence alone hides.
    #[inline]
    pub fn completed(&self) -> Result<()> {
        self.slot.wait()
    }

    /// Whether no submitted frame is still running.
    #[inline]
    pub fn idle(&self) -> Result<bool> {
        self.slot.ready()
    }

    /// Counts the frames begun on this canvas.
    #[inline]
    pub fn frame(&self) -> u64 {
        self.recording
    }

    /// Release resources removed by the last frame once the submission has finished.
    pub fn reap_completed(&mut self) -> Result<()> {
        self.slot.confirm_completion()?;
        self.release_unused_upload();
        self.retired.clear();
        self.retired_pixels.clear();
        self.drop_orphaned_pixels();
        self.retired_sources.clear();
        self.dmabufs.complete();
        self.pq_reads.reap();
        // SAFETY: the slot reaped the frame above.
        unsafe { self.commits.complete() };
        self.effects.reap_completed();
        if self.slot.confirmed() {
            self.evict_idle_hdr();
        }

        // opt-switch: owner=lead since=2026-12-17 hw-only
        if stilra_sys::opt!("vk-pipeline-prebuild") {
            self.graphics.prebuild_step();
        }

        Ok(())
    }

    #[inline]
    pub fn begin(&mut self) -> Result<Paint<'_>> {
        self.uploads()?.paint()
    }

    pub fn uploads(&mut self) -> Result<Uploads<'_>> {
        self.slot.begin()?;
        self.recording = self.recording.wrapping_add(1);
        self.pending_layout = None;
        self.pending_pq_layout = None;
        // SAFETY: `slot.begin` waited for the previous frame.
        unsafe { self.commits.complete() };
        self.capture.rewind();
        self.mirror.rewind();
        self.direct_codes = None;
        self.scene_pass = false;
        self.hdr_params = None;
        self.hdr_scene_pass = false;
        self.hdr_sdr_captured = false;
        // An abandoned first pass never transitioned the scene out of UNDEFINED.
        if self.sdr.as_ref().is_some_and(|scene| !scene.initialized) {
            self.sdr = None;
        }
        self.tune.clear();

        for id in self.created.drain(..) {
            self.textures.remove(&id);
        }

        self.retired.clear();
        self.retired_pixels.clear();
        self.drop_orphaned_pixels();
        self.retired_sources.clear();
        self.dmabufs.rewind();
        self.pq_reads.reap();
        // SAFETY: as above.
        unsafe { self.uploads.rewind() };
        self.commits.stats.end_frame();
        self.effects.rewind();
        self.evict_idle_hdr();

        Ok(Uploads { canvas: self })
    }

    /// Unreferenced textures can be dropped as soon as the current recording
    /// replaces them. Keep anything the command buffer already sampled or wrote.
    #[inline]
    pub fn remove_texture(&mut self, id: u32) {
        self.retired.extend(
            self.textures
                .remove(&id)
                .filter(|texture| texture.recorded(self.recording)),
        );
    }

    pub fn begin_pass(&mut self) -> Result<Paint<'_>> {
        self.ensure_target()?;
        self.flush_uploads();

        // Serialize preserved attachment data with prior rendering.
        self.enter_attachment();

        let framebuffer = self.target.as_ref().expect("allocated above").framebuffer();
        let pass = RenderPassBeginInfo {
            render_pass: self.graphics.pass(),
            framebuffer,
            render_area: Rect2D {
                offset: Offset2D::default(),
                extent: self.extent,
            },
            ..Default::default()
        };

        // SAFETY: render area lies within framebuffer; render pass uses LOAD and no clears.
        unsafe {
            (self.graphics.functions().begin_pass)(
                self.slot.command(),
                &pass,
                VK_SUBPASS_CONTENTS_INLINE,
            )
        };

        let (origin, extent) = (self.origin, self.extent);
        Ok(Paint::new(self, origin, extent))
    }

    /// Records a full memory barrier moving the attachment between layouts.
    #[inline]
    pub fn transition(&self, old_layout: u32, new_layout: u32) {
        let image = self.target.as_ref().expect("SDR target allocated").image();
        // SAFETY: the canvas's own target; callers name the layout it is in.
        unsafe { self.transition_image(image, old_layout, new_layout) };
    }

    /// # Safety
    /// `image` is a live image of this device in `old_layout`, and the slot records
    /// outside a render pass.
    pub unsafe fn transition_image(&self, image: Handle, old_layout: u32, new_layout: u32) {
        let memory_access = VK_ACCESS_MEMORY_READ_BIT | VK_ACCESS_MEMORY_WRITE_BIT;

        let src_access_mask = if old_layout == VK_IMAGE_LAYOUT_UNDEFINED {
            0
        } else {
            memory_access
        };

        let barrier = ImageMemoryBarrier {
            src_access_mask,
            dst_access_mask: memory_access,
            old_layout,
            new_layout,
            src_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
            dst_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
            image,
            subresource_range: color_range(),
            ..Default::default()
        };

        // SAFETY: barriers occur outside render passes on the owning graphics
        // queue, and callers pass the attachment's current layout.
        unsafe { record_image_barrier(&self.graphics, self.slot.command(), &barrier) };
    }
}

/// Recording access to a canvas inside its render pass.
pub struct Paint<'a> {
    pub canvas: &'a mut Canvas,
    /// Output coordinate of attachment pixel (0, 0); nonzero for effect layers.
    pub origin: (i32, i32),
    /// Drawable size from `origin`.
    pub extent: Extent2D,
    pub(crate) bound_pipeline: Handle,
    pub(crate) bound_layout: Handle,
    pub(crate) bound_set: Handle,
    /// Active unified 10-bpc Gamma 2.2 HDR scene parameters, when painting in HDR mode.
    pub hdr_scene: Option<super::HdrSceneParams>,
}

impl Paint<'_> {}
impl Canvas {
    /// Records a barrier making transfer writes visible to host reads.
    pub fn record_host_read_barrier(&self) {
        let host = MemoryBarrier {
            src_access_mask: VK_ACCESS_TRANSFER_WRITE_BIT,
            dst_access_mask: VK_ACCESS_HOST_READ_BIT,
            ..Default::default()
        };

        // SAFETY: transfer writes become visible to host reads after fence
        // completion. One memory barrier, no buffer or image barriers.
        unsafe {
            (self.graphics.functions().barrier)(
                self.slot.command(),
                VK_PIPELINE_STAGE_TRANSFER_BIT,
                VK_PIPELINE_STAGE_HOST_BIT,
                0,
                1,
                &host,
                0,
                null(),
                0,
                null(),
            )
        };
    }
}
