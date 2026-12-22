//! Black bars around the preview a camera embeds in a photo.

use super::crop_size;
use crate::Image;
use std::ops::Range;

/// Mean of the brightest channel up to which an edge of a preview is a bar.
const BAR_BRIGHTNESS: u64 = 32;

/// Cut the black bars some cameras add to fill a preview of another shape than the image.
pub(super) fn cut(image: Image, shape: (usize, usize)) -> Image {
    let (width, height) = crop_size((image.width, image.height), shape, true);
    let (left, top) = ((image.width - width) / 2, (image.height - height) / 2);
    let edges = if top > 0 {
        let bottom = top + height;
        [
            (0..top, 0..image.width),
            (bottom..image.height, 0..image.width),
        ]
    } else if left > 0 {
        let right = left + width;
        [
            (0..image.height, 0..left),
            (0..image.height, right..image.width),
        ]
    } else {
        return image;
    };

    let bar = |(rows, columns): (Range<usize>, Range<usize>)| {
        let count = (rows.len() * columns.len()) as u64;
        let sum: u64 = rows
            .flat_map(|row| &image.pixels[row * image.width..][columns.clone()])
            .map(|pixel| {
                let [_, red, green, blue] = pixel.to_be_bytes();
                u64::from(red.max(green).max(blue))
            })
            .sum();
        sum <= count * BAR_BRIGHTNESS
    };

    if !edges.into_iter().all(bar) {
        return image;
    }

    let pixels = image
        .pixels
        .chunks_exact(image.width)
        .skip(top)
        .take(height)
        .flat_map(|row| &row[left..left + width])
        .copied()
        .collect();
    Image {
        width,
        height,
        pixels,
    }
}
