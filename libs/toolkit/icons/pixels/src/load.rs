//! Icon files decoded into premultiplied square rasters.

use std::path::Path;
use stilra_raster::{Canvas, Rect};

/// Largest icon file read, in bytes.
const MAX_FILE: u64 = 4 << 20;

/// Premultiplied ARGB, `side` by `side` pixels, ready for `draw_premultiplied`.
#[derive(Clone, Debug)]
pub struct Raster {
    pub side: u32,
    pub pixels: Vec<u32>,
}

impl Raster {
    pub fn bytes(&self) -> usize {
        self.pixels.len() * size_of::<u32>()
    }
}

/// Reads and scales the icon at `path` to `side` pixels; `None` when unreadable.
pub fn load(path: &Path, side: u32) -> Option<Raster> {
    if side == 0 {
        return None;
    }

    let bytes = stilra_sys::fs::read_regular_limited(path, MAX_FILE).ok()?;

    decode(&bytes, side)
}

/// Largest source an icon may declare, in pixels, checked from its header before allocation.
const MAX_SOURCE_PIXELS: usize = 16 * 1024 * 1024;

/// Decodes a raster icon, rejecting headers that claim more than `MAX_SOURCE_PIXELS`.
fn decode_image(bytes: &[u8]) -> Result<stilra_image_decode::Image, stilra_image_decode::Error> {
    stilra_image_decode::decode_within(bytes, MAX_SOURCE_PIXELS)
}

pub fn decode(bytes: &[u8], side: u32) -> Option<Raster> {
    if side == 0 {
        return None;
    }

    if let Ok(image) = decode_image(bytes) {
        return Some(scale_image(&image, side));
    }

    let pixmap = stilra_svg::render(std::str::from_utf8(bytes).ok()?, side, side).ok()?;

    Some(Raster {
        side,
        pixels: pixmap.pixels,
    })
}

/// Fits a straight-alpha image into a `side` square, keeping its aspect ratio.
pub(super) fn scale_image(image: &stilra_image_decode::Image, side: u32) -> Raster {
    let side_pixels = side as usize;

    if side_pixels == 0 || image.width == 0 || image.height == 0 {
        return Raster {
            side,
            pixels: vec![0; side_pixels.saturating_mul(side_pixels)],
        };
    }

    let mut image = std::borrow::Cow::Borrowed(image);

    // Bilinear sampling alone aliases when shrinking by more than 2x.
    while image.width >= side_pixels * 2 && image.height >= side_pixels * 2 {
        image = std::borrow::Cow::Owned(halve(&image));
    }

    let mut pixels = vec![0; side_pixels * side_pixels];
    let longest = image.width.max(image.height) as f32;
    let width = ((image.width as f32 / longest) * side as f32)
        .round()
        .max(1.) as u32;
    let height = ((image.height as f32 / longest) * side as f32)
        .round()
        .max(1.) as u32;
    let area = Rect::new(
        ((side - width) / 2) as i32,
        ((side - height) / 2) as i32,
        width,
        height,
    );

    Canvas::new(&mut pixels, side, side, side_pixels).blit(
        &image.pixels,
        image.width,
        image.height,
        area,
    );

    Raster { side, pixels }
}

/// Averages 2x2 blocks in premultiplied space.
fn halve(image: &stilra_image_decode::Image) -> stilra_image_decode::Image {
    let width = image.width / 2;
    let height = image.height / 2;
    let mut pixels = Vec::with_capacity(width * height);

    for row in 0..height {
        for column in 0..width {
            let block = [(0, 0), (1, 0), (0, 1), (1, 1)]
                .map(|(dx, dy)| image.pixels[(row * 2 + dy) * image.width + column * 2 + dx]);
            pixels.push(average(block));
        }
    }

    stilra_image_decode::Image {
        width,
        height,
        pixels,
    }
}

fn average(block: [u32; 4]) -> u32 {
    let alpha_sum: u32 = block.iter().map(|pixel| pixel >> 24).sum();

    if alpha_sum == 0 {
        return 0;
    }

    let channel = |shift: u32| -> u32 {
        // Weight each color by its alpha so transparent pixels do not tint the result.
        let weighted: u32 = block
            .iter()
            .map(|pixel| ((pixel >> shift) & 255) * (pixel >> 24))
            .sum();

        (weighted + alpha_sum / 2) / alpha_sum
    };

    ((alpha_sum + 2) / 4) << 24 | channel(16) << 16 | channel(8) << 8 | channel(0)
}

#[cfg(test)]
mod tests {
    /// A tiny lossless WebP whose header claims 8000 by 8000 pixels (64 Mpx raw).
    fn huge_webp() -> Vec<u8> {
        let packed: u32 = 7999 | (7999 << 14);
        let mut chunk = vec![0x2f];
        chunk.extend_from_slice(&packed.to_le_bytes());
        chunk.extend_from_slice(&[0; 8]);
        let mut file = b"RIFF".to_vec();
        file.extend_from_slice(&(4 + 8 + chunk.len() as u32).to_le_bytes());
        file.extend_from_slice(b"WEBPVP8L");
        file.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
        file.extend_from_slice(&chunk);
        file
    }

    #[test]
    fn oversized_header_is_rejected_before_decoding() {
        assert_eq!(
            super::decode_image(&huge_webp()).err(),
            Some("image exceeds pixel limit")
        );
        assert!(super::decode(&huge_webp(), 32).is_none());
    }

    #[test]
    fn zero_side_returns_immediately_without_looping() {
        assert!(super::decode(b"<svg/>", 0).is_none());
        let image = stilra_image_decode::Image {
            width: 4,
            height: 4,
            pixels: vec![0xffff_ffff; 16],
        };
        let raster = super::scale_image(&image, 0);
        assert_eq!(raster.side, 0);
        assert!(raster.pixels.is_empty());
    }
}
