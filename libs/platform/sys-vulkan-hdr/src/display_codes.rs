//! Display-only PQ codes (DISPLAY), drawn into the encoded output after captures
//! copied it: the veil and the software pointer, blended on eight-bit SDR codes
//! before the PQ conversion as the CPU path does. Captures never see them; the
//! caller damages their rectangles on the next frame so ENCODE rewrites them.
use super::blur::begin;
use super::canvas::{Area, Canvas, Paint};
use super::constants::{VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_GENERAL};
use super::ffi::{Extent2D, Handle, Offset2D, Rect2D};
use super::hdr_pipelines::OutputPipeline;
use super::pipelines::QUAD_VERTEX_COUNT;
use crate::prelude::*;
use crate::shaders;
use std::io::{Error, Result};

/// One display-only draw.
#[derive(Clone, Copy)]
pub enum Shown {
    /// The SDR frame's codes inside `clip`, darkened by `alpha` (0-255) in signal space.
    Veil { clip: Area, alpha: u8 },
    /// Premultiplied texture `texture` stretched over `viewport`, clipped to `clip`.
    /// Over SDR content (`over_codes` false) it blends over the frame's codes
    /// darkened by `veil`; over HDR content its PQ codes blend over the encoded light.
    Sprite {
        texture: u32,
        viewport: Area,
        clip: Area,
        veil: u8,
        over_codes: bool,
    },
}

/// `Canvas` methods of this module.
pub trait CanvasDisplayCodes {
    /// After captures copied the encoded output into `framebuffer`: draws the
    /// display-only `shown` codes (`frame` converts the SDR frame) and the
    /// `overlay` rects in one code pass.
    /// # Safety
    /// `framebuffer` is a live framebuffer of the code pass over `extent`, and the slot
    /// records outside a render pass.
    unsafe fn after_capture(
        &mut self,
        framebuffer: Handle,
        extent: Extent2D,
        frame_shown: (&shaders::Color, &[Shown]),
        overlay: impl Iterator<Item = (Area, [f32; 4])>,
    ) -> Result<()>;
}

impl CanvasDisplayCodes for Canvas {
    unsafe fn after_capture(
        &mut self,
        framebuffer: Handle,
        extent: Extent2D,
        (frame, shown): (&shaders::Color, &[Shown]),
        overlay: impl Iterator<Item = (Area, [f32; 4])>,
    ) -> Result<()> {
        let mut overlay = overlay.peekable();

        if overlay.peek().is_none() && shown.is_empty() {
            return Ok(());
        }

        let graphics = self.graphics.clone();
        let command = self.slot.command();
        let image = self.code_image().expect("encoded output");
        // SAFETY: the code image is this canvas's, in GENERAL; the slot records outside a pass.
        unsafe { self.transition_image(image, VK_IMAGE_LAYOUT_GENERAL, VK_IMAGE_LAYOUT_GENERAL) };

        // DISPLAY samples the SDR frame: the target, or the scene image (in GENERAL).
        let sampled = !shown.is_empty() && !self.scene_pass;

        if sampled {
            self.transition(
                VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                VK_IMAGE_LAYOUT_GENERAL,
            );
        }

        let render_area = Rect2D {
            offset: Offset2D::default(),
            extent,
        };

        // SAFETY: the pass and framebuffer are this canvas's own; no pass is open.
        unsafe { begin(self, graphics.hdr().pass(), framebuffer, render_area) };
        let origin = self.origin;
        let mut paint = Paint::new(self, origin, extent);

        if !shown.is_empty() {
            paint.display(frame, shown)?;
        }

        for (area, color) in overlay {
            paint.overwrite(area, color)?;
        }

        // SAFETY: begin entered exactly one inline code pass.
        unsafe { (graphics.functions().end_pass)(command) };
        self.slot.gpu_boundary("gpu-display-overlay");

        if sampled {
            self.transition(
                VK_IMAGE_LAYOUT_GENERAL,
                VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
            );
        }

        Ok(())
    }
}

/// `Paint` methods of this module.
pub trait PaintDisplayCodes {
    /// Records `shown` inside the active code pass; `transform` converts the SDR frame.
    fn display(&mut self, transform: &shaders::Color, shown: &[Shown]) -> Result<()>;

    fn texture_set(&self, id: u32) -> Result<Handle>;
}

impl PaintDisplayCodes for Paint<'_> {
    fn display(&mut self, transform: &shaders::Color, shown: &[Shown]) -> Result<()> {
        let graphics = self.canvas.graphics.clone();
        let functions = &graphics.functions();
        let command = self.canvas.slot.command();
        let stage = self
            .canvas
            .hdr
            .as_ref()
            .ok_or_else(|| Error::other("display codes without an output stage"))?;
        // Encoded light has no light image; only CODES sprites read it.
        let (frame, light) = (
            stage.frame_set(),
            stage
                .light_set()
                .filter(|_| self.canvas.direct_codes == Some(false)),
        );

        let pipeline = graphics.output_pipeline(OutputPipeline::Display)?;

        // SAFETY: the code pass is active and DISPLAY matches it.
        unsafe { self.bind_pipeline(pipeline) };

        for &item in shown {
            let (viewport, clip, sprite, veil, mode) = match item {
                Shown::Veil { clip, alpha } => (clip, clip, frame, alpha, 0.),
                Shown::Sprite {
                    texture,
                    viewport,
                    clip,
                    veil,
                    over_codes,
                } => {
                    if over_codes && light.is_none() {
                        return Err(Error::other("sprite over codes without the light image"));
                    }
                    let set = self.texture_set(texture)?;
                    (viewport, clip, set, veil, if over_codes { 2. } else { 1. })
                }
            };

            if clip.width == 0 || clip.height == 0 {
                continue;
            }

            let mut push = *transform;
            push.rows[0][3] = f32::from(veil);
            push.rows[1][3] = mode;
            let sets = [frame, light.unwrap_or(frame), sprite];
            self.set_area(viewport, clip)?;

            // SAFETY: the sets sample the canvas target and the light image (both in
            // GENERAL) and a live texture through completion; the push matches COLOR.
            unsafe {
                graphics.bind_sets(command, graphics.hdr().display_layout(), &sets);
                self.invalidate_sets();
                graphics.push_fragment(command, graphics.hdr().display_layout(), &push);
                (functions.draw)(command, QUAD_VERTEX_COUNT, 1, 0, 0);
            }
        }

        Ok(())
    }

    #[inline]
    fn texture_set(&self, id: u32) -> Result<Handle> {
        self.canvas
            .textures
            .get(&id)
            .map(|texture| texture.set(self.canvas.recording))
            .ok_or_else(|| Error::other("unknown texture"))
    }
}
