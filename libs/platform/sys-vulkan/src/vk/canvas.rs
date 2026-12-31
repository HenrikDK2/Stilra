use super::commit_pool::CommitCopies;
use super::constants::{
    VK_ACCESS_MEMORY_READ_BIT, VK_ACCESS_MEMORY_WRITE_BIT, VK_IMAGE_LAYOUT_UNDEFINED,
    VK_QUEUE_FAMILY_IGNORED, VK_SUBPASS_CONTENTS_INLINE,
};
use super::dmabuf_frame::DmabufFrame;
use super::effect_pool::EffectImages;
use super::ffi::*;
use super::host_pixels::HostPixels;
use super::output_stage::OutputStage;
use super::readback::Readback;
use super::staging::UploadRing;
use super::submission::Submission;
use super::texture::{Texture, color_range, record_image_barrier};
use stilra_sys_vulkan_device::lease::Lease;

use super::upload::Uploads;
use super::ycbcr::{Ycbcr, YcbcrPipelines};
use super::{Format, OutputTarget, QuadPipelines};
use std::collections::HashMap;
use std::io::{Error, Result};
use std::os::fd::{AsFd, OwnedFd};
use std::rc::Rc;

mod bind;
mod fill;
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
    pub(super) slot: Submission,
    pub(super) lease: Lease,
    pub(super) graphics: Rc<QuadPipelines>,
    /// Output pixel dimensions of the current screen.
    pub(super) extent: Extent2D,
    /// Desktop coordinate of the target's top-left pixel; nonzero on a second monitor.
    pub(super) origin: (i32, i32),
    /// Lazy private BGRA8 attachment or active SDR scanout image (`chain[current]`).
    /// `None` until the first SDR draw pass, and dropped in HDR (`XR30` / unified HDR scene).
    pub(super) target: Option<OutputTarget>,
    pub(super) effects: EffectImages,
    /// Scanout swapchain: the other targets, by index; `target` is `chain[current]`,
    /// whose slot is empty. Empty for a single headless target.
    pub(super) chain: Vec<Option<OutputTarget>>,
    /// HDR exports rotate independently of the SDR scene attachment.
    pub(super) pq_chain: Vec<OutputTarget>,
    pub(super) current: usize,
    /// Advances only after the previous recording has been reset.
    pub(super) recording: u64,
    pub(super) textures: HashMap<u32, Rc<Texture>>,
    /// Replaced textures kept alive until the in-flight command completes.
    pub(super) retired: Vec<Rc<Texture>>,
    /// Surface pixel pages imported as upload sources, by texture id.
    pub(super) pixels: HashMap<u32, HostPixels>,
    /// Replaced imports kept alive until the in-flight command completes.
    pub(super) retired_pixels: Vec<HostPixels>,
    /// Client shm sources this frame copied from, kept until its command completes.
    pub(super) retired_sources: Vec<super::shm_source::ShmSource>,
    /// Client dma-bufs the frame samples in place, kept until it completes.
    pub(super) dmabufs: DmabufFrame,
    pub(super) uploads: UploadRing,
    /// Commit-time copies waiting for their texture upload.
    pub(super) commits: CommitCopies,
    /// Texture ids created by a frame that was never submitted; removed on
    /// the next `uploads` call.
    pub(super) created: Vec<u32>,
    /// Y'CbCr pipelines per (format, modifier, conversion), created on first use.
    pub(super) ycbcr: std::cell::RefCell<Vec<(YcbcrKey, Rc<YcbcrPipelines>)>>,
    /// Light and PQ images of the HDR output stage, made by its first frame.
    pub(super) hdr: Option<OutputStage>,
    /// Code pass recorded this frame, including whether it drew directly.
    pub(super) direct_codes: Option<bool>,
    pub(super) sdr: Option<super::layers::EffectImage>,
    pub(super) capture: Readback,
    /// This recording paints the SDR scene image for tuning or the light pass.
    pub(super) scene_pass: bool,
    /// SDR tuning the light pass runs after its code pass.
    pub(super) tune: super::sdr::Tune,
    /// Displayed-frame mirror for CPU scanout buffers, and SDR display sprites.
    pub(super) mirror: super::mirror::Mirror,
    /// Ten-bit PQ copies of sampled surfaces for host readers (`Uploads::read_pq`).
    pub(super) pq_reads: super::pq_read::PqReads,
    /// Target layout recorded in the current command buffer, committed on submit.
    pub(super) pending_layout: Option<super::target::Layout>,
    /// PQ swapchain layout recorded in the current command buffer, committed on submit.
    pub(super) pending_pq_layout: Option<(usize, super::target::Layout)>,
    /// Active unified Gamma 2.2 HDR scene parameters for this frame's layers and draws.
    pub(super) hdr_params: Option<super::HdrSceneParams>,
    /// This recording paints into the unified 10-bpc Gamma 2.2 HDR scene image.
    pub(super) hdr_scene_pass: bool,
    /// This recording converted `hdr_scene` into the lazy BGRA8 `sdr_capture` image.
    pub(super) hdr_sdr_captured: bool,
}

