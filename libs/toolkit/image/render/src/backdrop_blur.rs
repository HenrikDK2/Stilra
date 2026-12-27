//! Blurred backdrops from decoded still images.

use crate::{Error, Image, Mode, dimensions, render};

const DOWNSCALE: usize = 8;
const RADIUS: usize = 2;
const PASSES: usize = 2;
const OPAQUE: u32 = 0xff00_0000;

/// Builds an opaque backdrop by center-cropping the source, blurring at
/// one-eighth the output size, and stretching to the requested dimensions.
///
/// ```
/// use stilra_image_decode::decode;
/// use stilra_image_render::BackdropBlur;
///
/// # fn example(bytes: &[u8]) -> Result<Vec<u32>, stilra_image_api::Error> {
/// let image = decode(bytes)?;
/// BackdropBlur::default()
///     .background(0x0014_161c)
///     .render(&image, (1920, 1080))
/// # }
/// ```
#[derive(Default)]
pub struct BackdropBlur {
    background: u32,
}

impl BackdropBlur {
    /// Composites transparent source pixels over this RGB color. Defaults to black.
    pub fn background(mut self, rgb: u32) -> Self {
        self.background = rgb & 0x00ff_ffff;
        self
    }

    /// Returns row-major opaque pixels for the requested (width, height).
    pub fn render(&self, image: &Image, size: (usize, usize)) -> Result<Vec<u32>, Error> {
        let blurred = self.prepare(image, size, Mode::Fill)?;
        self.stretch(&blurred, size)
    }

    /// Releases the decoded source before allocating the output-sized raster.
    pub fn render_owned(&self, image: Image, size: (usize, usize)) -> Result<Vec<u32>, Error> {
        let blurred = self.prepare(&image, size, Mode::Fill)?;
        drop(image);

        self.stretch(&blurred, size)
    }

    pub fn prepare(
        &self,
        image: &Image,
        (width, height): (usize, usize),
        mode: Mode,
    ) -> Result<Image, Error> {
        dimensions(width, height)?;
        let small_width = (width / DOWNSCALE).max(1);
        let small_height = (height / DOWNSCALE).max(1);
        let mut pixels = render(
            Some(image),
            small_width,
            small_height,
            mode,
            self.background,
        )?;

        blur(&mut pixels, small_width, small_height);

        Ok(Image {
            width: small_width,
            height: small_height,
            pixels,
        })
    }

    fn stretch(&self, blurred: &Image, (width, height): (usize, usize)) -> Result<Vec<u32>, Error> {
        render(Some(blurred), width, height, Mode::Stretch, self.background)
    }
}

fn blur(pixels: &mut [u32], width: usize, height: usize) {
    // Both passes reuse the same row and column scratch.
    let mut scratch = vec![0; width.max(height) + height];
    let (line, column) = scratch.split_at_mut(width.max(height));

    for _ in 0..PASSES {
        for row in pixels.chunks_exact_mut(width) {
            blur_line(row, &mut line[..width]);
            row.copy_from_slice(&line[..width]);
        }

        for x in 0..width {
            for (row, value) in pixels.chunks_exact(width).zip(column.iter_mut()) {
                *value = row[x];
            }

            blur_line(column, &mut line[..height]);

            for (row, &value) in pixels.chunks_exact_mut(width).zip(&line[..height]) {
                row[x] = value;
            }
        }
    }
}

/// Averages each pixel with its neighbours, clipping the window at the ends.
fn blur_line(line: &[u32], scratch: &mut [u32]) {
    let last = line.len() - 1;

    for (index, out) in scratch.iter_mut().enumerate() {
        let from = index.saturating_sub(RADIUS);
        let to = (index + RADIUS).min(last);
        let count = (to - from + 1) as u32;
        let mut sums = [0u32; 3];

        for pixel in &line[from..=to] {
            for (channel, sum) in sums.iter_mut().enumerate() {
                *sum += pixel >> (16 - 8 * channel) & 255;
            }
        }

        *out = OPAQUE | (sums[0] / count) << 16 | (sums[1] / count) << 8 | (sums[2] / count);
    }
}
