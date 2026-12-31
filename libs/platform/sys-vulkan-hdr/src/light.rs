//! HDR output stage. After the SDR scene pass, COLOR converts the SDR frame and
//! the HDR surfaces drawn in output space into destination-linear light in an
//! RGBA16F image, where translucent layers blend in light; ENCODE then writes
//! the damaged light as ten-bit PQ codes into an A2R10G10B10 image, which
//! frame dumps read. Both images persist, so a frame converts only its damage.
//! A frame whose damage has opaque sources only can skip the light image: COLOR_PQ
//! writes the codes directly (`Paint::light_encoded`), and the light image is
//! allocated on the first frame that needs it.
use super::blur::begin;
use super::canvas::{Area, Paint};
use super::constants::{VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_GENERAL};
use super::ffi::*;
use super::layers::{EffectImage, Kind};
use super::output_stage::{OutputStage, before, color_pipeline};
use super::pipelines::QUAD_VERTEX_COUNT;
use crate::prelude::*;

use crate::shaders;
use std::io::{Error, Result};

/// Recording into the light image of the HDR output stage. Convert the SDR
/// frame under every damaged rect first, then draw HDR surfaces bottom to top.
pub struct Light<'a> {
    pub paint: Paint<'a>,
    /// The code framebuffer COLOR_PQ draws into, when the light image is skipped.
    pub direct: Option<Handle>,
}

/// `Paint` methods of this module.
pub trait PaintLight<'a> {
    /// Ends the SDR scene pass and begins the light pass.
    fn light(self) -> Result<Light<'a>>;

    /// Like `light`, but every draw writes PQ codes directly, skipping the light
    /// image: sources must be opaque, `submit` takes no ICC cube and no `shown`
    /// sprite over codes.
    fn light_encoded(self) -> Result<Light<'a>>;

    fn begin_light(self, direct: bool) -> Result<Light<'a>>;
}

impl<'a> PaintLight<'a> for Paint<'a> {
    #[inline]
    fn light(self) -> Result<Light<'a>> {
        self.begin_light(false)
    }

    #[inline]
    fn light_encoded(self) -> Result<Light<'a>> {
        self.begin_light(true)
    }

    fn begin_light(self, direct: bool) -> Result<Light<'a>> {
        self.canvas.ensure_sdr_pass("light")?;

        let canvas = self.canvas;
        let command = canvas.slot.command();

        if canvas.scene_pass {
            canvas.end_scene();
        } else {
            // SAFETY: the canvas pass began exactly one inline subpass.
            unsafe { (canvas.graphics.functions().end_pass)(command) };
            canvas.slot.gpu_boundary("gpu-hdr-scene");
        }

        if canvas.hdr.is_none() {
            canvas.hdr = Some(OutputStage::new(canvas, direct)?);
        }

        let scene_set = canvas
            .sdr
            .as_ref()
            .filter(|_| canvas.scene_pass)
            .map(|scene| scene.storage.set());
        let target_view = canvas.target.as_ref().map(|target| target.view());
        let stage = canvas.hdr.as_mut().expect("created above");
        stage.frame = match scene_set {
            Some(set) => set,
            // SAFETY: the view is the live SDR target of this canvas, which drops its set with it.
            None => unsafe {
                stage.select_target_view(target_view.expect("SDR pass allocated target"))
            }?,
        };

        // The scene image stays in GENERAL; the target was not drawn this frame.
        if !canvas.scene_pass {
            canvas.transition(
                VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                VK_IMAGE_LAYOUT_GENERAL,
            );
        }

        let extent = canvas.extent;
        let direct = if direct {
            Some(canvas.begin_codes(None))
        } else {
            let graphics = canvas.graphics.clone();
            let stage = canvas.hdr.as_mut().expect("created above");
            if stage.light.is_none() {
                let light =
                    EffectImage::new(graphics.clone(), Kind::Float, extent.width, extent.height)?;
                stage.light = Some(light);
            }
            let light = stage.light.as_ref().expect("created above");
            // SAFETY: `command` is this canvas's recording buffer, outside a render pass.
            unsafe {
                light.barrier(command, before(stage.lit));
            };

            let framebuffer = light.storage.framebuffer();
            let render_area = Rect2D {
                offset: Offset2D::default(),
                extent,
            };
            // SAFETY: the pass and framebuffer are this canvas's own; no pass is open.
            unsafe { begin(canvas, graphics.float_pass(), framebuffer, render_area) };
            None
        };

        let origin = canvas.origin;

        Ok(Light {
            paint: Paint::new(canvas, origin, extent),
            direct,
        })
    }
}

impl Light<'_> {
    /// Replaces the light inside `clip` with the SDR frame converted by `transform`.
    pub fn frame(&mut self, clip: Area, transform: &shaders::Color) -> Result<()> {
        let output = self.paint.canvas.visible();
        let set = self
            .paint
            .canvas
            .hdr
            .as_ref()
            .expect("a light pass has a stage")
            .frame;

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
            Some(binding) => binding.set(),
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

        // COLOR_PQ writes codes without blending, so only opaque sources may use it.
        if self.direct.is_some() && transform.src_tf & shaders::OPAQUE == 0 {
            return Err(Error::other("encoded light draws need opaque sources"));
        }

        let (pipeline, layout) = {
            let graphics = &self.paint.canvas.graphics;
            let pipeline = graphics.output_pipeline(color_pipeline(self.direct.is_some()))?;
            (pipeline, graphics.layout())
        };

        // SAFETY: the light pass is active; the set samples an image in GENERAL
        // layout that lives through completion, and the push matches COLOR.
        unsafe {
            self.paint.bind_pipeline(pipeline);
            self.paint.bind_set(layout, set);
            let graphics = &self.paint.canvas.graphics;
            let command = self.paint.canvas.slot.command();
            let transform = super::shadow::seen_from(*transform, self.paint.canvas.origin);
            graphics.push_fragment(command, layout, &transform);
            (graphics.functions().draw)(command, QUAD_VERTEX_COUNT, 1, 0, 0);
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests;
