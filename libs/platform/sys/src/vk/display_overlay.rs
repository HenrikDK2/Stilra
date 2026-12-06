//! Paint solid display-only rectangles after the capture transfer.

use super::{Area, Paint, ffi::*};
use std::io::{Error, Result};

#[repr(C)]
struct ClearAttachment {
    aspect: u32,
    attachment: u32,
    color: [f32; 4],
}

#[repr(C)]
struct ClearRect {
    rect: Rect2D,
    base_layer: u32,
    layers: u32,
}

impl Paint<'_> {
    /// Overwrite a rectangle on either an SDR or a PQ color attachment.
    pub fn overwrite(&mut self, area: Area, color: [f32; 4]) -> Result<()> {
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

        let attachment = ClearAttachment {
            aspect: super::texture::VK_IMAGE_ASPECT_COLOR_BIT,
            attachment: 0,
            color,
        };

        let rect = ClearRect {
            rect: Rect2D {
                offset: Offset2D { x, y },
                extent: Extent2D {
                    width: area.width,
                    height: area.height,
                },
            },
            base_layer: 0,
            layers: 1,
        };

        let functions = &self.canvas.target.graphics.functions;

        // SAFETY: active pass has one color attachment and layer; the nonempty
        // rectangle is within its render area. Both records have Vulkan's C layout.
        unsafe {
            (functions.clear_attachments)(
                self.canvas.slot.command,
                1,
                std::ptr::from_ref(&attachment).cast(),
                1,
                std::ptr::from_ref(&rect).cast(),
            )
        };

        Ok(())
    }

    /// Submit and draw display decorations after recording the clean scene.
    /// The caller must repaint all previously decorated pixels before submitting.
    pub fn submit_with_overlay(
        self,
        overlay: impl Iterator<Item = (Area, [f32; 4])>,
    ) -> Result<std::os::fd::OwnedFd> {
        let mut overlay = overlay.peekable();

        if overlay.peek().is_none() {
            return self.submit();
        }

        let canvas = self.canvas;

        // SAFETY: the previous paint entered one inline pass.
        unsafe { (canvas.target.graphics.functions.end_pass)(canvas.slot.command) };
        canvas.slot.gpu_boundary("gpu-scene");
        canvas.record_capture();
        let mut paint = canvas.begin_pass();

        for (area, color) in overlay {
            paint.overwrite(area, color)?;
        }

        // SAFETY: begin_pass entered one inline pass.
        unsafe { (canvas.target.graphics.functions.end_pass)(canvas.slot.command) };
        canvas.slot.gpu_boundary("gpu-display-overlay");
        canvas.submit_recorded_frame()
    }
}
