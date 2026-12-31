//! Code pass of the HDR output stage (output_stage.rs): ENCODE converts the
//! damaged light into ten-bit PQ codes, or COLOR_PQ already wrote them; then
//! captures, display-only codes and submission.
use crate::light::Light;
use crate::prelude::*;
pub mod area;
use super::blur::begin;
use super::canvas::{Area, Canvas, Paint};
use super::constants::{VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_GENERAL};
use super::ffi::*;
use super::layers::Stage;
use super::output_stage::before;
use super::pipelines::VK_PIPELINE_BIND_POINT_GRAPHICS;

use crate::shaders;
use std::io::{Error, Result};
use std::os::fd::OwnedFd;
use std::ptr::null_mut;

impl Light<'_> {
    /// Ends the light pass, PQ-encodes `damage`, records captures, draws the
    /// display-only `shown` codes (`frame` converts the SDR frame) and the
    /// `overlay` rects, and submits the frame. Encoded light already wrote the
    /// codes of `damage`.
    pub fn submit(
        self,
        damage: impl IntoIterator<Item = Area>,
        icc: Option<(u32, &shaders::Color)>,
        (frame, shown): (&shaders::Color, &[crate::display_codes::Shown]),
        overlay: impl Iterator<Item = (Area, [f32; 4])>,
    ) -> Result<OwnedFd> {
        let Light { paint, direct } = self;
        let Paint { canvas, extent, .. } = paint;
        let graphics = canvas.graphics.clone();
        let functions = &graphics.functions();
        let command = canvas.slot.command();

        // SAFETY: `Paint::light` began exactly one inline subpass.
        unsafe { (functions.end_pass)(command) };

        let framebuffer = match direct {
            Some(_) if icc.is_some() => {
                return Err(Error::other("encoded light cannot apply an ICC cube"));
            }
            Some(framebuffer) => framebuffer,
            None => {
                canvas.slot.gpu_boundary("gpu-hdr-light");
                let stage = canvas.hdr.as_mut().expect("a light pass has a stage");
                let light = stage
                    .light_image()
                    .expect("an indirect pass drew into the light image");
                // SAFETY: `command` is this canvas's recording buffer, outside a render pass.
                unsafe {
                    light.barrier(command, Stage::Written);
                };

                let light = light.storage.set();
                // Keep arbitrary iterators single-pass. Buffer at most the usual
                // damage budget, replaying the prefix even on full-area fallback.
                let mut damage = damage.into_iter().fuse().peekable();
                let mut clips = [Area {
                    x: 0,
                    y: 0,
                    width: 0,
                    height: 0,
                }; 64];
                let preserved = stage.written
                    && stage.codes.is_some()
                    && shown.is_empty()
                    && overlay.size_hint().1 == Some(0)
                    && damage.size_hint().1.is_some_and(|n| n <= clips.len());
                // opt-switch: owner=gpu since=2026-12-20
                let (region, count) = area::damage_region(
                    canvas,
                    extent,
                    graphics.hdr().granularity(),
                    preserved,
                    &mut damage,
                    &mut clips,
                );
                let framebuffer = canvas.begin_codes(region);
                canvas.encode(light, clips[..count].iter().copied().chain(damage), icc)?;
                // SAFETY: the code pass began above as exactly one inline subpass.
                unsafe { (functions.end_pass)(command) };
                framebuffer
            }
        };
        canvas.slot.gpu_boundary("gpu-hdr-code");

        if !canvas.scene_pass {
            canvas.transition(
                VK_IMAGE_LAYOUT_GENERAL,
                VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
            );
        }

        canvas.direct_codes = Some(direct.is_some());
        canvas.record_capture_codes()?;
        // SAFETY: the code framebuffer of this canvas at `extent`; no pass is open.
        unsafe { canvas.after_capture(framebuffer, extent, (frame, shown), overlay) }?;

        if canvas.tune.is_active() {
            canvas.submit_tuned()
        } else {
            canvas.submit_frame()
        }
    }
}

/// `Canvas` methods of this module.
pub trait CanvasOutputEncode {
    /// A subarea applies only to the persistent code image after initialization.
    fn begin_codes(&mut self, region: Option<Rect2D>) -> Handle;

    /// ENCODE (or ICC) of the finished `light` under every `damage` rect.
    fn encode(
        &mut self,
        light: Handle,
        damage: impl IntoIterator<Item = Area>,
        icc: Option<(u32, &shaders::Color)>,
    ) -> Result<()>;

    fn code_image(&self) -> Option<Handle>;
}

impl CanvasOutputEncode for Canvas {
    fn begin_codes(&mut self, region: Option<Rect2D>) -> Handle {
        let stage = self.hdr.as_ref().expect("a light pass has a stage");
        let framebuffer = if let Some(codes) = &stage.codes {
            // SAFETY: `command` is this canvas's recording buffer, outside a render pass.
            unsafe {
                codes.barrier(self.slot.command(), before(stage.written));
            };
            codes.storage.framebuffer()
        } else {
            self.acquire_pq();
            self.pq_chain[self.current].framebuffer()
        };

        let render_area = region.unwrap_or(Rect2D {
            offset: Offset2D::default(),
            extent: self.extent,
        });

        // SAFETY: the pass and framebuffer are this canvas's own; no pass is open.
        unsafe { begin(self, self.graphics.hdr().pass(), framebuffer, render_area) };
        framebuffer
    }

    fn encode(
        &mut self,
        light: Handle,
        damage: impl IntoIterator<Item = Area>,
        icc: Option<(u32, &shaders::Color)>,
    ) -> Result<()> {
        let graphics = self.graphics.clone();
        let functions = &graphics.functions();
        let command = self.slot.command();

        let cube = icc
            .map(|(texture, _)| {
                self.textures
                    .get(&texture)
                    .map(|texture| texture.set(self.recording))
                    .ok_or_else(|| Error::other("unknown ICC texture"))
            })
            .transpose()?;
        let sets = [light, cube.unwrap_or(null_mut())];
        let count = if cube.is_some() { 2 } else { 1 };

        let (pipeline, layout) = graphics.encode_pipeline(cube.is_some())?;

        // SAFETY: the active code pass matches the pipeline. The sets sample
        // the finished light and the optional cube and live through submission.
        unsafe {
            (functions.bind_pipeline)(command, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
            graphics.bind_sets(command, layout, &sets[..count]);

            if let Some((_, params)) = icc {
                graphics.push_fragment(command, layout, params);
            }
        }

        let (origin, extent, output) = (self.origin, self.extent, self.visible());
        let mut paint = Paint::new(self, origin, extent);

        // SAFETY: the pipeline and sets above remain bound throughout this pass.
        unsafe { paint.draw_clips(output, damage)? };

        Ok(())
    }

    fn code_image(&self) -> Option<Handle> {
        self.hdr.as_ref().and_then(|stage| {
            stage
                .codes
                .as_ref()
                .map(|codes| codes.storage.image())
                .or_else(|| self.pq_chain.get(self.current).map(|target| target.image()))
        })
    }
}
