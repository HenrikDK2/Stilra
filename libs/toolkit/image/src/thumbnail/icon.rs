//! Fit bounded Windows icon frames into a transparent tile.
use super::Image;

pub(super) fn fit(mut image: Image, size: (usize, usize), count: usize) -> Box<[u32]> {
    let scale = (size.0 as f64 / image.width as f64).min(size.1 as f64 / image.height as f64);
    let width = ((image.width as f64 * scale).round() as usize).clamp(1, size.0);
    let height = ((image.height as f64 * scale).round() as usize).clamp(1, size.1);
    let left = (size.0 - width) / 2;
    let top = (size.1 - height) / 2;

    if scale < 1.0 {
        let mut canvas = vec![0; count];
        let mut columns = [(0, 0); 256];
        for (x, span) in columns[..width].iter_mut().enumerate() {
            *span = (x * image.width / width, (x + 1) * image.width / width);
        }
        for y in 0..height {
            let first = y * image.height / height;
            let last = (y + 1) * image.height / height;
            let start = (y + top) * size.0 + left;
            let area = &image.pixels[first * image.width..last * image.width];
            for (dst, &(a, b)) in canvas[start..start + width].iter_mut().zip(&columns) {
                // Icon frames are at most 256². Even with rounding, the maximum
                // weighted sum is 256² × (255² + 255 / 2), which fits in u32.
                let mut sums = [0u32; 4];
                for row in area.chunks_exact(image.width) {
                    for &pixel in &row[a..b] {
                        let [alpha, red, green, blue] = pixel.to_be_bytes().map(u32::from);
                        sums[0] += alpha * 255;
                        sums[1] += alpha * red;
                        sums[2] += alpha * green;
                        sums[3] += alpha * blue;
                    }
                }
                let weight = ((last - first) * (b - a) * 255) as u32;
                *dst = u32::from_be_bytes(sums.map(|sum| ((sum + weight / 2) / weight) as u8));
            }
        }
        return canvas.into_boxed_slice();
    }

    // With no reduction every output samples one pixel. Premultiply each
    // source once, keeping the generic filter's round-to-nearest convention.
    for pixel in &mut image.pixels {
        let [a, r, g, b] = pixel.to_be_bytes();
        let channel = |c: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
        *pixel = u32::from_be_bytes([a, channel(r), channel(g), channel(b)]);
    }
    if (image.width, image.height) == size {
        return image.pixels.into_boxed_slice();
    }

    let mut canvas = vec![0; count];
    for y in 0..height {
        let start = (top + y) * size.0 + left;
        let row = y * image.height / height * image.width;
        // Advance floor(x * source_width / width) without per-pixel division.
        let mut source = row;
        let mut phase = 0;
        for pixel in &mut canvas[start..start + width] {
            *pixel = image.pixels[source];
            phase += image.width;
            if phase >= width {
                source += 1;
                phase -= width;
            }
        }
    }
    canvas.into_boxed_slice()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::thumbnail::resize;

    #[test]
    fn maximum_white_frame_rounds_without_overflow() {
        let image = Image {
            width: 256,
            height: 256,
            pixels: vec![u32::MAX; 256 * 256],
        };
        assert_eq!(&*fit(image, (1, 1), 1), &[u32::MAX]);
    }

    #[test]
    fn fitting_matches_box_filter_with_alpha_and_padding() {
        for (width, height) in [(1, 1), (2, 9), (13, 3), (17, 17), (256, 256), (256, 1)] {
            let image = Image {
                width,
                height,
                pixels: (0..width * height)
                    .map(|i| {
                        let [x, a] = (i as u16).to_le_bytes();
                        u32::from_be_bytes([a.wrapping_add(x), x, 255 - x, a])
                    })
                    .collect(),
            };
            for size in [
                (1, 1),
                (width, height),
                (31, 32),
                (144, 144),
                (259, 271),
                (512, 3),
            ] {
                let scale = (size.0 as f64 / width as f64).min(size.1 as f64 / height as f64);
                let w = ((width as f64 * scale).round() as usize).clamp(1, size.0);
                let h = ((height as f64 * scale).round() as usize).clamp(1, size.1);
                let frame = resize(&image, (w, h), false);
                let mut expected = vec![0; size.0 * size.1];
                for (y, line) in frame.chunks_exact(w).enumerate() {
                    let start = ((size.1 - h) / 2 + y) * size.0 + (size.0 - w) / 2;
                    expected[start..start + w].copy_from_slice(line);
                }
                assert_eq!(&*fit(image.clone(), size, expected.len()), expected);
            }
        }
    }
}
