//! Paint solid display-only rectangles after the capture transfer.

use super::constants::VK_IMAGE_ASPECT_COLOR_BIT;
use super::{Area, Paint, ffi::*};
use crate::prelude::*;
use std::io::{Error, Result};

#[repr(C)]
struct ClearAttachment {
    aspect: u32,
    attachment: u32,
    color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ClearRect {
    rect: Rect2D,
    base_layer: u32,
    layers: u32,
}

/// `Paint` methods of this module.
pub trait PaintDisplayOverlay {
    /// Overwrite a rectangle on either an SDR or a PQ color attachment.
    fn overwrite(&mut self, area: Area, color: [f32; 4]) -> Result<()>;

    fn clear_rect(&self, area: Area) -> Result<ClearRect>;

    fn clear_rects(&self, rects: &[ClearRect], color: [f32; 4]);

    /// Submit and draw display decorations after recording the clean scene: `shade`
    /// fills blend premultiplied colors over it, then `overlay` rects overwrite it.
    /// The caller must repaint all previously decorated pixels before submitting.
    fn submit_with_overlay(
        self,
        shade: &[(Area, [f32; 4])],
        overlay: impl Iterator<Item = (Area, [f32; 4])>,
    ) -> Result<std::os::fd::OwnedFd>;
}

impl PaintDisplayOverlay for Paint<'_> {
    #[inline]
    fn overwrite(&mut self, area: Area, color: [f32; 4]) -> Result<()> {
        let rect = self.clear_rect(area)?;
        self.clear_rects(std::slice::from_ref(&rect), color);

        Ok(())
    }

    fn clear_rect(&self, area: Area) -> Result<ClearRect> {
        let x = area.x.checked_sub(self.origin.0);
        let y = area.y.checked_sub(self.origin.1);

        let Some((x, y)) = x.zip(y) else {
            return Err(Error::other("clear rectangle outside attachment"));
        };

        if area.width == 0
            || area.height == 0
            || x < 0
            || y < 0
            || u64::from(x as u32) + u64::from(area.width) > u64::from(self.extent.width)
            || u64::from(y as u32) + u64::from(area.height) > u64::from(self.extent.height)
        {
            return Err(Error::other("clear rectangle outside attachment"));
        }

        Ok(ClearRect {
            rect: Rect2D {
                offset: Offset2D { x, y },
                extent: Extent2D {
                    width: area.width,
                    height: area.height,
                },
            },
            base_layer: 0,
            layers: 1,
        })
    }

    fn clear_rects(&self, rects: &[ClearRect], color: [f32; 4]) {
        let attachment = ClearAttachment {
            aspect: VK_IMAGE_ASPECT_COLOR_BIT,
            attachment: 0,
            color,
        };

        let functions = &self.canvas.graphics.functions();

        // SAFETY: active pass has one color attachment and layer; the nonempty
        // rectangles are within its render area. Both records have Vulkan's C layout.
        unsafe {
            (functions.clear_attachments)(
                self.canvas.slot.command(),
                1,
                std::ptr::from_ref(&attachment).cast(),
                rects.len() as u32,
                rects.as_ptr().cast(),
            )
        };
    }

    fn submit_with_overlay(
        self,
        shade: &[(Area, [f32; 4])],
        overlay: impl Iterator<Item = (Area, [f32; 4])>,
    ) -> Result<std::os::fd::OwnedFd> {
        self.canvas.ensure_sdr_pass("submit_with_overlay")?;

        let mut overlay = overlay.peekable();

        let sprites = std::mem::take(&mut self.canvas.mirror.sprites);

        if overlay.peek().is_none() && shade.is_empty() && sprites.is_empty() {
            return self.submit();
        }

        let canvas = self.canvas;

        // SAFETY: the previous paint entered one inline pass.
        unsafe { (canvas.graphics.functions().end_pass)(canvas.slot.command()) };
        canvas.slot.gpu_boundary("gpu-scene");
        canvas.record_capture();
        let mut paint = canvas.begin_pass()?;

        for &(area, color) in shade {
            paint.fill(area, color)?;
        }

        while let Some((area, color)) = overlay.next() {
            let mut rects = [paint.clear_rect(area)?; 8];
            let mut count = 1;

            // Preserve the order of different colors where share rings overlap.
            while count < rects.len() && overlay.peek().is_some_and(|&(_, next)| color == next) {
                let (area, _) = overlay.next().expect("peeked");
                rects[count] = paint.clear_rect(area)?;
                count += 1;
            }

            paint.clear_rects(&rects[..count], color);
        }

        // The pointer the plane could not take, over the shaded frame.
        for (texture, viewport, clip) in sprites {
            paint.blit(texture, viewport, clip, 1.0)?;
        }

        let canvas = paint.canvas;

        // SAFETY: begin_pass entered one inline pass.
        unsafe { (canvas.graphics.functions().end_pass)(canvas.slot.command()) };
        canvas.slot.gpu_boundary("gpu-display-overlay");
        canvas.submit_recorded_frame()
    }
}
