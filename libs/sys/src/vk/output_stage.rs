//! HDR output stage. After the SDR scene pass, COLOR converts the SDR frame and
//! the HDR surfaces drawn in output space into destination-linear light in an
//! RGBA16F image, where translucent layers blend in light; ENCODE then writes
//! the damaged light as ten-bit PQ codes into an A2R10G10B10 image, which
//! frame dumps read. Both images persist, so a frame converts only its damage.
use super::blur::begin;
use super::canvas::{Area, Canvas, Paint};
use super::ffi::*;
use super::layers::{EffectImage, Kind, Stage, bind_general_view, point_set};
use super::pipelines::{QUAD_VERTEX_COUNT, VK_PIPELINE_BIND_POINT_GRAPHICS};
use super::staging::Staging;
use super::texture::{
    VK_ACCESS_MEMORY_WRITE_BIT, VK_IMAGE_ASPECT_COLOR_BIT,
    VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_GENERAL, VK_QUEUE_FAMILY_IGNORED,
    color_range, record_image_barrier,
};

use super::QuadPipelines;
use crate::shaders;
use std::io::{Error, Result};
use std::os::fd::OwnedFd;
use std::ptr::{from_ref, null, null_mut};
use std::rc::Rc;

/// `VK_SHADER_STAGE_FRAGMENT_BIT`: the stage reading the push constants.
const STAGE_FRAGMENT: u32 = 0x10;

/// `VK_ACCESS_TRANSFER_READ_BIT` from vulkan_core.h.
const VK_ACCESS_TRANSFER_READ_BIT: u32 = 0x800;

/// `VK_BUFFER_USAGE_TRANSFER_DST_BIT` from vulkan_core.h.
const VK_BUFFER_USAGE_TRANSFER_DST_BIT: u32 = 0x2;

/// Bytes per A2R10G10B10 code word.
const BYTES_PER_CODE: usize = 4;

/// Output-sized light and code images plus a descriptor set sampling the SDR
/// target. The pool starts null, so a partial construction drops cleanly.
pub(super) struct OutputStage {
    graphics: Rc<QuadPipelines>,
    light: EffectImage,
    codes: EffectImage,
    pool: Handle,
    /// Samples the canvas target, which is in `GENERAL` while the stage runs.
    frame: Handle,
    /// Target view `frame` points at; scanout swapchains rotate targets.
    frame_view: Handle,
    /// Whether a submitted frame wrote both images, so passes keep their texels.
    written: bool,
}

impl OutputStage {
    fn new(canvas: &Canvas) -> Result<Self> {
        let graphics = canvas.target.graphics.clone();
        let Extent2D { width, height } = canvas.target.extent;

        let mut stage = Self {
            light: EffectImage::new(graphics.clone(), Kind::Float, width, height)?,
            codes: EffectImage::new(graphics.clone(), Kind::Pq, width, height)?,
            graphics,
            pool: null_mut(),
            frame: null_mut(),
            frame_view: canvas.target.view,
            written: false,
        };

        let view = canvas.target.view;
        bind_general_view(&stage.graphics, view, &mut stage.pool, &mut stage.frame)?;

        Ok(stage)
    }

    /// Barrier before a pass into one of the images: discard until written once.
    fn before(&self) -> Stage {
        if self.written {
            Stage::Preserve
        } else {
            Stage::Discard
        }
    }
}

impl Drop for OutputStage {
    fn drop(&mut self) {
        // SAFETY: the canvas drains its command slot before the stage drops; the
        // destroy call accepts a null pool, and freeing the pool frees its set.
        unsafe {
            (self.graphics.functions.destroy_descriptors)(
                self.graphics.device.device,
                self.pool,
                null(),
            )
        };
    }
}

/// Recording into the light image of the HDR output stage. Convert the SDR
/// frame under every damaged rect first, then draw HDR surfaces bottom to top.
pub struct Light<'a> {
    paint: Paint<'a>,
}

impl<'a> Paint<'a> {
    /// Ends the SDR scene pass and begins the light pass.
    pub fn light(self) -> Result<Light<'a>> {
        let canvas = self.canvas;
        let command = canvas.slot.command;

        // SAFETY: the canvas pass began exactly one inline subpass.
        unsafe { (canvas.target.graphics.functions.end_pass)(command) };

        if canvas.hdr.is_none() {
            canvas.hdr = Some(OutputStage::new(canvas)?);
        }

        let view = canvas.target.view;
        let stage = canvas.hdr.as_mut().unwrap();

        if stage.frame_view != view {
            // SAFETY: `uploads` waited for the previous frame, the last user of the set.
            unsafe { point_set(&stage.graphics, stage.frame, view) };
            stage.frame_view = view;
        }

        canvas.transition(
            VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
            VK_IMAGE_LAYOUT_GENERAL,
        );

        let graphics = canvas.target.graphics.clone();
        let stage = canvas.hdr.as_ref().unwrap();
        stage.light.barrier(command, stage.before());

        let extent = canvas.target.extent;
        let render_area = Rect2D {
            offset: Offset2D::default(),
            extent,
        };

        begin(
            canvas,
            graphics.float_pass,
            stage.light.framebuffer,
            render_area,
        );

        Ok(Light {
            paint: Paint {
                canvas,
                origin: (0, 0),
                extent,
            },
        })
    }
}

