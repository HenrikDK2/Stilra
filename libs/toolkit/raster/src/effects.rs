mod sampling;

pub use sampling::Region;

use crate::{Canvas, Color, Mask, Path, Rect, path::Command};

/// Number of box blur passes that together approximate one Gaussian blur.
const BOX_PASSES: usize = 3;

/// Largest box width averaged with the fixed-point reciprocal. Wider boxes
/// fall back to integer division.
const RECIPROCAL_MAX_WIDTH: u64 = 511;

/// Fixed-point shift of `BoxFilter::reciprocal`.
const RECIPROCAL_SHIFT: u32 = 32;

/// Retained shadow for one panel surface. Placement and tint belong to the canvas.
#[derive(Default)]
pub struct Shadow {
    mask: Mask,
    /// Outline the cached mask was built from.
    commands: Vec<Command>,
    /// Blur sigma the cached mask was built with; `None` before the first build.
    sigma: Option<f32>,
}

impl Shadow {
    /// Return the shadow mask, rebuilding it only when size, outline, or sigma changed.
    pub fn get(&mut self, width: usize, height: usize, outline: &Path, sigma: f32) -> &Mask {
        if self.mask.width != width
            || self.mask.height != height
            || self.sigma != Some(sigma)
            || self.commands != outline.commands
        {
            self.mask.resize(width, height);
            self.mask.shadow(outline, sigma);
            // Rebuilds are rare; keep only the coverage between them.
            self.mask.release_scratch();
            self.commands.clone_from(&outline.commands);
            self.sigma = Some(sigma);
        }

        &self.mask
    }
}

/// One box blur pass: a rounded mean over `2 * radius + 1` samples.
#[derive(Clone, Copy)]
struct BoxFilter {
    radius: usize,
    /// Number of samples in the box.
    width: u64,
    /// `2^RECIPROCAL_SHIFT / width`, rounded up.
    reciprocal: u64,
}

impl BoxFilter {
    fn new(radius: usize) -> Self {
        let width = (2 * radius + 1) as u64;

        Self {
            radius,
            width,
            reciprocal: (1u64 << RECIPROCAL_SHIFT).div_ceil(width),
        }
    }

    /// Rounded mean of `sum` over the box width.
    #[inline]
    fn average(self, sum: u64) -> u8 {
        let biased = sum + self.width / 2;

        // For short boxes, rounding the reciprocal up cannot change the
        // quotient: the product error stays below one remainder unit.
        if self.width <= RECIPROCAL_MAX_WIDTH {
            ((biased * self.reciprocal) >> RECIPROCAL_SHIFT) as u8
        } else {
            (biased / self.width) as u8
        }
    }
}

/// Radii of three odd box widths chosen so their combined variance matches a
/// Gaussian of `sigma`. Earlier passes use the smaller radius.
fn box_radii(sigma: f32) -> [usize; BOX_PASSES] {
    let ideal_width = (4. * sigma * sigma + 1.).sqrt();
    let lower_radius = ((ideal_width as usize).saturating_sub(1) / 2).min(i32::MAX as usize / 4);
    let lower_width = (2 * lower_radius + 1) as f32;
    let variance_term = 3. * (lower_width + 2.).powi(2) - 3. - 12. * sigma * sigma;
    let lower_passes = (variance_term / (4. * lower_width + 4.)).round() as usize;

    std::array::from_fn(|pass| lower_radius + usize::from(pass >= lower_passes))
}

/// Add each sample of `row` to the matching column sum.
#[inline]
fn add_row(sums: &mut [u64], row: &[u8]) {
    for (sum, &value) in sums.iter_mut().zip(row) {
        *sum += value as u64;
    }
}

/// Subtract each sample of `row` from the matching column sum.
#[inline]
fn subtract_row(sums: &mut [u64], row: &[u8]) {
    for (sum, &value) in sums.iter_mut().zip(row) {
        *sum -= value as u64;
    }
}

impl Mask {
    /// Build a shadow for an outline in mask-local coordinates. Leave padding
    /// for the blur, then offset the cached mask when compositing.
    pub fn shadow(&mut self, outline: &crate::Path, sigma: f32) {
        self.fill(outline, crate::FillRule::NonZero);
        self.blur(sigma);
    }

