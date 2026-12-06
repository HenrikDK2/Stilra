//! Compose the untuned scene once, then shade damaged output pixels with the
//! display matrix, reference white and per-channel ICC response.
use super::blur::begin;
use super::ffi::*;
use super::layers::{EffectImage, Kind, Stage};
use super::pipelines::{
    QUAD_VERTEX_COUNT, VK_PIPELINE_BIND_POINT_GRAPHICS, VK_SHADER_STAGE_FRAGMENT_BIT,
};

use super::{Area, Format, Paint, Uploads};
use crate::shaders::Color;
use std::io::{Error, Result};
use std::os::fd::OwnedFd;
use std::ptr::{from_ref, null};

impl Uploads<'_> {
    /// Paints the original scene and submits the tuned output. The LUT texture
    /// holds 256 RGB entries encoding the output profile's channel response.
    pub fn tuned_output(
        self,
        lut: u32,
        transform: &Color,
        damage: impl IntoIterator<Item = Area>,
        draw: impl FnOnce(&mut Paint<'_>) -> Result<()>,
        overlay: impl Iterator<Item = (Area, [f32; 4])>,
    ) -> Result<OwnedFd> {
        let canvas = self.canvas;
        let graphics = canvas.target.graphics.clone();
        let command = canvas.slot.command;
        let extent = canvas.target.extent;
        let Some(texture) = canvas.textures.get(&lut) else {
            return Err(Error::other("missing SDR correction texture"));
        };

        let pipeline = if texture.format == Format::Rgba32Float.raw() {
            graphics.hdr.icc_sdr
        } else {
            graphics.hdr.sdr
        };
        let lut = texture.set;
        let fresh = canvas.sdr.is_none();

        if fresh {
            canvas.sdr = Some(EffectImage::new(
                graphics.clone(),
                Kind::Sdr,
                extent.width,
                extent.height,
            )?);
        }

        let scene = canvas.sdr.as_ref().unwrap();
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

        begin(canvas, graphics.layer_pass, scene.framebuffer, render_area);
        let mut paint = Paint {
            canvas,
            extent,
            origin: (0, 0),
        };

        draw(&mut paint)?;
        let canvas = paint.canvas;

        // SAFETY: the scene pass is active and contains one inline subpass.
        unsafe { (graphics.functions.end_pass)(command) };
        canvas.slot.gpu_boundary("gpu-sdr-scene");
        let scene = canvas.sdr.as_ref().unwrap();
        scene.barrier(command, Stage::Written);
        let sets = [scene.set, lut];
        let layout = graphics.hdr.sdr_layout;
        let mut output = canvas.begin_pass();

        // SAFETY: both sets and the pipeline match this layout and render pass.
        // Resources remain owned by the canvas until the frame completes.
        unsafe {
            (graphics.functions.bind_pipeline)(command, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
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

        output.submit_with_overlay(overlay)
    }
}