impl Light<'_> {
    /// Replaces the light inside `clip` with the SDR frame converted by `transform`.
    pub fn frame(&mut self, clip: Area, transform: &shaders::Color) -> Result<()> {
        let extent = self.paint.extent;
        let output = Area {
            x: 0,
            y: 0,
            width: extent.width,
            height: extent.height,
        };

        let set = self.paint.canvas.hdr.as_ref().unwrap().frame;

        self.draw(set, output, clip, transform)
    }

    /// Draws texture `id` stretched over `viewport`, clipped to `clip`, converted
    /// by `transform` and blended over the light by its coverage.
    pub fn texture(
        &mut self,
        id: u32,
        viewport: Area,
        clip: Area,
        transform: &shaders::Color,
    ) -> Result<()> {
        let texture = self.paint.canvas.textures.get(&id);
        let set = texture
            .map(|texture| texture.set)
            .ok_or_else(|| Error::other("unknown texture"))?;

        self.draw(set, viewport, clip, transform)
    }

    fn draw(
        &mut self,
        set: Handle,
        viewport: Area,
        clip: Area,
        transform: &shaders::Color,
    ) -> Result<()> {
        self.paint.set_area(viewport, clip)?;

        let canvas = &self.paint.canvas;
        let graphics = &canvas.target.graphics;
        let functions = &graphics.functions;
        let command = canvas.slot.command;

        // SAFETY: the light pass is active; the set samples an image in GENERAL
        // layout that lives through completion, and the push matches COLOR.
        unsafe {
            (functions.bind_pipeline)(command, VK_PIPELINE_BIND_POINT_GRAPHICS, graphics.hdr.color);
            (functions.bind_set)(
                command,
                VK_PIPELINE_BIND_POINT_GRAPHICS,
                graphics.layout,
                0,
                1,
                &set,
                0,
                null(),
            );
            (functions.push)(
                command,
                graphics.layout,
                STAGE_FRAGMENT,
                0,
                size_of::<shaders::Color>() as u32,
                from_ref(transform).cast(),
            );
            (functions.draw)(command, QUAD_VERTEX_COUNT, 1, 0, 0);
        }

        Ok(())
    }

    /// Ends the light pass, PQ-encodes `damage` and submits the frame.
    pub fn submit(self, damage: impl IntoIterator<Item = Area>) -> Result<OwnedFd> {
        let Paint { canvas, extent, .. } = self.paint;
        let graphics = canvas.target.graphics.clone();
        let functions = &graphics.functions;
        let command = canvas.slot.command;

        // SAFETY: `Paint::light` began exactly one inline subpass.
        unsafe { (functions.end_pass)(command) };

        let stage = canvas.hdr.as_ref().unwrap();
        let light = stage.light.set;
        let framebuffer = stage.codes.framebuffer;
        stage.light.barrier(command, Stage::Written);
        stage.codes.barrier(command, stage.before());

        let render_area = Rect2D {
            offset: Offset2D::default(),
            extent,
        };

        begin(canvas, graphics.hdr.pass, framebuffer, render_area);

        // SAFETY: the code pass is active, the set samples the finished light
        // image, and ENCODE reads no push constants.
        unsafe {
            (functions.bind_pipeline)(
                command,
                VK_PIPELINE_BIND_POINT_GRAPHICS,
                graphics.hdr.encode,
            );
            (functions.bind_set)(
                command,
                VK_PIPELINE_BIND_POINT_GRAPHICS,
                graphics.layout,
                0,
                1,
                &light,
                0,
                null(),
            );
        }

        let mut paint = Paint {
            canvas,
            origin: (0, 0),
            extent,
        };

        let output = Area {
            x: 0,
            y: 0,
            width: extent.width,
            height: extent.height,
        };

        for clip in damage {
            paint.set_area(output, clip)?;

            // SAFETY: pipeline and set are bound inside the active pass.
            unsafe { (functions.draw)(command, QUAD_VERTEX_COUNT, 1, 0, 0) };
        }

        let canvas = paint.canvas;

        // SAFETY: the code pass began above as exactly one inline subpass.
        unsafe { (functions.end_pass)(command) };
        canvas.transition(
            VK_IMAGE_LAYOUT_GENERAL,
            VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
        );
        canvas.hdr.as_mut().unwrap().written = true;

        canvas.submit_frame()
    }
}

impl Canvas {
    /// Synchronous dump of the PQ code image as native XRGB2101010 words;
    /// `None` until an HDR frame was submitted.
    pub fn dump_codes(&mut self) -> Result<Option<Vec<u8>>> {
        let Some(image) = self
            .hdr
            .as_ref()
            .filter(|stage| stage.written)
            .map(|stage| stage.codes.image)
        else {
            return Ok(None);
        };

        self.slot.wait()?;

        let extent = self.target.extent;
        let size = extent.width as usize * extent.height as usize * BYTES_PER_CODE;
        let graphics = self.target.graphics.clone();
        let staging = Staging::new(graphics.clone(), size, VK_BUFFER_USAGE_TRANSFER_DST_BIT)?;

        self.slot.begin()?;

        let barrier = ImageMemoryBarrier {
            src_access_mask: VK_ACCESS_MEMORY_WRITE_BIT,
            dst_access_mask: VK_ACCESS_TRANSFER_READ_BIT,
            old_layout: VK_IMAGE_LAYOUT_GENERAL,
            new_layout: VK_IMAGE_LAYOUT_GENERAL,
            src_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
            dst_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
            image,
            subresource_range: color_range(),
            ..Default::default()
        };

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

        // SAFETY: recording outside any pass; the code image stays in GENERAL,
        // and staging holds exactly its tightly packed words.
        unsafe {
            record_image_barrier(&graphics, self.slot.command, &barrier);
            (graphics.functions.download)(
                self.slot.command,
                image,
                VK_IMAGE_LAYOUT_GENERAL,
                staging.buffer,
                1,
                &copy,
            );
        }

        self.record_host_read_barrier();

        let submission = self.slot.submit();
        self.slot.wait()?;
        drop(submission?);

        Ok(Some(staging.dump_bytes().to_vec()))
    }
}
