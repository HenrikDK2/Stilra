//! Capture patches: offscreen layers copied over the capture readback after
//! the frame copy, so a capture shows other pixels than the display there
//! (what lies under content a capture hides). Effect images stay in `GENERAL`.
use super::blur::LayerImage;
use super::constants::{
    VK_ACCESS_MEMORY_WRITE_BIT, VK_ACCESS_TRANSFER_READ_BIT, VK_ACCESS_TRANSFER_WRITE_BIT,
    VK_IMAGE_LAYOUT_GENERAL, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_QUEUE_FAMILY_IGNORED,
};
use super::ffi::*;
use super::staging::Staging;
use super::texture::{color_range, record_image_barrier};
use super::upload_region::region_copy;

use super::{Area, Canvas, Uploads};
use std::io::{Error, Result};
use std::ptr::null;

/// Bytes per BGRA8 pixel.
const BYTES_PER_PIXEL: u64 = 4;

impl Uploads<'_> {
    /// The capture readback of this frame shows `layer` over its area instead
    /// of the frame. The area must lie inside the readback area.
    pub fn patch_capture(&mut self, layer: LayerImage) -> Result<()> {
        let canvas = &mut self.canvas;
        let Some(capture) = canvas.capture.area else {
            return Err(Error::other("capture patch without a capture readback"));
        };

        if !super::readback::inside(layer.area, capture) {
            return Err(Error::other("capture patch outside the readback"));
        }

        // Patch offsets use the stride of the bounding rectangle, including gaps.
        if canvas.capture.copies.len() > 1 {
            canvas.capture.single(capture);
        }
        canvas.capture.patches.push(layer);

        Ok(())
    }
}

impl Canvas {
    /// Copies each patch layer into `staging`, packed like `area`, after the frame copy.
    pub(super) fn record_capture_patches(&self, staging: &Staging, area: Area) {
        if self.capture.patches.is_empty() {
            return;
        }

        let graphics = &self.target.graphics;
        let command = self.slot.command;
        let ordered = MemoryBarrier {
            src_access_mask: VK_ACCESS_TRANSFER_WRITE_BIT,
            dst_access_mask: VK_ACCESS_TRANSFER_WRITE_BIT,
            ..Default::default()
        };

        // SAFETY: orders the frame copy before the patch copies into the same
        // staging bytes. One memory barrier, no buffer or image barriers.
        unsafe {
            (graphics.functions.barrier)(
                command,
                VK_PIPELINE_STAGE_TRANSFER_BIT,
                VK_PIPELINE_STAGE_TRANSFER_BIT,
                0,
                1,
                &ordered,
                0,
                null(),
                0,
                null(),
            );
        }

        for patch in &self.capture.patches {
            let image = self.effects.get(patch.image).storage.image;
            let barrier = ImageMemoryBarrier {
                src_access_mask: VK_ACCESS_MEMORY_WRITE_BIT,
                dst_access_mask: VK_ACCESS_TRANSFER_READ_BIT,
                old_layout: VK_IMAGE_LAYOUT_GENERAL,
                new_layout: VK_IMAGE_LAYOUT_GENERAL,
                src_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
                dst_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
                image,
                subresource_range: color_range(),
                ..Default::default()
            };

            let (x, y) = (
                u64::from((patch.area.x - area.x) as u32),
                u64::from((patch.area.y - area.y) as u32),
            );
            let copy = region_copy(
                (y * u64::from(area.width) + x) * BYTES_PER_PIXEL,
                area.width,
                Area {
                    x: 0,
                    y: 0,
                    width: patch.area.width,
                    height: patch.area.height,
                },
            );

            // SAFETY: recording outside any pass; the layer stays in GENERAL and
            // its finished pass wrote it. `patch_capture` checked that the rows
            // land inside the packed readback area.
            unsafe {
                record_image_barrier(graphics, command, &barrier);
                (graphics.functions.download)(
                    command,
                    image,
                    VK_IMAGE_LAYOUT_GENERAL,
                    staging.buffer,
                    1,
                    &copy,
                );
            }
        }
    }
}
