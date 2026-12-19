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
use super::pipelines::{
    QUAD_VERTEX_COUNT, VK_PIPELINE_BIND_POINT_GRAPHICS, VK_SHADER_STAGE_FRAGMENT_BIT,
};

use super::output_stage::Light;
use super::{Area, Canvas, Format, Paint, Uploads};
use crate::shaders::Color;
use std::io::{Error, Result};
use std::os::fd::OwnedFd;
use std::ptr::{from_ref, null};

/// What a light pass draws for SDR outputs after its code pass and the capture copy.
#[derive(Default)]
pub(super) struct Tune {
    /// The tuning LUT and transform, reading the scene image.
    pass: Option<(u32, Color)>,
    /// Damage rects shaded by `pass`; storage is reused across frames.
    damage: Vec<Area>,
    /// Display-only fills blended over the target (a veil captures must not show).
    shade: Vec<(Area, [f32; 4])>,
}

impl Tune {
    pub(super) fn clear(&mut self) {
        self.pass = None;
        self.damage.clear();
        self.shade.clear();
    }

    pub(super) fn is_active(&self) -> bool {
        self.pass.is_some() || !self.shade.is_empty()
    }
}

impl<'a> Uploads<'a> {
    /// Paints the original scene and submits the tuned output, `shade` blended over
    /// it (display-only). The LUT texture holds 256 RGB entries encoding the output
    /// profile's channel response.
    pub fn tuned_output(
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

    /// Begins the untuned scene pass into the scene image, for an HDR output beside
    /// tuned SDR outputs: `Paint::light` then samples the scene image.
    pub fn scene(self) -> Result<Paint<'a>> {
        let canvas = self.canvas;
        let paint = canvas.begin_scene()?;
        paint.canvas.scene_light = true;

        Ok(paint)
    }
}

impl Canvas {
    /// Begins a pass into the persistent scene image, made on first use.
    fn begin_scene(&mut self) -> Result<Paint<'_>> {
        let graphics = self.target.graphics.clone();
        let command = self.slot.command;
        let extent = self.target.extent;
        let fresh = self.sdr.is_none();

        if fresh {
            self.sdr = Some(EffectImage::new(
                graphics.clone(),
                Kind::Sdr,
                extent.width,
                extent.height,
            )?);
        }

        let scene = self.sdr.as_ref().unwrap();
        scene.barrier(
            command,
            if fresh {
                Stage::Discard
            } else {
                Stage::Preserve
            },
        );
        let render_area = Rect2D {
            offset: Offset2D::default(),
            extent,
        };

        begin(self, graphics.layer_pass, scene.framebuffer, render_area);

        Ok(Paint::new(self, (0, 0), extent))
    }

    /// Ends the scene pass and makes the scene image readable.
    pub(super) fn end_scene(&mut self) {
        let command = self.slot.command;

        // SAFETY: `begin_scene` began exactly one inline subpass.
        unsafe { (self.target.graphics.functions.end_pass)(command) };
        self.slot.gpu_boundary("gpu-sdr-scene");
        self.sdr.as_ref().unwrap().barrier(command, Stage::Written);
    }

    /// Runs the SDR output passes a light pass recorded (`Light::tune`), then submits.
    pub(super) fn submit_tuned(&mut self) -> Result<OwnedFd> {
        let pass = self.tune.pass.take();
        let damage = std::mem::take(&mut self.tune.damage);
        let shade = std::mem::take(&mut self.tune.shade);

        let result = (|| {
            let output = match pass {
                Some((lut, transform)) => {
                    self.tune_from_scene((lut, &transform), damage.iter().copied())?
                }
                None => self.begin_pass(),
            };

            output.submit_with_overlay(&shade, std::iter::empty())
        })();

        self.tune.damage = damage;
        self.tune.shade = shade;
        self.tune.clear();
        result
    }

    /// Begins the output pass and shades `damage` from the finished scene image.
    fn tune_from_scene(
        &mut self,
        (lut, transform): (u32, &Color),
        damage: impl IntoIterator<Item = Area>,
    ) -> Result<Paint<'_>> {
        let graphics = self.target.graphics.clone();
        let command = self.slot.command;
        let extent = self.target.extent;
        let Some(texture) = self.textures.get(&lut) else {
            return Err(Error::other("missing SDR correction texture"));
        };

        let pipeline = if texture.format == Format::Rgba32Float.raw() {
            graphics.output_pipeline(OutputPipeline::IccSdr)?
        } else {
            graphics.output_pipeline(OutputPipeline::Sdr)?
        };
        let lut = texture.set(self.recording);
        let scene = self
            .sdr
            .as_ref()
            .ok_or_else(|| Error::other("tuning without a scene image"))?;
        let sets = [scene.set, lut];
        let layout = graphics.hdr.two_set_layout;
        let mut output = self.begin_pass();

        // SAFETY: both sets and the pipeline match this layout and render pass.
        // Resources remain owned by the canvas until the frame completes.
        unsafe {
            output.bind_pipeline(pipeline);
            (graphics.functions.bind_set)(
                command,
                VK_PIPELINE_BIND_POINT_GRAPHICS,
                layout,
                0,
                2,
                sets.as_ptr(),
                0,
                null(),
            );
            output.invalidate_sets();
            (graphics.functions.push)(
                command,
                layout,
                VK_SHADER_STAGE_FRAGMENT_BIT,
                0,
                size_of::<Color>() as u32,
                from_ref(transform).cast(),
            );
        }

        let full = Area {
            x: 0,
            y: 0,
            width: extent.width,
            height: extent.height,
        };

        for clip in damage {
            output.set_area(full, clip)?;

            // SAFETY: compatible pipeline and descriptor sets are bound inside the output pass.
            unsafe { (graphics.functions.draw)(command, QUAD_VERTEX_COUNT, 1, 0, 0) };
        }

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

        if tuning.is_some() != canvas.scene_light {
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