pub(super) use resize::validate_extent;

impl Canvas {
    /// The device this canvas renders on, for sharing with other users of the GPU.
    pub fn device(&self) -> &Rc<super::Device> {
        self.graphics.device()
    }

    /// Whether `sim_counters` instrumentation is active on this canvas.
    pub fn sim_counters_active(&self) -> bool {
        self.graphics.instrumented()
    }

    pub fn new(graphics: Rc<QuadPipelines>, width: u32, height: u32) -> Result<Self> {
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
    pub fn texture_counts(&self) -> (usize, usize) {
        (self.textures.len(), self.retired.len())
    }

    /// Confirms the last submitted frame finished on the device. Call after its
    /// sync_file signals: a lost device or failed submission reports
    /// `BrokenPipe` for `VK_ERROR_DEVICE_LOST`, which a signalled fence alone hides.
    pub fn completed(&self) -> Result<()> {
        self.slot.wait()
    }

    /// Whether no submitted frame is still running.
    pub fn idle(&self) -> Result<bool> {
        self.slot.ready()
    }

    /// Counts the frames begun on this canvas.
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
    pub(super) fn remove_texture(&mut self, id: u32) {
        self.retired.extend(
            self.textures
                .remove(&id)
                .filter(|texture| texture.recorded(self.recording)),
        );
    }

    pub(super) fn begin_pass(&mut self) -> Result<Paint<'_>> {
        self.ensure_target()?;
        self.flush_uploads();

        // Serialize preserved attachment data with prior rendering.
        self.enter_attachment();

        let framebuffer = self.target.as_ref().expect("allocated above").framebuffer;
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
    pub(super) fn transition(&self, old_layout: u32, new_layout: u32) {
        let image = self.target.as_ref().expect("SDR target allocated").image;
        self.transition_image(image, old_layout, new_layout);
    }

    pub(super) fn transition_image(&self, image: Handle, old_layout: u32, new_layout: u32) {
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
    pub(super) canvas: &'a mut Canvas,
    /// Output coordinate of attachment pixel (0, 0); nonzero for effect layers.
    pub(super) origin: (i32, i32),
    /// Drawable size from `origin`.
    pub(super) extent: Extent2D,
    pub(super) bound_pipeline: Handle,
    pub(super) bound_layout: Handle,
    pub(super) bound_set: Handle,
    /// Active unified 10-bpc Gamma 2.2 HDR scene parameters, when painting in HDR mode.
    pub(super) hdr_scene: Option<super::HdrSceneParams>,
}

impl Paint<'_> {
    pub fn submit(self) -> Result<OwnedFd> {
        self.canvas.ensure_sdr_pass("submit")?;

        let canvas = self.canvas;

        // SAFETY: begin entered exactly one inline subpass.
        unsafe { (canvas.graphics.functions().end_pass)(canvas.slot.command()) };
        canvas.slot.gpu_boundary("gpu-scene");

        canvas.submit_frame()
    }
}

impl Canvas {
    /// Submits the recorded frame outside any pass; it waits for and then
    /// releases the client dma-bufs it samples.
    pub(super) fn submit_frame(&mut self) -> Result<OwnedFd> {
        self.record_capture();
        self.submit_recorded_frame()
    }

    pub(super) fn submit_recorded_frame(&mut self) -> Result<OwnedFd> {
        let mirrored = self.record_mirror()?;
        if self.direct_codes.is_some() {
            self.release_pq();
        }
        if !self.hdr_scene_pass {
            self.leave_attachment();
        }

        self.dmabufs.release(&self.graphics, self.slot.command());

        let (waits, stages) = self.dmabufs.waits();
        // SAFETY: the producer-fence semaphores imported for this frame only.
        let result = unsafe { self.slot.submit_waiting(waits, stages) };
        if !self.slot.queued() {
            return result;
        }
        if let Some(direct) = self.direct_codes.take() {
            self.hdr.as_mut().expect("encoded frame").submitted(direct);
        }

        if self.hdr_scene_pass {
            self.commit_hdr_scene();
        }

        self.commit_layouts();
        if mirrored {
            self.mirror.ready = true;
        }
        if self.scene_pass {
            self.sdr.as_mut().expect("recorded scene").initialized = true;
        }

        self.effects.submitted();
        self.capture.submitted();
        self.pq_reads.submitted(self.recording);
        self.created.clear();
        let fd = result?;
        self.dmabufs.publish(fd.as_fd())?;

        Ok(fd)
    }
}
