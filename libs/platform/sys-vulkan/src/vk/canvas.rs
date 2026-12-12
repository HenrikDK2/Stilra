use super::ffi::*;
use super::pipelines::{
    FILL_PIPELINE, QUAD_VERTEX_COUNT, VK_PIPELINE_BIND_POINT_GRAPHICS, VK_SHADER_STAGE_FRAGMENT_BIT,
};

use super::commit_pool::CommitCopies;
use super::dmabuf_frame::DmabufFrame;
use super::effect_pool::EffectImages;
use super::host_pixels::HostPixels;
use super::output_stage::OutputStage;
use super::staging::{Staging, UploadRing};
use super::submission::Submission;
use super::texture::{
    Texture, VK_ACCESS_MEMORY_READ_BIT, VK_ACCESS_MEMORY_WRITE_BIT, VK_IMAGE_LAYOUT_UNDEFINED,
    VK_QUEUE_FAMILY_IGNORED, color_range, record_image_barrier,
};

use super::upload::Uploads;
use super::ycbcr::{Ycbcr, YcbcrPipelines};
use super::{Format, OutputTarget, QuadPipelines};
use std::collections::HashMap;
use std::io::{Error, Result};
use std::os::fd::{AsFd, OwnedFd};
use std::rc::Rc;

mod resize;

/// Format, modifier and conversion of cached Y'CbCr pipelines.
type YcbcrKey = (Format, u64, (Ycbcr, bool));

/// `VK_SUBPASS_CONTENTS_INLINE` from vulkan_core.h.
const VK_SUBPASS_CONTENTS_INLINE: u32 = 0;

/// Pixel coordinates. Viewports may extend beyond the output; scissors must be inside.
#[derive(Clone, Copy)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// One output's attachment, command slot and surface textures.
///
/// Fields drop in order: drain the command slot before freeing referenced resources.
pub struct Canvas {
    pub(super) slot: Submission,
    pub(super) target: OutputTarget,
    pub(super) effects: EffectImages,
    /// Scanout swapchain: the other targets, by index; `target` is `chain[current]`,
    /// whose slot is empty. Empty for a single headless target.
    pub(super) chain: Vec<Option<OutputTarget>>,
    /// HDR exports rotate independently of the SDR scene attachment.
    pub(super) pq_chain: Vec<OutputTarget>,
    pub(super) current: usize,
    pub(super) textures: HashMap<u32, Texture>,
    /// Replaced textures kept alive until the in-flight command completes.
    pub(super) retired: Vec<Texture>,
    /// Surface pixel pages imported as upload sources, by texture id.
    pub(super) pixels: HashMap<u32, HostPixels>,
    /// Replaced imports kept alive until the in-flight command completes.
    pub(super) retired_pixels: Vec<HostPixels>,
    /// An import failed; uploads use staging.
    pub(super) host_pixels_failed: bool,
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
    pub(super) sdr: Option<super::layers::EffectImage>,
    pub(super) capture: Option<Staging>,
    /// Region written to the persistent capture mappings by this submission.
    pub(super) capture_area: Option<Area>,
    pub(super) capture_ready: bool,
    pub(super) capture_codes: Option<Staging>,
    pub(super) capture_codes_area: Option<Area>,
    /// Layers copied over the capture readback after the frame copy.
    pub(super) capture_patches: Vec<super::LayerImage>,
    /// The scene pass painted the scene image, which the light pass samples (sdr.rs).
    pub(super) scene_light: bool,
    /// SDR tuning the light pass runs after its code pass.
    pub(super) tune: Option<super::sdr::Tune>,
    /// Displayed-frame mirror for CPU scanout buffers, and SDR display sprites.
    pub(super) mirror: super::mirror::Mirror,
}

impl Canvas {
    /// The device this canvas renders on, for sharing with other users of the GPU.
    pub fn device(&self) -> &Rc<super::Device> {
        &self.target.graphics.device
    }

