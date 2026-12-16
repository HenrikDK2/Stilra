//! HDR output stage. After the SDR scene pass, COLOR converts the SDR frame and
//! the HDR surfaces drawn in output space into destination-linear light in an
//! RGBA16F image, where translucent layers blend in light; ENCODE then writes
//! the damaged light as ten-bit PQ codes into an A2R10G10B10 image, which
//! frame dumps read. Both images persist, so a frame converts only its damage.
//! A frame whose damage has opaque sources only can skip the light image: COLOR_PQ
//! writes the codes directly (`Paint::light_encoded`), and the light image is
//! allocated on the first frame that needs it.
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
use std::ptr::{from_ref, null, null_mut};
use std::rc::Rc;

/// `VK_SHADER_STAGE_FRAGMENT_BIT`: the stage reading the push constants.
const STAGE_FRAGMENT: u32 = 0x10;

/// Output-sized light and code images plus a descriptor set sampling the SDR
/// target. The pool starts null, so a partial construction drops cleanly.
pub(super) struct OutputStage {
    graphics: Rc<QuadPipelines>,
    /// Allocated by the first frame that blends in light.
    light: Option<EffectImage>,
    pub(super) codes: Option<EffectImage>,
    pool: Handle,
    /// Samples the canvas target, which is in `GENERAL` while the stage runs.
    frame: Handle,
    /// Target view `frame` points at; scanout swapchains rotate targets.
    frame_view: Handle,
    /// Whether a submitted frame wrote the codes, so passes keep their texels.
    pub(super) written: bool,
    /// Whether a submitted frame wrote the light image.
    pub(super) lit: bool,
}

impl OutputStage {
    pub(super) fn image_bytes(&self) -> usize {
        self.light.as_ref().map_or(0, EffectImage::bytes)
            + self.codes.as_ref().map_or(0, EffectImage::bytes)
    }

    fn new(canvas: &Canvas, direct: bool) -> Result<Self> {
        let graphics = canvas.target.graphics.clone();
        let Extent2D { width, height } = canvas.target.extent;

        // Prepare the light pass and display overlays with the HDR target.
        // The first software pointer or veil can then use it immediately.
        graphics.output_pipeline(color_pipeline(direct))?;
        graphics.output_pipeline(OutputPipeline::Display)?;
        let mut stage = Self {
            light: None,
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
            lit: false,
        };

        let view = canvas.target.view;
        bind_general_view(&stage.graphics, view, &mut stage.pool, &mut stage.frame)?;

        Ok(stage)
    }

    /// The set sampling the canvas target (in `GENERAL` while sampled).
    pub(super) fn frame_set(&self) -> Handle {
        self.frame
    }

    /// The set sampling the light image, once a frame allocated it.
    pub(super) fn light_set(&self) -> Option<Handle> {
        self.light.as_ref().map(|light| light.set)
    }

    pub(super) fn light_image(&self) -> Option<&EffectImage> {
        self.light.as_ref()
    }
}

/// Barrier before a pass into an image: discard until a frame wrote it once.
pub(super) fn before(written: bool) -> Stage {
    if written {
        Stage::Preserve
    } else {
        Stage::Discard
    }
}

fn color_pipeline(direct: bool) -> OutputPipeline {
    if direct {
        OutputPipeline::ColorPq
    } else {
        OutputPipeline::Color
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
    /// The code framebuffer COLOR_PQ draws into, when the light image is skipped.
    pub(super) direct: Option<Handle>,
}

impl<'a> Paint<'a> {
    /// Ends the SDR scene pass and begins the light pass.
    pub fn light(self) -> Result<Light<'a>> {
        self.begin_light(false)
    }

    /// Like `light`, but every draw writes PQ codes directly, skipping the light
    /// image: sources must be opaque, `submit` takes no ICC cube and no `shown`
    /// sprite over codes.
    pub fn light_encoded(self) -> Result<Light<'a>> {
        self.begin_light(true)
    }

    fn begin_light(self, direct: bool) -> Result<Light<'a>> {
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
            canvas.hdr = Some(OutputStage::new(canvas, direct)?);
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

        let extent = canvas.target.extent;
        let direct = if direct {
            Some(canvas.begin_codes())
        } else {
            let graphics = canvas.target.graphics.clone();
            let stage = canvas.hdr.as_mut().unwrap();
            if stage.light.is_none() {
                let light =
                    EffectImage::new(graphics.clone(), Kind::Float, extent.width, extent.height)?;
                stage.light = Some(light);
            }
            let light = stage.light.as_ref().unwrap();
            light.barrier(command, before(stage.lit));
            let framebuffer = light.framebuffer;
            let render_area = Rect2D {
                offset: Offset2D::default(),
                extent,
            };
            begin(canvas, graphics.float_pass, framebuffer, render_area);
            None
        };

        Ok(Light {
            paint: Paint {
                canvas,
                origin: (0, 0),
                extent,
            },
            direct,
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

        // COLOR_PQ writes codes without blending, so only opaque sources may use it.
        if self.direct.is_some() && transform.src_tf & shaders::OPAQUE == 0 {
            return Err(Error::other("encoded light draws need opaque sources"));
        }

        let pipeline = graphics.output_pipeline(color_pipeline(self.direct.is_some()))?;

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
}
