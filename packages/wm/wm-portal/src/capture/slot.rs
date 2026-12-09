//! Pixels of a wm-allocated memfd slot (`wm_share_pool_v1.slot_memfd`).
use std::{io, os::fd::AsFd};
use stilra_image::Image;
use stilra_sys::shared_mapping::SharedMapping;

/// Read-only view of one slot: XRGB8888, little-endian bytes B, G, R, X.
pub struct SlotPixels {
    mapping: SharedMapping,
    offset: usize,
    stride: usize,
}

impl SlotPixels {
    pub fn map(fd: impl AsFd, offset: u32, stride: u32, size: u32) -> io::Result<Self> {
        Ok(Self {
            mapping: SharedMapping::read_only(fd, size as usize)?,
            offset: offset as usize,
            stride: stride as usize,
        })
    }

    /// The `width` x `height` rectangle at (`x`, `y`) as opaque straight ARGB.
    /// `None` when it is empty or leaves the slot.
    pub fn read_crop(&self, x: u32, y: u32, width: u32, height: u32) -> Option<Image> {
        let (width, height) = (width as usize, height as usize);

        if width == 0 || height == 0 {
            return None;
        }

        let row_bytes = width.checked_mul(4)?;
        let end = (y as usize)
            .checked_add(height - 1)?
            .checked_mul(self.stride)?
            .checked_add(self.offset)?
            .checked_add((x as usize).checked_mul(4)?)?
            .checked_add(row_bytes)?;

        if end > self.mapping.len() {
            return None;
        }

        let mut pixels = Vec::with_capacity(width.checked_mul(height)?);
        let mut row = vec![0u8; row_bytes];

        for line in 0..height {
            let offset = self.offset + (y as usize + line) * self.stride + x as usize * 4;

            self.mapping.read(offset, &mut row).ok()?;
            pixels.extend(
                row.as_chunks::<4>()
                    .0
                    .iter()
                    .map(|bytes| 0xff00_0000 | u32::from_le_bytes(*bytes) & 0x00ff_ffff),
            );
        }

        Some(Image {
            width,
            height,
            pixels,
        })
    }
}
