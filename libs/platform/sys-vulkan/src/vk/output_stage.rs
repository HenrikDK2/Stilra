//! HDR output stage. After the SDR scene pass, COLOR converts the SDR frame and
//! the HDR surfaces drawn in output space into destination-linear light in an
//! RGBA16F image, where translucent layers blend in light; ENCODE then writes
//! the damaged light as ten-bit PQ codes into an A2R10G10B10 image, which
//! frame dumps read. Both images persist, so a frame converts only its damage.
use super::blur::begin;
use super::canvas::{Area, Canvas, Paint};
use super::constants::{VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_GENERAL};
use super::ffi::*;
use super::hdr_pipelines::OutputPipeline;
use super::layers::{EffectImage, Kind, Stage, bind_general_view, point_set};
use super::pipelines::{QUAD_VERTEX_COUNT, VK_PIPELINE_BIND_POINT_GRAPHICS};

use super::QuadPipelines;
use crate::shaders;
use std::io::{Error, Result};
use std::os::fd::OwnedFd;
use std::ptr::{from_ref, null, null_mut};
use std::rc::Rc;

/// `VK_SHADER_STAGE_FRAGMENT_BIT`: the stage reading the push constants.
const STAGE_FRAGMENT: u32 = 0x10;

/// Output-sized light and code images plus a descriptor set sampling the SDR
/// target. The pool starts null, so a partial construction drops cleanly.
pub(super) struct OutputStage {
    graphics: Rc<QuadPipelines>,
    light: EffectImage,
    codes: Option<EffectImage>,
    pool: Handle,
    /// Samples the canvas target, which is in `GENERAL` while the stage runs.
    frame: Handle,
    /// Target view `frame` points at; scanout swapchains rotate targets.
    frame_view: Handle,
    /// Whether a submitted frame wrote both images, so passes keep their texels.
    written: bool,
}

impl OutputStage {
    pub(super) fn image_bytes(&self) -> usize {
        self.light.bytes() + self.codes.as_ref().map_or(0, EffectImage::bytes)
    }

