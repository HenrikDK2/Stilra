//! Shared buffer/image copy descriptors and bounds checks for texture uploads.
use super::Area;
use super::ffi::{BufferImageCopy, Extent3D, ImageSubresourceLayers, Offset3D};

/// `VK_IMAGE_ASPECT_COLOR_BIT`.
const IMAGE_ASPECT_COLOR: u32 = 0x1;

/// Describes `rect` at `buffer_offset`, with row length in pixels (zero for packed rows).
#[inline]
pub fn region_copy(buffer_offset: u64, buffer_row_length: u32, rect: Area) -> BufferImageCopy {
    BufferImageCopy {
        buffer_offset,
        buffer_row_length,
        image_subresource: ImageSubresourceLayers {
            aspect_mask: IMAGE_ASPECT_COLOR,
            layer_count: 1,
            ..Default::default()
        },
        image_offset: Offset3D {
            x: rect.x,
            y: rect.y,
            z: 0,
        },
        image_extent: Extent3D {
            width: rect.width,
            height: rect.height,
            depth: 1,
        },
        ..Default::default()
    }
}

/// Validates a four-byte imported source and builds its copy. Only the copied
/// region must fit in `len`; the source need not hold the whole texture.
pub fn imported_copy_region(
    rect: Area,
    (width, height): (u32, u32),
    len: u64,
    offset: usize,
    stride: usize,
) -> Option<BufferImageCopy> {
    // The last byte read, when the rect's origin is in the image and nothing wraps.
    let end = usize::try_from(rect.x)
        .ok()
        .zip(usize::try_from(rect.y).ok())
        .and_then(|(x, y)| {
            let right = x.checked_add(rect.width as usize)?.checked_mul(4)?;
            let last = y.checked_add(rect.height as usize)?.checked_sub(1)?;

            last.checked_mul(stride)?
                .checked_add(offset)?
                .checked_add(right)
        });

    if !stride.is_multiple_of(4)
        || !offset.is_multiple_of(4)
        || rect.width == 0
        || rect.height == 0
        || rect.x < 0
        || rect.y < 0
        || (rect.x as u32)
            .checked_add(rect.width)
            .is_none_or(|right| right > width)
        || (rect.y as u32)
            .checked_add(rect.height)
            .is_none_or(|bottom| bottom > height)
        || (stride / 4) < rect.width as usize
        || end.is_none_or(|end| end as u64 > len)
    {
        return None;
    }

    Some(region_copy(
        (offset + rect.y as usize * stride + rect.x as usize * 4) as u64,
        (stride / 4) as u32,
        rect,
    ))
}

