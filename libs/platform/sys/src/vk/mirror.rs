//! Displayed-frame mirror for CPU-mapped scanout buffers (KMS dumb buffers), for
//! display hardware that cannot scan out the renderer's own images (lavapipe on a
//! real card). Each submission copies its damaged regions of the finished frame, after
//! display-only draws, into one persistent host mapping laid out as the frame; the
//! caller copies from it into the scanout buffer once the fence signals.
//!
//! The SDR display pass also blits pointer sprites here (`display_sprites`): a cursor
//! the plane cannot take is drawn by Vulkan after captures copied the frame.
use super::ffi::*;
use super::staging::Staging;
use super::texture::{
    VK_ACCESS_MEMORY_WRITE_BIT, VK_IMAGE_ASPECT_COLOR_BIT,
    VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_GENERAL,
    VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, VK_QUEUE_FAMILY_IGNORED, color_range,
    record_image_barrier,
};

use super::{Area, Canvas, Uploads};
use std::io::{Error, Result};

/// `VK_ACCESS_TRANSFER_READ_BIT` from vulkan_core.h.
const VK_ACCESS_TRANSFER_READ_BIT: u32 = 0x800;
/// `VK_BUFFER_USAGE_TRANSFER_DST_BIT` from vulkan_core.h.
const VK_BUFFER_USAGE_TRANSFER_DST_BIT: u32 = 0x2;
/// Bytes per BGRA8 pixel or XRGB2101010 code word.
const BYTES: usize = 4;

/// The persistent mirror and what the next submission copies into it.
#[derive(Default)]
pub(super) struct Mirror {
    staging: Option<Staging>,
    /// Regions this submission copies; empty: the mirror is not read this frame.
    regions: Vec<Area>,
    /// The mirror holds PQ codes (HDR output) rather than BGRA pixels.
    codes: bool,
    /// Pointer sprites the SDR display pass blits: texture, viewport, clip.
    pub(super) sprites: Vec<(u32, Area, Area)>,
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
        let extent = canvas.target.extent;
        let mirror = &mut canvas.mirror;
        mirror.regions.clear();

        if mirror.staging.is_none() || mirror.codes != codes {
            let size = extent.width as usize * extent.height as usize * BYTES;
            let graphics = canvas.target.graphics.clone();
            mirror.staging = Some(Staging::readback(
                graphics,
                size,
                VK_BUFFER_USAGE_TRANSFER_DST_BIT,
            )?);
            mirror.codes = codes;
            mirror.regions.push(Area {
                x: 0,
                y: 0,
                width: extent.width,
                height: extent.height,
            });

            return Ok(&mirror.regions);
        }

        for area in regions.filter(|area| area.width > 0 && area.height > 0) {
            let inside = area.x >= 0
                && area.y >= 0
                && area.width <= extent.width.saturating_sub(area.x as u32)
                && area.height <= extent.height.saturating_sub(area.y as u32);

            if !inside {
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

        self.completed()?;

        Ok(Some(staging.dump_bytes()))
    }

    /// Drops the mirror; the next `mirror_output` copies a whole frame again.
    pub fn drop_mirror(&mut self) {
        self.mirror = Mirror::default();
    }

    /// Records this submission's mirror copies, after every draw. SDR frames are read
    /// from the attachment (left in its color-attachment layout), PQ codes from the
    /// code image (kept in GENERAL).
    pub(super) fn record_mirror(&mut self) {
        let Some(staging) = &self.mirror.staging else {
            return;
        };

        if self.mirror.regions.is_empty() {
            return;
        }

        let width = self.target.extent.width;
        let copies: Vec<BufferImageCopy> = self
            .mirror
            .regions
            .iter()
            .map(|area| BufferImageCopy {
                buffer_offset: (area.y as u64 * u64::from(width) + area.x as u64) * BYTES as u64,
                buffer_row_length: width,
                image_subresource: ImageSubresourceLayers {
                    aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
                    layer_count: 1,
                    ..Default::default()
                },
                image_offset: Offset3D {
                    x: area.x,
                    y: area.y,
                    z: 0,
                },
                image_extent: Extent3D {
                    width: area.width,
                    height: area.height,
                    depth: 1,
                },
                buffer_image_height: 0,
            })
            .collect();

        let code_image = self.mirror.codes.then(|| self.code_image()).flatten();

        let (image, layout) = match code_image {
            Some(image) => {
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

                // SAFETY: recording outside any pass; the code image stays in GENERAL.
                unsafe { record_image_barrier(&self.target.graphics, self.slot.command, &barrier) };

                (image, VK_IMAGE_LAYOUT_GENERAL)
            }
            None => {
                self.transition(
                    VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                    VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                );

                (self.target.image, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL)
            }
        };

        // SAFETY: the image is in a transfer-readable layout; every region lies inside
        // the image (checked by `mirror_output`) and at its own frame offset inside the
        // frame-sized staging buffer.
        unsafe {
            (self.target.graphics.functions.download)(
                self.slot.command,
                image,
                layout,
                staging.buffer,
                copies.len() as u32,
                copies.as_ptr(),
            )
        };

        if code_image.is_none() {
            self.transition(
                VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
            );
        }

        self.record_host_read_barrier();
        self.slot.gpu_boundary("gpu-mirror-readback");
        self.mirror.regions.clear();
    }
}
