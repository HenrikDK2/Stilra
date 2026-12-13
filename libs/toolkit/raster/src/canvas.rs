use crate::Mask;
use stilra_color::Rgba;

/// Integer pixel rectangle with origin at its top-left corner.
#[derive(Clone, Copy, Debug, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Overlap of both rectangles; empty rectangles keep a zero width or height.
    pub(crate) fn intersect(self, other: Self) -> Self {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self
            .x
            .saturating_add_unsigned(self.width)
            .min(other.x.saturating_add_unsigned(other.width));
        let bottom = self
            .y
            .saturating_add_unsigned(self.height)
            .min(other.y.saturating_add_unsigned(other.height));

        Self::new(
            x,
            y,
            right.saturating_sub(x).max(0) as u32,
            bottom.saturating_sub(y).max(0) as u32,
        )
    }
}

/// Premultiplied ARGB color, alpha in the top byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(pub u32);

impl Color {
    /// Converts straight-alpha `0xRRGGBBAA` into premultiplied ARGB.
    pub fn from_rgba(rgba: u32) -> Self {
        Rgba::from_u32(rgba).into()
    }

    /// Source-over blend of this color scaled by `coverage` onto `dst`.
    pub(crate) fn over(self, dst: &mut u32, coverage: u8) {
        let scale = |value: u32, factor: u32| (value * factor + 127) / 255;
        let source = self.0;
        let coverage = u32::from(coverage);
        let inverse_alpha = 255 - scale(source >> 24, coverage);
        let mut blended = 0;

        for shift in [0, 8, 16, 24] {
            let source_channel = scale((source >> shift) & 255, coverage);
            let dst_channel = scale((*dst >> shift) & 255, inverse_alpha);
            blended |= (source_channel + dst_channel).min(255) << shift;
        }

        *dst = blended;
    }
}

impl From<Rgba> for Color {
    /// Premultiplies a straight-alpha color.
    fn from(color: Rgba) -> Self {
        Self(color.premultiplied_argb())
    }
}

/// Coverage rows are compared in blocks of this many pixels to find uniform runs.
const UNIFORM_BLOCK: usize = 32;

/// Drawing target over a borrowed premultiplied ARGB surface, with a clip rectangle.
pub struct Canvas<'a> {
    /// Cached icon masks.
    pub(crate) icons: crate::Icon,
    pub(crate) pixels: &'a mut [u32],
    /// Row pitch in pixels.
    pub(crate) stride: usize,
    /// Whole surface; the clip never extends past it.
    bounds: Rect,
    pub(crate) clip: Rect,
}

impl<'a> Canvas<'a> {
    pub fn new(pixels: &'a mut [u32], width: u32, height: u32, stride: usize) -> Self {
        Self::in_region(pixels, Rect::new(0, 0, width, height), stride)
    }

    /// Paint in surface coordinates into storage covering only `bounds`.
    ///
    /// ```
    /// use stilra_raster::{Canvas, Rect};
    /// let mut pixels = [0; 20];
    /// let canvas = Canvas::in_region(&mut pixels, Rect::new(10, 5, 5, 4), 5);
    /// ```
    pub fn in_region(pixels: &'a mut [u32], bounds: Rect, stride: usize) -> Self {
        assert!(
            (stride >= bounds.width as usize
                && pixels.len() / stride.max(1) >= bounds.height as usize)
                || bounds.width == 0
        );

        Self {
            pixels,
            stride,
            bounds,
            clip: bounds,
            icons: Default::default(),
        }
    }

    pub(crate) fn pixel_index(&self, x: i32, y: i32) -> usize {
        (y - self.bounds.y) as usize * self.stride + (x - self.bounds.x) as usize
    }

    pub fn set_clip(&mut self, clip: Rect) {
        self.clip = self.bounds.intersect(clip);
    }

    /// Blend a solid rectangle over the clipped surface at full coverage.
    pub fn fill_rect(&mut self, rect: Rect, color: Color) {
        let area = self.clip.intersect(rect);
        let width = area.width as usize;
        if width == 0 {
            return;
        }

        for y in area.y..area.y + area.height as i32 {
            let start = self.pixel_index(area.x, y);
            blend_solid(&mut self.pixels[start..start + width], color);
        }
    }

    /// Blends `color` through `mask` placed with its top-left corner at `(x, y)`.
    pub fn composite(&mut self, mask: &Mask, x: i32, y: i32, color: Color) {
        let area = self
            .clip
            .intersect(Rect::new(x, y, mask.width as u32, mask.height as u32));
        for dy in area.y..area.y + area.height as i32 {
            let width = area.width as usize;

            if width == 0 {
                return;
            }

            let start = self.pixel_index(area.x, dy);
            let source = (dy - y) as usize * mask.width + (area.x - x) as usize;
            let dst = &mut self.pixels[start..start + width];
            let coverage = &mask.pixels[source..source + width];
            // Long uniform rows are common through the center of panel masks.
            let (blocks, tail) = coverage.as_chunks::<UNIFORM_BLOCK>();

            if blocks.iter().all(|block| is_uniform(block, coverage[0]))
                && is_uniform(tail, coverage[0])
            {
                blend_run(dst, color, coverage[0]);
                continue;
            }

            let chunks = dst
                .chunks_mut(UNIFORM_BLOCK)
                .zip(coverage.chunks(UNIFORM_BLOCK));
            for (dst, coverage) in chunks {
                if is_uniform(coverage, coverage[0]) {
                    blend_run(dst, color, coverage[0]);
                    continue;
                }

                for (pixel, &alpha) in dst.iter_mut().zip(coverage) {
                    if alpha != 0 {
                        color.over(pixel, alpha);
                    }
                }
            }
        }
    }
}

/// Whether every byte of `run` equals `value`. An or-reduction over xors
/// vectorizes; a slice comparison calls `bcmp` once per block.
fn is_uniform(run: &[u8], value: u8) -> bool {
    run.iter()
        .fold(0, |difference, &byte| difference | (byte ^ value))
        == 0
}

/// Blends `color` scaled by one uniform `coverage` over a run of pixels.
fn blend_run(dst: &mut [u32], color: Color, coverage: u8) {
    if coverage == 0 {
        return;
    }

    let source = if coverage == 255 {
        color
    } else {
        let channels = color
            .0
            .to_be_bytes()
            .map(|value| ((u32::from(value) * u32::from(coverage) + 127) / 255) as u8);
        Color(u32::from_be_bytes(channels))
    };
    blend_solid(dst, source);
}

// Each 16-bit lane holds one channel product. Bias and fold implement
// round(product / 255) exactly without division.
fn blend_solid(dst: &mut [u32], color: Color) {
    const LANES: u32 = 0x00ff00ff;
    const ROUNDING_BIAS: u32 = 0x00800080;

    let inverse = 255 - (color.0 >> 24);

    if inverse == 0 {
        dst.fill(color.0);
        return;
    }

    let scale = |pair: u32| {
        let product = (pair & LANES) * inverse + ROUNDING_BIAS;
        ((product + ((product >> 8) & LANES)) >> 8) & LANES
    };

    // Packed lanes cannot overflow when every color channel is at most its alpha.
    if color.0.to_be_bytes()[1..]
        .iter()
        .all(|&channel| u32::from(channel) <= 255 - inverse)
    {
        for pixel in dst {
            *pixel = color.0 + (scale(*pixel) | (scale(*pixel >> 8) << 8));
        }

        return;
    }

    for pixel in dst {
        color.over(pixel, 255);
    }
}
