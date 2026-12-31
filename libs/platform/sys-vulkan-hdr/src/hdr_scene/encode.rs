//! Scanout PQ encoding (`ENCODE_HDR` / `ICC_HDR`), post-capture display-only
//! overlays, and submission of the unified 10-bpc Gamma 2.2 HDR scene pass.
use super::super::blur::begin;
use super::super::canvas::{Area, Canvas, Paint};
use super::super::constants::VK_IMAGE_LAYOUT_GENERAL;
use super::super::ffi::*;
use super::super::hdr_scene_pipelines::HdrScenePipeline;
use super::super::layers::Stage;
use super::super::output_encode::area;
use super::super::pipelines::VK_PIPELINE_BIND_POINT_GRAPHICS;
use super::{HdrSceneParams, HdrSceneSubmit};
use crate::prelude::*;
use crate::shaders;
use std::io::{Error, Result};
use std::os::fd::OwnedFd;
use std::ptr::null_mut;

/// `Paint` methods of this module.
pub trait PaintEncode {
    /// Ends the unified Gamma 2.2 HDR scene pass, converts clean captures when active,
    /// PQ-encodes `damage` via `ENCODE_HDR` or `ICC_HDR`, applies any `post_capture`
    /// display-only overlays, and submits the frame.
    fn submit_hdr_scene(
        self,
        damage: impl IntoIterator<Item = Area>,
        submit: HdrSceneSubmit<'_>,
    ) -> Result<OwnedFd>;
}

impl PaintEncode for Paint<'_> {
    fn submit_hdr_scene(
        self,
        damage: impl IntoIterator<Item = Area>,
        submit: HdrSceneSubmit<'_>,
    ) -> Result<OwnedFd> {
        let Some(params) = self.hdr_scene else {
            return Err(Error::other("submit_hdr_scene requires an HDR scene pass"));
        };

        if !self.canvas.hdr_scene_pass {
            return Err(Error::other(
                "submit_hdr_scene cannot submit an offscreen layer",
            ));
        }

        let Paint { canvas, extent, .. } = self;
        let graphics = canvas.graphics.clone();
        let command = canvas.slot.command();

        // SAFETY: `begin_hdr_scene` entered exactly one inline subpass.
        unsafe { (graphics.functions().end_pass)(command) };
        canvas.slot.gpu_boundary("gpu-hdr-scene");
        // SAFETY: `command` is this canvas's recording buffer, outside a render pass.
        unsafe {
            canvas
                .hdr
                .as_ref()
                .expect("HDR stage exists")
                .scene
                .hdr_scene
                .as_ref()
                .expect("HDR scene exists")
                .barrier(command, Stage::Written);
        };

        canvas.record_hdr_sdr_capture(submit.sdr_capture)?;

        let mut damage = damage.into_iter().fuse().peekable();
        let mut clips = [Area {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        }; 64];
        let stage = canvas.hdr.as_ref().expect("HDR stage exists");
        let preserved = stage.written
            && stage.codes.is_some()
            && submit.post_capture.is_empty()
            && damage.size_hint().1.is_some_and(|n| n <= clips.len());
        let (region, count) = area::damage_region(
            canvas,
            extent,
            graphics.hdr().granularity(),
            preserved,
            &mut damage,
            &mut clips,
        );

        let framebuffer = canvas.begin_codes(region);
        canvas.encode_hdr_scene(
            params,
            clips[..count].iter().copied().chain(damage),
            submit.icc,
            submit.dither,
        )?;
        // SAFETY: `begin_codes` entered one inline subpass above.
        unsafe { (graphics.functions().end_pass)(command) };
        canvas.slot.gpu_boundary("gpu-hdr-code");

        canvas.direct_codes = Some(true);
        canvas.record_capture_codes()?;
        // SAFETY: the code framebuffer of this canvas at `extent`; no pass is open.
        unsafe { canvas.apply_hdr_post_capture(params, framebuffer, extent, &submit) }?;
        canvas.submit_recorded_frame()
    }
}

/// `Canvas` methods of this module.
pub trait CanvasEncode {
    fn encode_hdr_scene(
        &mut self,
        params: HdrSceneParams,
        damage: impl IntoIterator<Item = Area>,
        icc: Option<u32>,
        dither: bool,
    ) -> Result<()>;

    /// # Safety
    /// `framebuffer` is a live framebuffer of the code pass, and the slot records outside
    /// a render pass.
    unsafe fn apply_hdr_post_capture(
        &mut self,
        params: HdrSceneParams,
        framebuffer: Handle,
        extent: Extent2D,
        submit: &HdrSceneSubmit<'_>,
    ) -> Result<()>;
}

