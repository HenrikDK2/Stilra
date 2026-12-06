use super::ffi::*;
use super::pipelines::{
    FILL_PIPELINE, QUAD_VERTEX_COUNT, VK_PIPELINE_BIND_POINT_GRAPHICS, VK_SHADER_STAGE_FRAGMENT_BIT,
};

use super::dmabuf_frame::DmabufFrame;
use super::effect_pool::EffectImages;
use super::output_stage::OutputStage;
use super::staging::Staging;
use super::submission::Submission;
use super::texture::{
    Texture, VK_ACCESS_MEMORY_READ_BIT, VK_ACCESS_MEMORY_WRITE_BIT, VK_IMAGE_ASPECT_COLOR_BIT,
    VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
    VK_IMAGE_LAYOUT_UNDEFINED, VK_QUEUE_FAMILY_IGNORED, color_range, record_image_barrier,
};

use super::target::Layout;
use super::upload::{UploadRing, Uploads};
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

/// `VK_BUFFER_USAGE_TRANSFER_DST_BIT` from vulkan_core.h.
const VK_BUFFER_USAGE_TRANSFER_DST_BIT: u32 = 0x2;

/// Bytes per BGRA8 pixel.
const BYTES_PER_PIXEL: usize = 4;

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
    /// Client dma-bufs the frame samples in place, kept until it completes.
    pub(super) dmabufs: DmabufFrame,
    pub(super) uploads: UploadRing,
    /// Texture ids created by a frame that was never submitted; removed on
    /// the next `uploads` call.
    pub(super) created: Vec<u32>,
    /// Y'CbCr pipelines per (format, modifier, conversion), created on first use.
    pub(super) ycbcr: std::cell::RefCell<Vec<(YcbcrKey, Rc<YcbcrPipelines>)>>,
    /// Light and PQ images of the HDR output stage, made by its first frame.
    pub(super) hdr: Option<OutputStage>,
    pub(super) sdr: Option<super::layers::EffectImage>,
    pub(super) capture: Option<Staging>,
    pub(super) capture_ready: bool,
    pub(super) capture_codes: Option<Staging>,
    pub(super) codes_recorded: bool,
}

impl Canvas {
    pub fn new(graphics: Rc<QuadPipelines>, width: u32, height: u32) -> Result<Self> {
        Ok(Self {
            slot: Submission::new(graphics.clone())?,
            target: OutputTarget::new(graphics, width, height)?,
            effects: EffectImages::default(),
            chain: Vec::new(),
            pq_chain: Vec::new(),
            current: 0,
            textures: HashMap::new(),
            retired: Vec::new(),
            dmabufs: DmabufFrame::default(),
            uploads: UploadRing::default(),
            created: Vec::new(),
            ycbcr: Default::default(),
            hdr: None,
            sdr: None,
            capture: None,
            capture_ready: false,
            capture_codes: None,
            codes_recorded: false,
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

    pub fn begin(&mut self) -> Result<Paint<'_>> {
        Ok(self.uploads()?.paint())
    }

    pub fn uploads(&mut self) -> Result<Uploads<'_>> {
        self.slot.begin()?;
        self.capture_ready = false;
        self.codes_recorded = false;

        for id in self.created.drain(..) {
            self.textures.remove(&id);
        }

        self.retired.clear();
        self.dmabufs.rewind();
        self.uploads.rewind();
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

    /// Synchronous explicit dump. Normal presentation never maps the attachment.
    pub fn dump(&mut self) -> Result<Vec<u8>> {
        if self.target.layout == Layout::Undefined {
            return Err(Error::other("output has no submitted frame"));
        }

        self.slot.wait()?;

        let extent = self.target.extent;
        let size = extent.width as usize * extent.height as usize * BYTES_PER_PIXEL;
        let staging = Staging::new(
            self.target.graphics.clone(),
            size,
            VK_BUFFER_USAGE_TRANSFER_DST_BIT,
        )?;

        self.slot.begin()?;
        self.enter_attachment();
        self.transition(
            VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
            VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
        );
        self.record_download(&staging);
        self.transition(
            VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
            VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
        );
        self.leave_attachment();
        self.record_host_read_barrier();

        let submission = self.slot.submit();
        self.slot.wait()?;
        drop(submission?);

        Ok(staging.dump_bytes().to_vec())
    }

    /// Records a copy of the whole attachment into `staging`, tightly packed.
    /// The attachment must be in `TRANSFER_SRC_OPTIMAL` layout.
    pub(super) fn record_download(&self, staging: &Staging) {
        let extent = self.target.extent;
        let copy = BufferImageCopy {
            image_subresource: ImageSubresourceLayers {
                aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
                layer_count: 1,
                ..Default::default()
            },
            image_extent: Extent3D {
                width: extent.width,
                height: extent.height,
                depth: 1,
            },
            ..Default::default()
        };

        // SAFETY: staging has exactly enough space for tightly packed BGRA8, mip zero.
        unsafe {
            (self.target.graphics.functions.download)(
                self.slot.command,
                self.target.image,
                VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                staging.buffer,
                1,
                &copy,
            )
        };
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

        // SAFETY: pass is active, push matches FILL's fragment-stage vec4.
        unsafe {
            (functions.bind_pipeline)(
                command,
                VK_PIPELINE_BIND_POINT_GRAPHICS,
                graphics.pipelines[FILL_PIPELINE],
            );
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
        self.leave_attachment();
        self.dmabufs
            .release(&self.target.graphics, self.slot.command);

        let (waits, stages) = self.dmabufs.waits();
        let fd = self.slot.submit_waiting(waits, stages)?;
        self.capture_ready = self.capture.is_some();
        self.dmabufs.publish(fd.as_fd());
        self.created.clear();

        Ok(fd)
    }
}
