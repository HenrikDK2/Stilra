//! Displayed-frame mirror for CPU-mapped scanout buffers (KMS dumb buffers), for
//! display hardware that cannot scan out the renderer's own images (lavapipe on a
//! real card). Each submission copies its damaged regions of the finished frame, after
//! display-only draws, into one persistent host mapping laid out as the frame; the
//! caller copies from it into the scanout buffer once the fence signals.
//!
//! The SDR display pass also blits pointer sprites here (`display_sprites`): a cursor
//! the plane cannot take is drawn by Vulkan after captures copied the frame.
use super::constants::{
    VK_BUFFER_USAGE_TRANSFER_DST_BIT, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
    VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
};
use super::ffi::BufferImageCopy;
use super::staging::Staging;
use super::upload_region::region_copy;

use super::{Area, Canvas, Uploads};
use std::io::{Error, Result};

/// Bytes per BGRA8 pixel or XRGB2101010 code word.
const BYTES: usize = 4;

/// The persistent mirror and what the next submission copies into it.
#[derive(Default)]
pub(super) struct Mirror {
    staging: Option<Staging>,
    /// Whether at least one full copy into `staging` has been submitted.
    pub(super) ready: bool,
    /// Regions this submission copies; empty: the mirror is not read this frame.
    regions: Vec<Area>,
    /// The mirror holds PQ codes (HDR output) rather than BGRA pixels.
    codes: bool,
    /// Pointer sprites the SDR display pass blits: texture, viewport, clip.
    pub(super) sprites: Vec<(u32, Area, Area)>,
}

impl Mirror {
    pub(super) fn rewind(&mut self) {
        self.regions.clear();
        self.sprites.clear();
    }
}

impl Uploads<'_> {
    /// Copies `regions` of this frame's displayed image (BGRA, or PQ codes when
    /// `codes`) into the mirror. The first frame after the mirror was made, or after
    /// its kind changed, copies the whole frame, so the mirror always holds the frame
    /// on screen. Returns the regions copied.
    pub fn mirror_output(
        &mut self,
        codes: bool,
        regions: impl Iterator<Item = Area>,
    ) -> Result<&[Area]> {
        let canvas = &mut self.canvas;
        let extent = canvas.extent;
        let visible = canvas.visible();
        let mirror = &mut canvas.mirror;
        mirror.regions.clear();

        if mirror.staging.is_none() || mirror.codes != codes {
            let size = extent.width as usize * extent.height as usize * BYTES;
            let graphics = canvas.graphics.clone();
            let mut staging = Staging::readback(graphics, size, VK_BUFFER_USAGE_TRANSFER_DST_BIT)?;
            // SAFETY: a new buffer, unused so far.
            unsafe { staging.zero() };
            mirror.staging = Some(staging);
            mirror.codes = codes;
            mirror.ready = false;
        }

        if !mirror.ready {
            mirror.regions.push(visible);

            return Ok(&mirror.regions);
        }

        for area in regions.filter(|area| area.width > 0 && area.height > 0) {
            if !super::readback::inside(area, visible) {
                return Err(Error::other("mirror region outside the output"));
            }

            mirror.regions.push(area);
        }

        Ok(&mirror.regions)
    }

    /// Pointer sprites the SDR display pass blits over the finished frame, after
    /// captures copied it: texture id, sprite viewport, visible clip.
    pub fn display_sprites(&mut self, sprites: impl Iterator<Item = (u32, Area, Area)>) {
        self.canvas.mirror.sprites.clear();
        self.canvas.mirror.sprites.extend(sprites);
    }
}

impl Canvas {
    /// The mirror: the displayed frame, rows of `width` words (BGRA8, or XRGB2101010
    /// codes on HDR). Read only after the fence of the frame that copied into it.
    pub fn mirror(&self) -> Result<Option<&[u8]>> {
        let Some(staging) = &self.mirror.staging else {
            return Ok(None);
        };

        if !self.mirror.ready {
            return Ok(None);
        }

        self.completed()?;

        // SAFETY: the first copy wrote all of it, and `completed` waited for the last.
        Ok(Some(unsafe { staging.dump_bytes() }))
    }

    /// Drops the mirror; the next `mirror_output` copies a whole frame again.
    pub fn drop_mirror(&mut self) {
        let mirror = std::mem::take(&mut self.mirror);
        if self.slot.queued() && !self.slot.confirmed() && mirror.ready {
            self.slot.retire(Box::new(mirror));
        }
    }

    /// Records this submission's mirror copies, after every draw. SDR frames are read
    /// from the attachment (left in its color-attachment layout), PQ codes from the
    /// code image (kept in GENERAL). Returns whether any copy was recorded.
    pub(super) fn record_mirror(&mut self) -> Result<bool> {
        let Some(staging) = &self.mirror.staging else {
            return Ok(false);
        };

        if self.mirror.regions.is_empty() {
            return Ok(false);
        }

        if self.mirror.codes && self.direct_codes.is_none() {
            return Err(Error::other("PQ mirror requires encoded output"));
        }
        if !self.mirror.codes && self.hdr_scene_pass {
            return Err(Error::other("HDR scene mirror requires PQ codes"));
        }

        let width = self.extent.width;
        let copies: Vec<BufferImageCopy> = self
            .mirror
            .regions
            .iter()
            .map(|area| {
                let area = self.local(*area);
                let offset = (area.y as u64 * u64::from(width) + area.x as u64) * BYTES as u64;
                region_copy(offset, width, area)
            })
            .collect();

        if self.mirror.codes {
            self.record_codes(self.code_image().expect("encoded mirror"), staging, &copies);
        } else {
            let image = self
                .target
                .as_ref()
                .ok_or_else(|| Error::other("SDR mirror requires an SDR pass"))?
                .image;
            self.transition(
                VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
            );
            self.record_download(
                image,
                VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                staging,
                &copies,
            );
            self.transition(
                VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
            );
        }
        self.record_host_read_barrier();
        self.slot.gpu_boundary("gpu-mirror-readback");
        self.mirror.regions.clear();
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vk::{Device, QuadPipelines};
    use std::rc::Rc;

    #[test]
    fn aborted_paint_keeps_mirror_unready_and_layout_undefined() {
        let Ok(device) = Device::open(0) else {
            eprintln!("skipped: no Vulkan device");
            return;
        };
        let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
        let mut canvas = Canvas::new(graphics, 16, 16).unwrap();

        {
            let mut uploads = canvas.uploads().unwrap();
            uploads.mirror_output(false, std::iter::empty()).unwrap();
            let _aborted_paint = uploads.paint().unwrap();
        }

        assert!(canvas.mirror().unwrap().is_none());
        assert!(canvas.dump().is_err());

        let mut uploads = canvas.uploads().unwrap();
        let regions = uploads.mirror_output(false, std::iter::empty()).unwrap();
        assert_eq!(regions.len(), 1);
        assert_eq!((regions[0].width, regions[0].height), (16, 16));
        let fence = uploads.paint().unwrap().submit().unwrap();
        drop(fence);
        assert!(canvas.mirror().unwrap().is_some());
        assert!(canvas.dump().is_ok());
    }
}