    pub fn new(graphics: Rc<QuadPipelines>, width: u32, height: u32) -> Result<Self> {
        Ok(Self {
            slot: Submission::new(graphics.clone())?,
            uploads: UploadRing::new(&graphics)?,
            commits: CommitCopies::default(),
            target: OutputTarget::new(graphics, width, height)?,
            effects: EffectImages::default(),
            chain: Vec::new(),
            pq_chain: Vec::new(),
            current: 0,
            textures: HashMap::new(),
            retired: Vec::new(),
            pixels: HashMap::new(),
            retired_pixels: Vec::new(),
            host_pixels_failed: false,
            retired_sources: Vec::new(),
            dmabufs: DmabufFrame::default(),
            created: Vec::new(),
            ycbcr: Default::default(),
            hdr: None,
            sdr: None,
            capture: None,
            capture_area: None,
            capture_ready: false,
            capture_codes: None,
            capture_codes_area: None,
            capture_patches: Vec::new(),
            scene_light: false,
            tune: None,
            mirror: Default::default(),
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

    /// Whether upload storage exceeds the retained budget.
    pub fn has_transient_uploads(&self) -> bool {
        self.uploads.has_transient_chunks() || self.commits.holds_idle()
    }

    /// Release excess staging once the queue has finished using it. `Some(ns)` asks
    /// for another call that much later: the queue is busy, or a commit spare is
    /// still inside its retention.
    pub fn trim_idle_uploads(&mut self, retry_ns: u64) -> Result<Option<u64>> {
        if !self.slot.ready()? {
            return Ok(Some(retry_ns));
        }

        self.uploads.trim_completed();
        self.commits.complete();

        Ok(self.commits.trim(stilra_sys::time::monotonic_ns()))
    }

    /// After a KMS flip or headless completion, unmap one stale upload chunk
    /// that neither the previous nor the submitted frame needs.
    pub fn release_unused_upload(&mut self) {
        self.uploads.release_unused();
    }

    /// Release resources removed by the last frame once the submission has finished.
    pub fn reap_completed(&mut self) -> Result<()> {
        self.slot.confirm_completion()?;
        self.release_unused_upload();
        self.retired.clear();
        self.retired_pixels.clear();
        self.drop_orphaned_pixels();
        self.retired_sources.clear();
        self.commits.complete();
        self.effects.reap_completed();

        Ok(())
    }

    pub fn begin(&mut self) -> Result<Paint<'_>> {
        Ok(self.uploads()?.paint())
    }

    pub fn uploads(&mut self) -> Result<Uploads<'_>> {
        self.slot.begin()?;
        self.commits.complete();
        self.capture_area = None;
        self.capture_ready = false;
        self.capture_codes_area = None;
        self.capture_patches.clear();
        self.scene_light = false;
        self.tune = None;

        for id in self.created.drain(..) {
            self.textures.remove(&id);
        }

        self.retired.clear();
        self.retired_pixels.clear();
        self.drop_orphaned_pixels();
        self.retired_sources.clear();
        self.dmabufs.rewind();
        self.uploads.rewind();
        self.commits.stats.end_frame();
        self.effects.rewind();

        Ok(Uploads { canvas: self })
    }

    pub(super) fn begin_pass(&mut self) -> Paint<'_> {
        self.flush_uploads();

        // Serialize preserved attachment data with prior rendering.
        self.enter_attachment();

        let pass = RenderPassBeginInfo {
            render_pass: self.target.graphics.pass,
            framebuffer: self.target.framebuffer,
            render_area: Rect2D {
                offset: Offset2D::default(),
                extent: self.target.extent,
            },
            ..Default::default()
        };

        // SAFETY: render area lies within framebuffer; render pass uses LOAD and no clears.
        unsafe {
            (self.target.graphics.functions.begin_pass)(
                self.slot.command,
                &pass,
                VK_SUBPASS_CONTENTS_INLINE,
            )
        };

        let extent = self.target.extent;

        Paint {
            canvas: self,
            origin: (0, 0),
            extent,
        }
    }

