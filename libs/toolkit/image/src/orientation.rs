//! Pack decoded samples directly into their EXIF display positions.

use crate::Image;

pub(super) fn pack<const CHANNELS: usize>(
    bytes: &[u8],
    size: (usize, usize),
    orientation: u8,
) -> Image {
    let (samples, _) = bytes.as_chunks::<CHANNELS>();
    let pixel = |sample: &[u8; CHANNELS]| {
        let alpha = if CHANNELS == 4 { sample[3] } else { 255 };
        u32::from_be_bytes([alpha, sample[0], sample[1], sample[2]])
    };
    if (2..=8).contains(&orientation) {
        transform(samples, size, orientation, pixel)
    } else {
        Image {
            width: size.0,
            height: size.1,
            pixels: samples.iter().map(pixel).collect(),
        }
    }
}

pub(super) fn transform<T>(
    samples: &[T],
    (width, height): (usize, usize),
    orientation: u8,
    pack: impl Fn(&T) -> u32,
) -> Image {
    let swapped = orientation >= 5;
    let (out_width, out_height) = if swapped {
        (height, width)
    } else {
        (width, height)
    };
    let mut pixels = vec![0; width * height];

    // For transposes, touch only a small group of output rows at a time.
    let strip = if swapped { 32 } else { width };
    for start in (0..width).step_by(strip) {
        let end = (start + strip).min(width);
        for (y, row) in samples.chunks_exact(width).enumerate() {
            for (offset, sample) in row[start..end].iter().enumerate() {
                let x = start + offset;
                let (column, dest_row) = match orientation {
                    2 => (width - 1 - x, y),
                    3 => (width - 1 - x, height - 1 - y),
                    4 => (x, height - 1 - y),
                    5 => (y, x),
                    6 => (height - 1 - y, x),
                    7 => (height - 1 - y, width - 1 - x),
                    8 => (y, width - 1 - x),
                    _ => (x, y),
                };
                pixels[dest_row * out_width + column] = pack(sample);
            }
        }
    }
    Image {
        width: out_width,
        height: out_height,
        pixels,
    }
}

/// Applies EXIF `orientation` to packed pixels.
pub(super) fn orient(image: Image, orientation: u8) -> Image {
    if (2..=8).contains(&orientation) {
        transform(
            &image.pixels,
            (image.width, image.height),
            orientation,
            |&pixel| pixel,
        )
    } else {
        image
    }
}
