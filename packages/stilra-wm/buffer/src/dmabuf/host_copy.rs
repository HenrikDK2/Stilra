//! Copy the damaged rows of a readable dma-buf into the compositor's own pixels.

use super::Image;
use wm_core_api::{layout::Rect, pixels::PixelStorage};

/// The retained pixels a copy writes, `stride` bytes per row.
pub struct Retained<'a> {
    pub pixels: &'a mut PixelStorage,
    /// Cached colors of solid rows, whose pixels are stale; empty when not tracked.
    pub solid_rows: &'a mut [Option<[u8; 4]>],
    pub stride: usize,
    pub ten_bit: bool,
}

impl Image {
    /// Makes `pixels` `len` bytes long. `full_host_copy`: a finished Vulkan transfer
    /// replaces every byte.
    pub fn resize_pixels(&self, pixels: &mut PixelStorage, len: usize, full_host_copy: bool) {
        if pixels.len() == len {
            return;
        }

        if full_host_copy && self.map.is_none() && matches!(&self.format, b"AR24" | b"XR24") {
            pixels.resize_for_full_overwrite(len);
        } else {
            *pixels = PixelStorage::new(len);
        }
    }

    fn copy_packed_host_rows(
        &self,
        pixels: &mut PixelStorage,
        solid_rows: &mut [Option<[u8; 4]>],
        rect: Rect,
        stride: usize,
        copied: Option<(&[u8], usize)>,
    ) -> bool {
        let Some((source, pitch)) = copied else {
            return false;
        };

        if self.map.is_some()
            || self.inverted
            || !matches!(&self.format, b"AR24" | b"XR24")
            || pitch != stride
            || rect.x != 0
            || rect.w as usize * 4 != stride
        {
            return false;
        }

        let rows = rect.y as usize..(rect.y + rect.h) as usize;

        // These rows are replaced in full, so any cached solid colors can be discarded.
        if let Some(colors) = solid_rows.get_mut(rows.clone()) {
            colors.fill(None);
        }

        let bytes = rows.start * stride..rows.end * stride;
        pixels[bytes.clone()].copy_from_slice(&source[bytes]);

        true
    }

    /// Copy one damaged rectangle; `copied` holds the pixels and pitch of a finished
    /// Vulkan transfer. False when client memory is unreadable.
    pub fn copy_rect(
        &self,
        retained: Retained<'_>,
        rect: Rect,
        copied: Option<(&[u8], usize)>,
    ) -> bool {
        let Retained {
            pixels,
            solid_rows,
            stride,
            ten_bit,
        } = retained;

        if self.copy_packed_host_rows(pixels, solid_rows, rect, stride, copied) {
            return true;
        }

        expand_solid_rows(pixels, solid_rows, rect, stride);

        // One kernel copy per rectangle: a call per row costs a syscall per row,
        // 3.5 ms for a 1080p frame.
        if let Some(map) = &self.map
            && !self.inverted
        {
            let start = self.offset + self.stride * rect.y as usize + rect.x as usize * 4;
            let dest = &mut pixels[rect.y as usize * stride + rect.x as usize * 4..];
            let width = rect.w as usize * 4;
            let rows = rect.h as usize;
            let ok = map.copy_rows(start, self.stride, dest, stride, width, rows);

            if ok {
                self.normalize_channels(dest, stride, width, rows);
            }

            return ok;
        }

        let mut ok = true;

        for y in rect.y..rect.y + rect.h {
            let row = &mut pixels[y as usize * stride..(y as usize + 1) * stride];
            let dest = &mut row[rect.x as usize * 4..(rect.x + rect.w) as usize * 4];

            let source_y = if self.inverted {
                self.height - 1 - y
            } else {
                y
            } as usize;

            if let Some(map) = &self.map {
                let start = self.offset + self.stride * source_y + rect.x as usize * 4;
                if !map.copy_rows(start, self.stride, dest, stride, dest.len(), 1) {
                    ok = false;
                    continue;
                }
            } else if let Some((source, pitch)) = copied {
                let start = source_y * pitch + rect.x as usize * 4;
                dest.copy_from_slice(&source[start..start + dest.len()]);
            } else {
                dest.as_chunks_mut::<4>().0.fill(if ten_bit {
                    [0, 0, 0, 0xc0]
                } else {
                    [0, 0, 0, 0xff]
                });
            }

            self.normalize_channels(dest, dest.len(), dest.len(), 1);
        }

        ok
    }
}

fn expand_solid_rows(
    pixels: &mut PixelStorage,
    colors: &mut [Option<[u8; 4]>],
    rect: Rect,
    stride: usize,
) {
    for y in rect.y as usize..(rect.y + rect.h) as usize {
        if let Some(color) = colors.get_mut(y).and_then(Option::take) {
            let row = &mut pixels[y * stride..(y + 1) * stride];
            row.as_chunks_mut::<4>().0.fill(color);
        }
    }
}

impl Image {
    /// Convert a copied RGB rectangle to the compositor's channel order.
    /// Both Vulkan transfers and mapped reads preserve the client's bytes.
    pub fn normalize_channels(&self, dst: &mut [u8], stride: usize, width: usize, rows: usize) {
        if width == 0 {
            return;
        }

        // ABGR2101010 words: exchange the red and blue fields.
        if matches!(&self.format, b"AB30" | b"XB30") {
            for row in dst.chunks_mut(stride).take(rows) {
                for pixel in row[..width].as_chunks_mut::<4>().0 {
                    let word = u32::from_le_bytes(*pixel);
                    let (red, blue) = (word & 0x3ff, word >> 20 & 0x3ff);
                    *pixel = (word & 0xc00f_fc00 | red << 20 | blue).to_le_bytes();
                }
            }

            return;
        }

        if !matches!(&self.format, b"AB24" | b"XB24") {
            return;
        }

        for row in dst.chunks_mut(stride).take(rows) {
            for pixel in row[..width].as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
        }
    }
}

#[cfg(test)]
mod tests;