    fn new(canvas: &Canvas) -> Result<Self> {
        let graphics = canvas.target.graphics.clone();
        let Extent2D { width, height } = canvas.target.extent;

        // Prepare the light pass and display overlays with the HDR target.
        // The first software pointer or veil can then use it immediately.
        graphics.output_pipeline(OutputPipeline::Color)?;
        graphics.output_pipeline(OutputPipeline::Display)?;
        let mut stage = Self {
            light: EffectImage::new(graphics.clone(), Kind::Float, width, height)?,
            codes: canvas
                .pq_chain
                .is_empty()
                .then(|| EffectImage::new(graphics.clone(), Kind::Pq, width, height))
                .transpose()?,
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

    /// The set sampling the canvas target (in `GENERAL` while sampled).
    pub(super) fn frame_set(&self) -> Handle {
        self.frame
    }

    /// The set sampling the light image.
    pub(super) fn light_set(&self) -> Handle {
        self.light.set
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
    pub(super) paint: Paint<'a>,
}

impl<'a> Paint<'a> {
    /// Ends the SDR scene pass and begins the light pass.
    pub fn light(self) -> Result<Light<'a>> {
        let canvas = self.canvas;
        let command = canvas.slot.command;

        if canvas.scene_light {
            canvas.end_scene();
        } else {
            // SAFETY: the canvas pass began exactly one inline subpass.
            unsafe { (canvas.target.graphics.functions.end_pass)(command) };
            canvas.slot.gpu_boundary("gpu-hdr-scene");
        }

        if canvas.hdr.is_none() {
            canvas.hdr = Some(OutputStage::new(canvas)?);
        }

        let view = match &canvas.sdr {
            Some(scene) if canvas.scene_light => scene.view,
            _ => canvas.target.view,
        };

        let stage = canvas.hdr.as_mut().unwrap();

        if stage.frame_view != view {
            // SAFETY: `uploads` waited for the previous frame, the last user of the set.
            unsafe { point_set(&stage.graphics, stage.frame, view) };
            stage.frame_view = view;
        }

        // The scene image stays in GENERAL; the target was not drawn this frame.
        if !canvas.scene_light {
            canvas.transition(
                VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                VK_IMAGE_LAYOUT_GENERAL,
            );
        }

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

    /// Draws texture `id`, or the dma-buf this frame samples as `id`
    /// (`Uploads::dmabuf`), stretched over `viewport`, clipped to `clip`,
    /// converted by `transform` and blended over the light by its coverage.
    pub fn texture(
        &mut self,
        id: u32,
        viewport: Area,
        clip: Area,
        transform: &shaders::Color,
    ) -> Result<()> {
        let canvas = &self.paint.canvas;
        let set = match canvas.dmabufs.binding(id) {
            Some(binding) => binding.set,
            None => canvas
                .textures
                .get(&id)
                .map(|texture| texture.set(canvas.recording))
                .ok_or_else(|| Error::other("unknown texture"))?,
        };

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

        let pipeline = graphics.output_pipeline(OutputPipeline::Color)?;

        // SAFETY: the light pass is active; the set samples an image in GENERAL
        // layout that lives through completion, and the push matches COLOR.
        unsafe {
            (functions.bind_pipeline)(command, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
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

    /// Ends the light pass, PQ-encodes `damage`, records captures, draws the
    /// display-only `shown` codes (`frame` converts the SDR frame) and the
    /// `overlay` rects, and submits the frame.
    pub fn submit(
        self,
        damage: impl IntoIterator<Item = Area>,
        icc: Option<(u32, &shaders::Color)>,
        (frame, shown): (&shaders::Color, &[super::Shown]),
        overlay: impl Iterator<Item = (Area, [f32; 4])>,
    ) -> Result<OwnedFd> {
        let Paint { canvas, extent, .. } = self.paint;
        let graphics = canvas.target.graphics.clone();
        let functions = &graphics.functions;
        let command = canvas.slot.command;

        // SAFETY: `Paint::light` began exactly one inline subpass.
        unsafe { (functions.end_pass)(command) };
        canvas.slot.gpu_boundary("gpu-hdr-light");

        let stage = canvas.hdr.as_ref().unwrap();
        let light = stage.light.set;
        stage.light.barrier(command, Stage::Written);

        let framebuffer = if let Some(codes) = &stage.codes {
            codes.barrier(command, stage.before());
            codes.framebuffer
        } else {
            canvas.acquire_pq();
            canvas.pq_chain[canvas.current].framebuffer
        };

        let render_area = Rect2D {
            offset: Offset2D::default(),
            extent,
        };

        begin(canvas, graphics.hdr.pass, framebuffer, render_area);

        let cube = icc.map(|(texture, _)| canvas.textures[&texture].set(canvas.recording));
        let sets = [light, cube.unwrap_or(null_mut())];

        let (pipeline, layout) = graphics.encode_pipeline(cube.is_some())?;

        // SAFETY: the active code pass matches the pipeline. The sets sample
        // the finished light and the optional cube and live through submission.
        unsafe {
            (functions.bind_pipeline)(command, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
            (functions.bind_set)(
                command,
                VK_PIPELINE_BIND_POINT_GRAPHICS,
                layout,
                0,
                if cube.is_some() { 2 } else { 1 },
                sets.as_ptr(),
                0,
                null(),
            );

            if let Some((_, params)) = icc {
                (functions.push)(
                    command,
                    layout,
                    STAGE_FRAGMENT,
                    0,
                    size_of::<shaders::Color>() as u32,
                    from_ref(params).cast(),
                );
            }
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
        canvas.slot.gpu_boundary("gpu-hdr-code");

        if !canvas.scene_light {
            canvas.transition(
                VK_IMAGE_LAYOUT_GENERAL,
                VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
            );
        }

        canvas.hdr.as_mut().unwrap().written = true;
        canvas.record_capture_codes()?;
        canvas.after_capture(framebuffer, extent, (frame, shown), overlay)?;
        canvas.release_pq();

        match canvas.tune.take() {
            Some(tune) => canvas.submit_tuned(tune),
            None => canvas.submit_frame(),
        }
    }
}

impl Canvas {
    pub(super) fn code_image(&self) -> Option<Handle> {
        self.hdr
            .as_ref()
            .filter(|stage| stage.written)
            .and_then(|stage| {
                stage
                    .codes
                    .as_ref()
                    .map(|codes| codes.image)
                    .or_else(|| self.pq_chain.get(self.current).map(|target| target.image))
            })
    }
}
