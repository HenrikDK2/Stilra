//! Partial source textures: a texture holding one window of a larger logical image.
//!
//! Upload paths address a windowed texture in logical coordinates; `place`
//! clips each copy to the window, shifts it to texture space and records the
//! logical rectangle written, so a later pass knows which texels are valid.

use super::super::canvas::Area;
use super::super::ffi::BufferImageCopy;
use super::Texture;
use std::cell::RefCell;

/// The part of a `full`-sized logical image a texture holds.
pub(in crate::vk) struct Window {
    pub area: Area,
    pub full: (u32, u32),
    /// Logical rectangles uploads wrote this recording.
    pub written: RefCell<Vec<Area>>,
}

impl Texture {
    /// Makes this texture hold `area` of a `full`-sized logical image.
    pub(in crate::vk) fn set_window(&mut self, area: Area, full: (u32, u32)) {
        self.window = Some(Window {
            area,
            full,
            written: RefCell::default(),
        });
    }

    /// Takes the logical rectangles written since `set_window`.
    pub(in crate::vk) fn take_written(&self) -> Vec<Area> {
        self.window
            .as_ref()
            .map(|window| window.written.take())
            .unwrap_or_default()
    }

    /// Marks this render target as the downscale of a `buffer`-size image.
    pub(in crate::vk) fn set_downscaled(&self, buffer: (u32, u32)) {
        self.downscaled.set(Some(buffer));
    }

    /// The buffer size this downscale target resamples, if it is one.
    pub(in crate::vk) fn downscaled(&self) -> Option<(u32, u32)> {
        self.downscaled.get()
    }

    /// Whether this texture holds only part of a logical image.
    pub(in crate::vk) fn windowed(&self) -> bool {
        self.window.is_some()
    }

    /// Texture-space origin of logical coordinates: the window's corner.
    pub(in crate::vk) fn window_origin(&self) -> (i32, i32) {
        self.window
            .as_ref()
            .map_or((0, 0), |window| (window.area.x, window.area.y))
    }

    /// Size uploads are validated against: the logical image for a window.
    pub(in crate::vk) fn logical_size(&self) -> (u32, u32) {
        self.window
            .as_ref()
            .map_or((self.dimensions.0, self.dimensions.1), |window| window.full)
    }

    /// Newer uploads fill the gaps between surviving parts. Record the original
    /// coverage for bilinear taps that straddle a cut, even if no part survives.
    pub(in crate::vk) fn place_commit_parts(
        &self,
        whole: BufferImageCopy,
        parts: &[BufferImageCopy],
        placed: &mut Vec<BufferImageCopy>,
    ) {
        if let Some(window) = &self.window
            && self.place(whole).is_some()
        {
            placed.extend(parts.iter().filter_map(|&part| {
                place(window.area, part, self.pixel_bytes as u64).map(|(copy, _)| copy)
            }));
        }
    }

    /// Maps a logical copy into this texture, or None when it misses the window.
    pub(in crate::vk) fn place(&self, copy: BufferImageCopy) -> Option<BufferImageCopy> {
        let Some(window) = &self.window else {
            return Some(copy);
        };
        let (copy, written) = place(window.area, copy, self.pixel_bytes as u64)?;
        window.written.borrow_mut().push(written);
        Some(copy)
    }
}

/// Clips `copy` to `window` and rebases it there; also returns the logical
/// rectangle written. Source rows keep their length, so the clipped part reads
/// the same bytes it would have read in a full-size texture.
pub(in crate::vk) fn place(
    window: Area,
    mut copy: BufferImageCopy,
    pixel_bytes: u64,
) -> Option<(BufferImageCopy, Area)> {
    let (x, y) = (copy.image_offset.x as i64, copy.image_offset.y as i64);
    let right = (x + copy.image_extent.width as i64).min(window.x as i64 + window.width as i64);
    let bottom = (y + copy.image_extent.height as i64).min(window.y as i64 + window.height as i64);
    let (left, top) = (x.max(window.x as i64), y.max(window.y as i64));
    if right <= left || bottom <= top {
        return None;
    }

    let row = match copy.buffer_row_length {
        0 => copy.image_extent.width,
        row => row,
    } as u64;
    let (dx, dy) = ((left - x) as u64, (top - y) as u64);
    copy.buffer_offset += (dy * row + dx) * pixel_bytes;
    copy.buffer_row_length = row as u32;
    copy.buffer_image_height = 0;
    copy.image_offset.x = (left - window.x as i64) as i32;
    copy.image_offset.y = (top - window.y as i64) as i32;
    copy.image_extent.width = (right - left) as u32;
    copy.image_extent.height = (bottom - top) as u32;
    let written = Area {
        x: left as i32,
        y: top as i32,
        width: (right - left) as u32,
        height: (bottom - top) as u32,
    };
    Some((copy, written))
}

#[cfg(test)]
mod tests {
    use super::super::super::upload_region::region_copy;
    use super::*;

    const fn area(x: i32, y: i32, width: u32, height: u32) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }

    fn rect(area: Area) -> (i32, i32, u32, u32) {
        (area.x, area.y, area.width, area.height)
    }

    #[test]
    fn clips_and_rebases_packed_copies() {
        let copy = region_copy(1000, 0, area(10, 20, 30, 40));
        let (placed, written) = place(area(15, 30, 100, 100), copy, 4).unwrap();

        assert_eq!(rect(written), (15, 30, 25, 30));
        assert_eq!(placed.buffer_offset, 1000 + (10 * 30 + 5) * 4);
        assert_eq!(placed.buffer_row_length, 30);
        assert_eq!((placed.image_offset.x, placed.image_offset.y), (0, 0));
        assert_eq!(
            (placed.image_extent.width, placed.image_extent.height),
            (25, 30)
        );
    }

    #[test]
    fn keeps_strided_rows_and_inner_copies() {
        let copy = region_copy(64, 500, area(20, 20, 10, 10));
        let (placed, written) = place(area(0, 0, 100, 100), copy, 4).unwrap();

        assert_eq!(rect(written), (20, 20, 10, 10));
        assert_eq!(placed.buffer_offset, 64);
        assert_eq!(placed.buffer_row_length, 500);
        assert_eq!((placed.image_offset.x, placed.image_offset.y), (20, 20));
    }

    #[test]
    fn drops_copies_outside_the_window() {
        let copy = region_copy(0, 0, area(0, 0, 10, 10));

        assert!(place(area(10, 0, 5, 5), copy, 4).is_none());
        assert!(place(area(0, 10, 5, 5), copy, 4).is_none());
    }
}