/// Checks that `rect` is nonempty and inside a `width` x `height` texture, and that
/// `pixels`, with rows `stride` bytes apart, holds the whole texture. The last
/// row may end at its last pixel.
pub fn upload_region_valid(
    rect: Area,
    (width, height): (u32, u32),
    pixels: &[u8],
    stride: usize,
    pixel_bytes: usize,
) -> bool {
    let row = width as usize * pixel_bytes;

    // The rect checks come first: a nonempty rect inside the texture means
    // `height` is at least one.
    rect.x >= 0
        && rect.y >= 0
        && rect.width != 0
        && rect.height != 0
        && rect.width <= width.saturating_sub(rect.x as u32)
        && rect.height <= height.saturating_sub(rect.y as u32)
        && stride >= row
        && (height as usize - 1)
            .checked_mul(stride)
            .and_then(|start| start.checked_add(row))
            .is_some_and(|len| pixels.len() >= len)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    const fn area(x: i32, y: i32, width: u32, height: u32) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }

    fn assert_copy(copy: BufferImageCopy, source: (u64, u32), rect: Area) {
        assert_eq!(
            (
                copy.buffer_offset,
                copy.buffer_row_length,
                copy.buffer_image_height
            ),
            (source.0, source.1, 0)
        );
        let subresource = copy.image_subresource;
        assert_eq!(
            (
                subresource.aspect_mask,
                subresource.mip_level,
                subresource.base_array_layer,
                subresource.layer_count,
            ),
            (1, 0, 0, 1)
        );
        let offset = copy.image_offset;
        assert_eq!((offset.x, offset.y, offset.z), (rect.x, rect.y, 0));
        let extent = copy.image_extent;
        assert_eq!(
            (extent.width, extent.height, extent.depth),
            (rect.width, rect.height, 1)
        );
    }

    #[test]
    fn packed_copy_has_no_source_row_padding() {
        let rect = area(3, 5, 7, 11);
        assert_copy(region_copy(64, 0, rect), (64, 0), rect);
    }

    #[test]
    fn copies_preserve_full_width_offsets_and_rect_fields() {
        let rect = area(-7, i32::MAX, u32::MAX, 1);
        for offset in [0, u64::from(u32::MAX) + 1, u64::MAX] {
            assert_copy(
                region_copy(offset, u32::MAX, rect),
                (offset, u32::MAX),
                rect,
            );
        }
    }

    #[test]
    fn imported_copies_preserve_source_layout() {
        let cases = [
            (area(0, 0, 8, 4), 128, 0, 32, (0, 8)),
            (area(0, 0, 8, 4), 144, 4, 36, (4, 9)),
            (area(1, 2, 2, 1), 40, 4, 12, (32, 3)),
            (area(7, 3, 1, 1), 128, 0, 32, (124, 8)),
            (area(3, 0, 1, 1), 16, 0, 4, (12, 1)),
        ];
        for (rect, len, offset, stride, expected) in cases {
            let copy = imported_copy_region(rect, (8, 4), len, offset, stride).unwrap();
            assert_copy(copy, expected, rect);
        }
        // Staging still requires a source for the whole texture.
        assert!(!upload_region_valid(
            area(1, 2, 2, 1),
            (8, 4),
            &[0; 40],
            12,
            4
        ));
    }

    #[test]
    fn rejects_invalid_imported_regions() {
        let rect = area(0, 0, 8, 4);
        let size = (8, 4);
        let cases = [
            ("negative x", area(-1, 0, 1, 1), size, 128, 0, 32),
            ("negative y", area(0, -1, 1, 1), size, 128, 0, 32),
            ("empty width", area(0, 0, 0, 1), size, 128, 0, 32),
            ("empty height", area(0, 0, 1, 0), size, 128, 0, 32),
            ("past right", area(7, 0, 2, 1), size, 128, 0, 32),
            ("past bottom", area(0, 3, 1, 2), size, 128, 0, 32),
            ("zero width", rect, (0, 4), 128, 0, 32),
            ("zero height", rect, (8, 0), 128, 0, 32),
            ("zero stride", rect, size, 128, 0, 0),
            ("short stride", rect, size, 128, 0, 28),
            ("unaligned stride", rect, size, 128, 0, 33),
            ("unaligned offset", rect, size, 128, 2, 32),
            ("short full image", rect, size, 127, 0, 32),
            ("short region", area(1, 2, 2, 1), size, 39, 4, 12),
            ("offset overflow", rect, size, u64::MAX, usize::MAX - 3, 32),
            ("stride overflow", rect, size, u64::MAX, 0, usize::MAX - 3),
        ];
        for (name, rect, size, len, offset, stride) in cases {
            assert!(
                imported_copy_region(rect, size, len, offset, stride).is_none(),
                "{name}"
            );
        }
    }

    #[test]
    fn rejects_overflowing_imported_texture_bounds() {
        let size = (u32::MAX, u32::MAX);
        for (rect, stride) in [
            (area(i32::MAX, 0, u32::MAX, 1), usize::MAX - 3),
            (area(0, i32::MAX, 1, u32::MAX), 4),
        ] {
            assert!(imported_copy_region(rect, size, u64::MAX, 0, stride).is_none());
        }
    }

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn single_row_preserves_stride_conversion() {
        let rect = area(0, 0, 1, 1);
        let stride = (u32::MAX as usize + 1) * 4;
        let copy = imported_copy_region(rect, (1, 1), 4, 0, stride).unwrap();
        assert_copy(copy, (0, 0), rect);
    }

    #[test]
    fn rejects_bad_rects_and_strides() {
        let pixels = [0; 4 * 4 * 3];
        let size = (4, 3);
        assert!(!upload_region_valid(area(0, 0, 0, 1), size, &pixels, 16, 4));
        assert!(!upload_region_valid(area(0, 0, 1, 0), size, &pixels, 16, 4));
        assert!(!upload_region_valid(
            area(-1, 0, 1, 1),
            size,
            &pixels,
            16,
            4
        ));
        assert!(!upload_region_valid(
            area(0, -1, 1, 1),
            size,
            &pixels,
            16,
            4
        ));
        assert!(!upload_region_valid(area(3, 0, 2, 1), size, &pixels, 16, 4));
        assert!(!upload_region_valid(area(0, 2, 1, 2), size, &pixels, 16, 4));
        assert!(!upload_region_valid(area(0, 0, 1, 1), size, &pixels, 15, 4));
        assert!(!upload_region_valid(area(0, 0, 1, 1), size, &[], 16, 4));
        assert!(!upload_region_valid(area(0, 0, 1, 1), (0, 0), &[], 0, 4));
    }

    #[test]
    fn rejects_overflowing_stride() {
        let pixels = [0; 16];
        let size = (4, 3);
        assert!(!upload_region_valid(
            area(0, 0, 1, 1),
            size,
            &pixels,
            usize::MAX,
            4
        ));
        assert!(!upload_region_valid(
            area(0, 0, u32::MAX, 1),
            (u32::MAX, 1),
            &pixels,
            usize::MAX,
            4
        ));
    }
}
