//! Bounds check for texture uploads from a strided source image.
use super::canvas::Area;

/// Checks that `rect` is nonempty and inside a `width` x `height` texture, and that
/// `pixels`, with rows `stride` bytes apart, holds the whole texture. The last
/// row may end at its last pixel.
pub(super) fn upload_region_valid(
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
    use super::*;

    const fn area(x: i32, y: i32, width: u32, height: u32) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn packed_and_strided_sources() {
        let packed = [0; 4 * 4 * 3];
        assert!(upload_region_valid(
            area(0, 0, 4, 3),
            (4, 3),
            &packed,
            16,
            4
        ));

        // Rows 24 bytes apart; the last row ends at its last pixel.
        let strided = [0; 24 * 2 + 16];
        assert!(upload_region_valid(
            area(1, 1, 3, 2),
            (4, 3),
            &strided,
            24,
            4
        ));
        assert!(!upload_region_valid(
            area(0, 0, 4, 3),
            (4, 3),
            &strided[..63],
            24,
            4
        ));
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
