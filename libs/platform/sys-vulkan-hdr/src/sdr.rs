//! Compose the untuned scene once, then shade damaged output pixels with the
//! display matrix, reference white and per-channel ICC response.
//!
//! Beside an HDR output (`Uploads::scene`) the scene image also feeds the
//! light pass, and the tuning pass runs after it for SDR outputs only
//! (`Light::tune`); captures read the untuned scene either way.
use super::blur::begin;
use super::ffi::*;
use super::hdr_pipelines::OutputPipeline;
use super::layers::{EffectImage, Kind, Stage};
use crate::prelude::*;

use super::{Area, Canvas, Format, Paint, Uploads};
use crate::light::Light;
use crate::shaders::Color;
use std::io::{Error, Result};
use std::os::fd::OwnedFd;

/// `Uploads` methods of this module.
pub trait UploadsSdr<'a> {
    /// Paints the original scene and submits the tuned output, `shade` blended over
    /// it (display-only). The LUT texture holds 256 RGB entries encoding the output
    /// profile's channel response.
    fn tuned_output(
        self,
        lut_transform: (u32, &Color),
        damage: impl IntoIterator<Item = Area>,
        draw: impl FnOnce(&mut Paint<'_>) -> Result<()>,
        shade: &[(Area, [f32; 4])],
        overlay: impl Iterator<Item = (Area, [f32; 4])>,
    ) -> Result<OwnedFd>;

    /// Begins the untuned scene pass into the scene image, for an HDR output beside
    /// tuned SDR outputs: `Paint::light` then samples the scene image.
    fn scene(self) -> Result<Paint<'a>>;
}

impl<'a> UploadsSdr<'a> for Uploads<'a> {
    fn tuned_output(
        self,
        (lut, transform): (u32, &Color),
        damage: impl IntoIterator<Item = Area>,
        draw: impl FnOnce(&mut Paint<'_>) -> Result<()>,
        shade: &[(Area, [f32; 4])],
        overlay: impl Iterator<Item = (Area, [f32; 4])>,
    ) -> Result<OwnedFd> {
        let canvas = self.canvas;
        let mut paint = canvas.begin_scene()?;
        draw(&mut paint)?;
        let canvas = paint.canvas;
        canvas.end_scene();
        let output = canvas.tune_from_scene((lut, transform), damage)?;

        output.submit_with_overlay(shade, overlay)
    }

    #[inline]
    fn scene(self) -> Result<Paint<'a>> {
        self.canvas.begin_scene()
    }
}

/// `Canvas` methods of this module.
pub trait CanvasSdr {
    /// Begins a pass into the persistent scene image, made on first use.
    fn begin_scene(&mut self) -> Result<Paint<'_>>;

    /// Ends the scene pass and makes the scene image readable.
    fn end_scene(&mut self);

    /// Runs the SDR output passes a light pass recorded (`Light::tune`), then submits.
    fn submit_tuned(&mut self) -> Result<OwnedFd>;

    /// Begins the output pass and shades `damage` from the finished scene image.
    fn tune_from_scene(
        &mut self,
        lut_transform: (u32, &Color),
        damage: impl IntoIterator<Item = Area>,
    ) -> Result<Paint<'_>>;
}

impl CanvasSdr for Canvas {
    fn begin_scene(&mut self) -> Result<Paint<'_>> {
        let graphics = self.graphics.clone();
        let command = self.slot.command();
        let extent = self.extent;
        let fresh = self.sdr.is_none();

        if fresh {
            self.sdr = Some(EffectImage::new(
                graphics.clone(),
                Kind::Sdr,
                extent.width,
                extent.height,
            )?);
        }

        let scene = self.sdr.as_ref().expect("created above");
        // SAFETY: `command` is this canvas's recording buffer, outside a render pass.
        unsafe {
            scene.barrier(
                command,
                if !scene.initialized {
                    Stage::Discard
                } else {
                    Stage::Preserve
                },
            );
        };
        let render_area = Rect2D {
            offset: Offset2D::default(),
            extent,
        };