impl CanvasEncode for Canvas {
    fn encode_hdr_scene(
        &mut self,
        params: HdrSceneParams,
        damage: impl IntoIterator<Item = Area>,
        icc: Option<u32>,
        dither: bool,
    ) -> Result<()> {
        let graphics = self.graphics.clone();
        let command = self.slot.command();
        let scene_set = self
            .hdr
            .as_ref()
            .expect("HDR stage exists")
            .scene
            .hdr_scene
            .as_ref()
            .expect("HDR scene exists")
            .storage
            .set();
        let cube = icc
            .map(|id| {
                self.textures
                    .get(&id)
                    .map(|texture| texture.set(self.recording))
                    .ok_or_else(|| Error::other("unknown ICC texture"))
            })
            .transpose()?;

        let (pipeline, layout, sets, count) = match cube {
            Some(cube) => (
                graphics.hdr_scene_pipeline(HdrScenePipeline::Icc)?,
                graphics.hdr().two_set_layout(),
                [scene_set, cube],
                2,
            ),
            None => (
                graphics.hdr_scene_pipeline(HdrScenePipeline::Encode)?,
                graphics.layout(),
                [scene_set, null_mut()],
                1,
            ),
        };

        let push = shaders::EncodeHdr {
            peak_comp: params.peak_comp,
            flags: if dither { shaders::HDR_FLAG_DITHER } else { 0 },
        };

        // SAFETY: the active code pass matches `pipeline`; sets sample `hdr_scene`
        // (and optional ICC cube) in `GENERAL` through submission.
        unsafe {
            (graphics.functions().bind_pipeline)(
                command,
                VK_PIPELINE_BIND_POINT_GRAPHICS,
                pipeline,
            );
            graphics.bind_sets(command, layout, &sets[..count]);
            graphics.push_fragment(command, layout, &push);
        }

        let (origin, extent, output) = (self.origin, self.extent, self.visible());
        let mut paint = Paint::new(self, origin, extent);
        // SAFETY: pipeline and sets above stay bound throughout the draw loop.
        unsafe { paint.draw_clips(output, damage)? };
        Ok(())
    }

    unsafe fn apply_hdr_post_capture(
        &mut self,
        params: HdrSceneParams,
        framebuffer: Handle,
        extent: Extent2D,
        submit: &HdrSceneSubmit<'_>,
    ) -> Result<()> {
        let post = &submit.post_capture;
        if post.is_empty() {
            return Ok(());
        }

        let graphics = self.graphics.clone();
        let command = self.slot.command();
        let render_area = Rect2D {
            offset: Offset2D::default(),
            extent,
        };

        let reencode = !post.shade.is_empty() || !post.sprites.is_empty();
        if reencode {
            let pass = graphics.hdr_scene_pass()?;
            let scene_fb = {
                let scene = self
                    .hdr
                    .as_ref()
                    .expect("HDR stage")
                    .scene
                    .hdr_scene
                    .as_ref()
                    .expect("HDR scene");
                // SAFETY: `command` is this canvas's recording buffer, outside a render pass.
                unsafe {
                    scene.barrier(command, Stage::Preserve);
                };
                scene.storage.framebuffer()
            };
            // SAFETY: the pass and framebuffer are this canvas's own; no pass is open.
            unsafe { begin(self, pass, scene_fb, render_area) };
            let origin = self.origin;
            let mut paint = Paint::new_hdr(self, origin, extent, params);
            for &(clip, rgba) in post.shade {
                paint.fill(clip, rgba)?;
            }

            for &(texture, viewport, clip) in post.sprites {
                paint.blit(texture, viewport, clip, 1.0)?;
            }

            // SAFETY: `begin` entered one inline subpass above.
            unsafe { (graphics.functions().end_pass)(command) };
            // SAFETY: `command` is this canvas's recording buffer, outside a render pass.
            unsafe {
                self.hdr
                    .as_ref()
                    .expect("HDR stage")
                    .scene
                    .hdr_scene
                    .as_ref()
                    .expect("HDR scene")
                    .barrier(command, Stage::Written);
            };
        }

        let code_image = self.code_image().expect("encoded output");
        // SAFETY: the code image is this canvas's, in GENERAL; the slot records outside a pass.
        unsafe {
            self.transition_image(code_image, VK_IMAGE_LAYOUT_GENERAL, VK_IMAGE_LAYOUT_GENERAL)
        };

        // SAFETY: the pass and framebuffer are this canvas's own; no pass is open.
        unsafe { begin(self, graphics.hdr().pass(), framebuffer, render_area) };

        if reencode {
            self.encode_hdr_scene(params, post.reencoded(), submit.icc, submit.dither)?;
        }

        if !post.overlay.is_empty() {
            let origin = self.origin;
            let mut paint = Paint::new(self, origin, extent);
            for &(clip, color) in post.overlay {
                paint.overwrite(clip, color)?;
            }
        }

        // SAFETY: `begin` entered one inline subpass above.
        unsafe { (graphics.functions().end_pass)(command) };
        self.slot.gpu_boundary("gpu-display-overlay");
        Ok(())
    }
}
