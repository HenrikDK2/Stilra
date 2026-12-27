//! Capture patches: offscreen layers copied over the capture readback after
//! the frame copy, so a capture shows other pixels than the display there
//! (what lies under content a capture hides). Effect images stay in `GENERAL`.
use super::blur::LayerImage;
use super::constants::{VK_ACCESS_TRANSFER_WRITE_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT};
use super::ffi::*;
use super::layers::Kind;
use super::staging::Staging;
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
    /// Whether any queued capture patch is a 10-bit `Kind::HdrLayer` that requires
    /// `HDR_TO_SDR` conversion rather than a raw BGRA8 transfer copy.
    pub(super) fn has_hdr_capture_patches(&self) -> bool {
        self.capture
            .patches
            .iter()
            .any(|patch| self.effects.get(patch.image).kind == Kind::HdrLayer)
    }

    /// Copies each BGRA8 patch layer into `staging`, packed like `area`, after the frame copy.
    /// `Kind::HdrLayer` patches are converted through `HDR_TO_SDR` in `record_hdr_sdr_capture`.
    pub(super) fn record_capture_patches(&self, staging: &Staging, area: Area) {
        let mut patches = self
            .capture
            .patches
            .iter()
            .filter(|patch| self.effects.get(patch.image).kind == Kind::Layer)
            .peekable();
        if patches.peek().is_none() {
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

        for patch in patches {
            let image = self.effects.get(patch.image).storage.image;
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

            self.record_codes(image, staging, &[copy]);
        }
    }
}