    /// Blur A8 coverage in place. Use transparent padding of at least three
    /// radii around the outline, then composite at the desired shadow offset.
    pub fn blur(&mut self, sigma: f32) {
        if self.width == 0 || self.height == 0 || sigma <= 0. {
            return;
        }

        let mut scratch = self.scratch.take().unwrap_or_default();
        scratch.temp.resize(self.pixels.len(), 0);
        scratch.sums.resize(self.width, 0u64);

        for radius in box_radii(sigma) {
            if radius == 0 {
                continue;
            }

            let filter = BoxFilter::new(radius);
            self.box_blur_rows(filter, &mut scratch.temp);
            self.box_blur_columns(filter, &scratch.temp, &mut scratch.sums);
        }

        self.scratch = Some(scratch);
    }

    /// Horizontal pass from `pixels` into `temp`. Samples outside the row count as zero.
    fn box_blur_rows(&self, filter: BoxFilter, temp: &mut [u8]) {
        let width = self.width;
        let radius = filter.radius;

        for y in 0..self.height {
            let start = y * width;
            let row = &self.pixels[start..start + width];

            // Identical source rows blur to identical output rows.
            if y > 0 && row == &self.pixels[start - width..start] {
                temp.copy_within(start - width..start, start);
                continue;
            }

            // Sliding sum over samples x - radius ..= x + radius.
            let blurred = &mut temp[start..start + width];
            let mut sum: u64 = row.iter().take(radius).map(|&value| value as u64).sum();

            for (x, output) in blurred.iter_mut().enumerate() {
                if let Some(&entering) = row.get(x + radius) {
                    sum += entering as u64;
                }

                *output = filter.average(sum);

                if x >= radius {
                    sum -= row[x - radius] as u64;
                }
            }
        }
    }

    /// Vertical pass from `temp` back into `pixels`, keeping one running sum
    /// per column in `sums`. Rows outside the mask count as zero.
    fn box_blur_columns(&mut self, filter: BoxFilter, temp: &[u8], sums: &mut [u64]) {
        let width = self.width;
        let height = self.height;
        let radius = filter.radius;

        // Prime the sums with the rows below the first output row.
        sums.fill(0);

        for row in temp.chunks_exact(width).take(radius) {
            add_row(sums, row);
        }

        for y in 0..height {
            let start = y * width;

            // When the entering and leaving rows match, the sums and therefore
            // the output row stay the same as the previous row.
            if y > radius && y + radius < height {
                let entering = (y + radius) * width;
                let leaving = (y - radius - 1) * width;

                if temp[entering..entering + width] == temp[leaving..leaving + width] {
                    self.pixels.copy_within(start - width..start, start);
                    continue;
                }
            }

            if y > radius {
                let leaving = (y - radius - 1) * width;
                subtract_row(sums, &temp[leaving..]);
            }

            if y + radius < height {
                let entering = (y + radius) * width;
                add_row(sums, &temp[entering..]);
            }

            for (output, &sum) in self.pixels[start..].iter_mut().zip(&*sums) {
                *output = filter.average(sum);
            }
        }
    }
}

