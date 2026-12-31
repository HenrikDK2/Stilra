//! Pixels of a wm-allocated memfd slot (`wm_share_pool_v1.slot_memfd`).
use std::{io, os::fd::AsFd};
use stilra_image_api::Image;
use stilra_sys::shared_mapping::SharedMapping;

const BPP: usize = 4;

/// Read-only view of one slot: XRGB8888, little-endian bytes B, G, R, X.
pub struct SlotPixels {
    mapping: SharedMapping,
    offset: usize,
    stride: usize,
}

fn validate_slot(
    offset: u32,
    stride: u32,
    size: u32,
    max_bytes: usize,
) -> Option<(usize, usize, usize)> {
    let size = usize::try_from(size).ok()?;
    if size == 0 || size > max_bytes {
        return None;
    }

    let offset = usize::try_from(offset).ok()?;
    let stride = usize::try_from(stride).ok()?;
    if offset >= size || stride < BPP || offset.checked_add(stride)? > size {
        return None;
    }

    Some((offset, stride, size))
}

impl SlotPixels {
    pub fn map(
        fd: impl AsFd,
        offset: u32,
        stride: u32,
        size: u32,
        max_bytes: usize,
    ) -> io::Result<Self> {
        let (offset, stride, size) =
            validate_slot(offset, stride, size, max_bytes).ok_or(io::ErrorKind::InvalidInput)?;

        Ok(Self {
            mapping: SharedMapping::read_only(fd, size)?,
            offset,
            stride,
        })
    }

    /// The `width` x `height` rectangle at (`x`, `y`) as opaque straight ARGB.
    /// `None` when it is empty or leaves the slot.
    pub fn read_crop(&self, x: u32, y: u32, width: u32, height: u32) -> Option<Image> {
        let (width, height) = (width as usize, height as usize);

        if width == 0 || height == 0 {
            return None;
        }

        let row_bytes = width.checked_mul(BPP)?;
        let row_end = (x as usize).checked_add(width)?.checked_mul(BPP)?;
        if row_end > self.stride {
            return None;
        }

        let last_offset = height.checked_sub(1)?;
        let end = (y as usize)
            .checked_add(last_offset)?
            .checked_mul(self.stride)?
            .checked_add(self.offset)?
            .checked_add(row_end)?;

        if end > self.mapping.len() {
            return None;
        }

        let mut pixels = Vec::with_capacity(width.checked_mul(height)?);
        let mut row = vec![0u8; row_bytes];

        for line in 0..height {
            let offset = self.offset + (y as usize + line) * self.stride + x as usize * BPP;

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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    const THUMB_MAX: usize = 4 * 1024 * 1024;
    const SCREENSHOT_MAX: usize = 256 * 1024 * 1024;

    #[test]
    fn validate_slot_enforces_caller_bounds_and_layout() {
        assert_eq!(
            validate_slot(0, 1280, 256_000, THUMB_MAX),
            Some((0, 1280, 256_000))
        );
        assert!(validate_slot(0, 1280, THUMB_MAX as u32, THUMB_MAX).is_some());
        assert_eq!(
            validate_slot(0, 1280, THUMB_MAX as u32 + 1, THUMB_MAX),
            None
        );

        // 4K screenshot (3840x2160x4 = 33,177,600 bytes) fits screenshot cap, not thumbnail cap.
        let uhd_stride = 3840 * 4;
        let uhd_size = uhd_stride * 2160;
        assert_eq!(validate_slot(0, uhd_stride, uhd_size, THUMB_MAX), None);
        assert_eq!(
            validate_slot(0, uhd_stride, uhd_size, SCREENSHOT_MAX),
            Some((0, uhd_stride as usize, uhd_size as usize))
        );
        assert!(validate_slot(0, uhd_stride, SCREENSHOT_MAX as u32, SCREENSHOT_MAX).is_some());
        assert_eq!(
            validate_slot(0, uhd_stride, SCREENSHOT_MAX as u32 + 1, SCREENSHOT_MAX),
            None
        );

        assert_eq!(validate_slot(0, 1280, 0, SCREENSHOT_MAX), None);
        assert_eq!(validate_slot(0, 1280, u32::MAX, SCREENSHOT_MAX), None);
        assert_eq!(validate_slot(0, 0, 4096, THUMB_MAX), None);
        assert_eq!(validate_slot(0, 3, 4096, THUMB_MAX), None);
        assert_eq!(validate_slot(4096, 4, 4096, THUMB_MAX), None);
        assert_eq!(validate_slot(4093, 4, 4096, THUMB_MAX), None);
        assert_eq!(validate_slot(u32::MAX, 4, 4096, THUMB_MAX), None);
    }

    #[test]
    fn map_rejects_oversized_slot_and_read_crop_enforces_stride_and_bounds() {
        let file = stilra_sys::memory::anonymous_file().unwrap();
        file.set_len(4096).unwrap();

        assert!(matches!(
            SlotPixels::map(&file, 0, 16, THUMB_MAX as u32 + 1, THUMB_MAX),
            Err(error) if error.kind() == io::ErrorKind::InvalidInput
        ));
        assert!(matches!(
            SlotPixels::map(&file, 0, 16, SCREENSHOT_MAX as u32 + 1, SCREENSHOT_MAX),
            Err(error) if error.kind() == io::ErrorKind::InvalidInput
        ));

        let slot = SlotPixels::map(&file, 0, 16, 64, THUMB_MAX).unwrap();
        assert!(slot.read_crop(0, 0, 0, 1).is_none());
        assert!(slot.read_crop(0, 0, 1, 0).is_none());
        // (x + width) * 4 = 20 > stride (16) must be rejected.
        assert!(slot.read_crop(1, 0, 4, 1).is_none());
        // Valid 4x4 crop fits 64 bytes with stride 16.
        let image = slot.read_crop(0, 0, 4, 4).unwrap();
        assert_eq!((image.width, image.height), (4, 4));
    }
}
