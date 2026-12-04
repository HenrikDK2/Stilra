use super::ffi::*;
use super::staging::Staging;
use super::submission::Submission;
use super::texture::Texture;
use super::upload::{UploadRing, Uploads};
use super::{OutputTarget, QuadPipelines};
use std::collections::HashMap;
use std::io::{Error, Result};
use std::os::fd::OwnedFd;
use std::ptr::null;
use std::rc::Rc;

/// Pixel coordinates. Viewports may extend beyond the output; scissors must be inside.
#[derive(Clone, Copy)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Fields drop in order: drain the command slot before freeing referenced resources.
pub struct Canvas {
    pub(super) slot: Submission,
    pub(super) target: OutputTarget,
    initialized: bool,
    pub(super) textures: HashMap<u32, Texture>,
    pub(super) retired: Vec<Texture>,
    pub(super) uploads: UploadRing,
    pub(super) created: Vec<u32>,
}

impl Canvas {
    pub fn new(graphics: Rc<QuadPipelines>, width: u32, height: u32) -> Result<Self> {
        Ok(Self {
            slot: Submission::new(graphics.clone())?,
            target: OutputTarget::new(graphics, width, height)?,
            initialized: false,
            textures: HashMap::new(),
            retired: Vec::new(),
            uploads: UploadRing::default(),
            created: Vec::new(),
        })
    }

    pub fn begin(&mut self) -> Result<Paint<'_>> {
        Ok(self.uploads()?.paint())
    }

    pub fn uploads(&mut self) -> Result<Uploads<'_>> {
        self.slot.begin()?;
        for id in self.created.drain(..) {
            self.textures.remove(&id);
        }
        self.retired.clear();
        self.uploads.rewind();
        Ok(Uploads { canvas: self })
    }

    pub(super) fn begin_pass(&mut self) -> Paint<'_> {
        // Serialize preserved attachment data with prior rendering.
        self.transition(if self.initialized { 2 } else { 0 }, 2);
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
        unsafe { (self.target.graphics.functions.begin_pass)(self.slot.command, &pass, 0) };
        Paint { canvas: self }
    }

    fn transition(&self, old_layout: u32, new_layout: u32) {
        let barrier = ImageMemoryBarrier {
            src_access_mask: if old_layout == 0 { 0 } else { 0x18000 },
            dst_access_mask: 0x18000, // MEMORY_READ | MEMORY_WRITE
            old_layout,
            new_layout,
            src_queue_family_index: u32::MAX,
            dst_queue_family_index: u32::MAX,
            image: self.target.image,
            subresource_range: ImageSubresourceRange {
                aspect_mask: 1,
                level_count: 1,
                layer_count: 1,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: barriers occur outside render passes on the owning graphics queue.
        unsafe {
            (self.target.graphics.functions.barrier)(
                self.slot.command,
                0x10000,
                0x10000,
                0,
                0,
                null(),
                0,
                null(),
                1,
                &barrier,
            )
        };
    }

    /// Synchronous explicit dump. Normal presentation never maps the attachment.
    pub fn dump(&mut self) -> Result<Vec<u8>> {
        if !self.initialized {
            return Err(Error::other("output has no submitted frame"));
        }
        self.slot.wait()?;
        let extent = self.target.extent;
        let size = extent.width as usize * extent.height as usize * 4;
        let staging = Staging::new(self.target.graphics.clone(), size, 2)?;
        self.slot.begin()?;
        self.transition(2, 6);
        let copy = BufferImageCopy {
            image_subresource: ImageSubresourceLayers {
                aspect_mask: 1,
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
        let f = &self.target.graphics.functions;
        // SAFETY: staging has exactly enough space for tightly packed BGRA8, mip zero.
        unsafe {
            (f.download)(
                self.slot.command,
                self.target.image,
                6,
                staging.buffer,
                1,
                &copy,
            )
        };
        self.transition(6, 2);
        let host = MemoryBarrier {
            src_access_mask: 0x1000,
            dst_access_mask: 0x2000,
            ..Default::default()
        };
        // SAFETY: transfer writes become visible to host reads after fence completion.
        unsafe {
            (f.barrier)(
                self.slot.command,
                0x1000,
                0x4000,
                0,
                1,
                &host,
                0,
                null(),
                0,
                null(),
            )
        };
        let submission = self.slot.submit();
        self.slot.wait()?;
        drop(submission?);
        Ok(staging.dump_bytes().to_vec())
    }
}

pub struct Paint<'a> {
    pub(super) canvas: &'a mut Canvas,
}

impl Paint<'_> {
    pub fn fill(&mut self, area: Area, rgba: [f32; 4]) -> Result<()> {
        self.set_area(area, area)?;
        let graphics = &self.canvas.target.graphics;
        let f = &graphics.functions;
        let cmd = self.canvas.slot.command;
        // SAFETY: pass is active, push matches FILL's fragment-stage vec4.
        unsafe {
            (f.bind_pipeline)(cmd, 0, graphics.pipelines[0]);
            (f.push)(cmd, graphics.layout, 16, 0, 16, rgba.as_ptr().cast());
            (f.draw)(cmd, 4, 1, 0, 0);
        }
        Ok(())
    }

    pub(super) fn set_area(&mut self, area: Area, clip: Area) -> Result<()> {
        let target = &self.canvas.target;
        if clip.x < 0
            || clip.y < 0
            || u64::from(clip.x as u32) + u64::from(clip.width) > u64::from(target.extent.width)
            || u64::from(clip.y as u32) + u64::from(clip.height) > u64::from(target.extent.height)
            || area.width == 0
            || area.height == 0
        {
            return Err(Error::other("invalid quad bounds"));
        }
        let viewport = Viewport {
            x: area.x as f32,
            y: area.y as f32,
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
        let f = &target.graphics.functions;
        // SAFETY: positive viewport and output-clipped scissor; both states are dynamic.
        unsafe {
            (f.viewport)(self.canvas.slot.command, 0, 1, &viewport);
            (f.scissor)(self.canvas.slot.command, 0, 1, &scissor);
        }
        Ok(())
    }

    pub fn submit(self) -> Result<OwnedFd> {
        let canvas = self.canvas;
        // SAFETY: begin entered exactly one inline subpass.
        unsafe { (canvas.target.graphics.functions.end_pass)(canvas.slot.command) };
        let fd = canvas.slot.submit()?;
        canvas.created.clear();
        canvas.initialized = true;
        Ok(fd)
    }
}