impl Canvas<'_> {
    /// Blend packed premultiplied ARGB through a destination-sized coverage mask.
    pub fn blit_masked(
        &mut self,
        source: &[u32],
        (width, height): (usize, usize),
        destination: Rect,
        mask: &crate::Mask,
    ) {
        let clip = self.clip.intersect(destination);

        if clip.width == 0 || clip.height == 0 || width == 0 || height == 0 {
            return;
        }

        assert!(source.len() / width >= height);
        assert_eq!(
            (mask.width, mask.height),
            (destination.width as usize, destination.height as usize)
        );
        let left = (clip.x - destination.x) as usize;

        for y in clip.y..clip.y + clip.height as i32 {
            let row = (y - destination.y) as usize;
            let source = &source[row * height / mask.height * width..][..width];
            let coverage = &mask.pixels[row * mask.width + left..][..clip.width as usize];
            let start = self.pixel_index(clip.x, y);
            let pixels = &mut self.pixels[start..][..clip.width as usize];

            if mask.width == width {
                for ((pixel, &alpha), &source) in
                    pixels.iter_mut().zip(coverage).zip(&source[left..])
                {
                    blit_pixel(pixel, source, alpha);
                }
            } else {
                for (column, (pixel, &alpha)) in pixels.iter_mut().zip(coverage).enumerate() {
                    blit_pixel(pixel, source[(column + left) * width / mask.width], alpha);
                }
            }
        }
    }

    /// Bilinear source-over from tightly packed straight ARGB (stilra-image).
    pub fn blit(
        &mut self,
        source: &[u32],
        source_width: usize,
        source_height: usize,
        destination: Rect,
    ) {
        self.blit_sampled(
            source,
            (source_width, source_height),
            destination,
            255,
            |pixel| Color::from_rgba(pixel.rotate_left(8)).0,
        );
    }

    /// Bilinear source-over from tightly packed premultiplied ARGB.
    pub fn blit_premultiplied(
        &mut self,
        source: &[u32],
        (width, height): (usize, usize),
        destination: Rect,
    ) {
        self.blit_premultiplied_opacity(source, (width, height), destination, 255);
    }

    /// Bilinear source-over of the `region` of premultiplied pixels, stretched over
    /// `destination` with uniform opacity. Only the part of `destination` inside the
    /// clip is sampled, so a small crop of a huge image costs a window's worth of pixels.
    pub fn blit_premultiplied_region(
        &mut self,
        source: &[u32],
        size: (usize, usize),
        region: Region,
        destination: Rect,
        opacity: u8,
    ) {
        self.blit_region_sampled((source, size), region, destination, opacity, |pixel| pixel);
    }

    /// Bilinear source-over with uniform opacity applied to premultiplied pixels.
    pub fn blit_premultiplied_opacity(
        &mut self,
        source: &[u32],
        (width, height): (usize, usize),
        destination: Rect,
        opacity: u8,
    ) {
        self.blit_sampled(source, (width, height), destination, opacity, |pixel| pixel);
    }
}

#[inline]
fn blit_pixel(pixel: &mut u32, source: u32, alpha: u8) {
    if alpha == 255 && source >> 24 == 255 {
        *pixel = source;
    } else if alpha != 0 && source != 0 {
        // A clear pixel changes nothing, and close to half of an icon is clear.
        Color(source).over(pixel, alpha);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stilra_sys_pixels::coverage::over_pixel;

    /// Skipped and copied pixels must come out as the full blend gives them.
    #[test]
    fn masked_pixels_match_the_blend_of_each_pixel() {
        let mut state = 0x9e37_79b9u32;
        let mut random = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        let (width, height) = (23, 17);
        let source: Vec<u32> = (0..width * height)
            .map(|index| match index % 5 {
                0 | 1 => 0,
                2 => random() | 0xff00_0000,
                _ => random(),
            })
            .collect();

        // As stored, enlarged and reduced.
        for (across, down) in [(23, 17), (40, 31), (9, 5)] {
            let mask = crate::Mask {
                width: across,
                height: down,
                pixels: (0..across * down)
                    .map(|index| [255, 0, random() as u8][index % 3])
                    .collect(),
                ..Default::default()
            };
            let mut pixels: Vec<u32> = (0..across * down).map(|_| random()).collect();
            let before = pixels.clone();
            let area = Rect {
                x: 0,
                y: 0,
                width: across as u32,
                height: down as u32,
            };
            Canvas::new(&mut pixels, across as u32, down as u32, across).blit_masked(
                &source,
                (width, height),
                area,
                &mask,
            );

            for (index, pixel) in pixels.into_iter().enumerate() {
                let (x, y) = (index % across, index / across);
                let shown = source[y * height / down * width + x * width / across];
                let expected = over_pixel(before[index], shown, mask.pixels[index]);
                assert_eq!(pixel, expected, "{shown:x} at {x},{y} of {across}x{down}");
            }
        }
    }
}