    /// Records a full memory barrier moving the attachment between layouts.
    pub(super) fn transition(&self, old_layout: u32, new_layout: u32) {
        self.transition_image(self.target.image, old_layout, new_layout);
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
        unsafe { record_image_barrier(&self.target.graphics, self.slot.command, &barrier) };
    }
}

/// Recording access to a canvas inside its render pass.
pub struct Paint<'a> {
    pub(super) canvas: &'a mut Canvas,
    /// Output coordinate of attachment pixel (0, 0); nonzero for effect layers.
    pub(super) origin: (i32, i32),
    /// Drawable size from `origin`.
    pub(super) extent: Extent2D,
}

impl Paint<'_> {
    /// Fills `area` with `rgba`, blended as premultiplied alpha.
    pub fn fill(&mut self, area: Area, rgba: [f32; 4]) -> Result<()> {
        self.set_area(area, area)?;

        let graphics = &self.canvas.target.graphics;
        let functions = &graphics.functions;
        let command = self.canvas.slot.command;
        let push_size = size_of::<[f32; 4]>() as u32;

        // An opaque colour replaces the destination, so blending is skipped.
        let pipeline = if rgba[3] == 1.0 {
            graphics.opaque[FILL_PIPELINE]
        } else {
            graphics.pipelines[FILL_PIPELINE]
        };

        // SAFETY: pass is active, push matches FILL's fragment-stage vec4.
        unsafe {
            (functions.bind_pipeline)(command, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
            (functions.push)(
                command,
                graphics.layout,
                VK_SHADER_STAGE_FRAGMENT_BIT,
                0,
                push_size,
                rgba.as_ptr().cast(),
            );
            (functions.draw)(command, QUAD_VERTEX_COUNT, 1, 0, 0);
        }

        Ok(())
    }

    /// Sets the viewport to `area` and the scissor to `clip`, both in output
    /// coordinates. Fails unless `clip` lies inside the drawable extent and
    /// `area` is nonempty.
    pub(super) fn set_area(&mut self, area: Area, clip: Area) -> Result<()> {
        let (origin_x, origin_y) = self.origin;
        let clip = Area {
            x: clip.x - origin_x,
            y: clip.y - origin_y,
            ..clip
        };

        let clip_right = u64::from(clip.x as u32) + u64::from(clip.width);
        let clip_bottom = u64::from(clip.y as u32) + u64::from(clip.height);

        if clip.x < 0
            || clip.y < 0
            || clip_right > u64::from(self.extent.width)
            || clip_bottom > u64::from(self.extent.height)
            || area.width == 0
            || area.height == 0
        {
            return Err(Error::other("invalid quad bounds"));
        }

        let target = &self.canvas.target;
        let viewport = Viewport {
            x: (area.x - origin_x) as f32,
            y: (area.y - origin_y) as f32,
            width: area.width as f32,
            height: area.height as f32,
            max_depth: 1.0,
            ..Default::default()
        };

        let scissor = Rect2D {
            offset: Offset2D {
                x: clip.x,
                y: clip.y,
            },
            extent: Extent2D {
                width: clip.width,
                height: clip.height,
            },
        };

        let functions = &target.graphics.functions;

        // SAFETY: positive viewport and output-clipped scissor; both states are dynamic.
        unsafe {
            (functions.viewport)(self.canvas.slot.command, 0, 1, &viewport);
            (functions.scissor)(self.canvas.slot.command, 0, 1, &scissor);
        }

        Ok(())
    }

    pub fn submit(self) -> Result<OwnedFd> {
        let canvas = self.canvas;

        // SAFETY: begin entered exactly one inline subpass.
        unsafe { (canvas.target.graphics.functions.end_pass)(canvas.slot.command) };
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
        self.record_mirror();
        self.leave_attachment();
        self.dmabufs
            .release(&self.target.graphics, self.slot.command);

        let (waits, stages) = self.dmabufs.waits();
        let fd = self.slot.submit_waiting(waits, stages)?;
        self.capture_ready = self.capture_area.is_some();
        self.dmabufs.publish(fd.as_fd());
        self.created.clear();

        Ok(fd)
    }
}