        // SAFETY: the pass and framebuffer are this canvas's own; no pass is open.
        unsafe {
            begin(
                self,
                graphics.layer_pass(),
                scene.storage.framebuffer(),
                render_area,
            )
        };

        self.scene_pass = true;
        let origin = self.origin;
        Ok(Paint::new(self, origin, extent))
    }

    fn end_scene(&mut self) {
        let command = self.slot.command();

        // SAFETY: `begin_scene` began exactly one inline subpass.
        unsafe { (self.graphics.functions().end_pass)(command) };
        self.slot.gpu_boundary("gpu-sdr-scene");
        // SAFETY: `command` is this canvas's recording buffer, outside a render pass.
        unsafe {
            self.sdr
                .as_ref()
                .expect("the scene pass created it")
                .barrier(command, Stage::Written);
        };
    }

    fn submit_tuned(&mut self) -> Result<OwnedFd> {
        let pass = self.tune.pass.take();
        let damage = std::mem::take(&mut self.tune.damage);
        let shade = std::mem::take(&mut self.tune.shade);

        let result = (|| {
            let output = match pass {
                Some((lut, transform)) => {
                    self.tune_from_scene((lut, &transform), damage.iter().copied())?
                }
                None => self.begin_pass()?,
            };

            output.submit_with_overlay(&shade, std::iter::empty())
        })();

        self.tune.damage = damage;
        self.tune.shade = shade;
        self.tune.clear();
        result
    }

    fn tune_from_scene(
        &mut self,
        (lut, transform): (u32, &Color),
        damage: impl IntoIterator<Item = Area>,
    ) -> Result<Paint<'_>> {
        let graphics = self.graphics.clone();
        let command = self.slot.command();
        let full = self.visible();
        let Some(texture) = self.textures.get(&lut) else {
            return Err(Error::other("missing SDR correction texture"));
        };

        let pipeline = if texture.format() == Format::Rgba32Float.raw() {
            graphics.output_pipeline(OutputPipeline::IccSdr)?
        } else {
            graphics.output_pipeline(OutputPipeline::Sdr)?
        };
        let lut = texture.set(self.recording);
        let scene = self
            .sdr
            .as_ref()
            .ok_or_else(|| Error::other("tuning without a scene image"))?;
        let sets = [scene.storage.set(), lut];
        let layout = graphics.hdr().two_set_layout();
        let mut output = self.begin_pass()?;

        // SAFETY: both sets and the pipeline match this layout and render pass.
        // Resources remain owned by the canvas until the frame completes.
        unsafe {
            output.bind_pipeline(pipeline);
            graphics.bind_sets(command, layout, &sets);
            output.invalidate_sets();
            graphics.push_fragment(command, layout, transform);
        }

        // SAFETY: the pipeline and sets above remain bound throughout this pass.
        unsafe { output.draw_clips(full, damage)? };

        Ok(output)
    }
}

impl Light<'_> {
    /// After the code pass and the capture copy, for SDR outputs: shades the tuning
    /// damage from the scene image through its LUT and transform (requires
    /// `Uploads::scene`), then blends the display-only `shade` over the target.
    pub fn tune(
        &mut self,
        tuning: Option<(u32, Color, &[Area])>,
        shade: &[(Area, [f32; 4])],
    ) -> Result<()> {
        let canvas = &mut self.paint.canvas;

        if tuning.is_some() != canvas.scene_pass {
            return Err(Error::other(
                "tuning needs the scene image, and only tuning does",
            ));
        }

        canvas.tune.clear();
        if let Some((lut, color, damage)) = tuning {
            canvas.tune.pass = Some((lut, color));
            canvas.tune.damage.extend_from_slice(damage);
        }
        canvas.tune.shade.extend_from_slice(shade);

        Ok(())
    }
}
