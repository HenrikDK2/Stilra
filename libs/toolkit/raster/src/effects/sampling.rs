//! Bilinear sampling for straight and premultiplied ARGB images.

use super::blit_pixel;
use crate::{Canvas, Rect};

/// Reuse horizontal coordinates down each stripe without allocating for the image width.
const COLUMNS: usize = 128;

/// Source samples for one destination pixel along one axis.
#[derive(Clone, Copy, Default)]
struct AxisSample {
    /// Source index at or before the sample position.
    near: usize,
    /// Next source index, clamped to the last sample.
    far: usize,
    /// Weight of `far`, from 0 to 1.
    far_weight: f64,
}

/// A rectangle of source pixels, with fractional edges, that fills a destination.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Region {
    /// The whole of a `width` × `height` image.
    pub fn whole((width, height): (usize, usize)) -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            width: width as f64,
            height: height as f64,
        }
    }
}

/// Map destination `position` inside the span `start..start + length` to the
/// source samples `origin..origin + span`, aligning pixel centers.
#[inline]
fn sample_axis(
    position: i32,
    (start, length): (i32, u32),
    (origin, span): (f64, f64),
    source_length: usize,
) -> AxisSample {
    let source_position =
        (((position as f64 - start as f64 + 0.5) * span / f64::from(length)) + origin - 0.5)
            .clamp(0., source_length as f64 - 1.);
    let near = source_position as usize;

    AxisSample {
        near,
        far: (near + 1).min(source_length - 1),
        far_weight: source_position.fract(),
    }
}

/// Four premultiplied source colors around one sample position.
struct Neighborhood {
    top_left: u32,
    top_right: u32,
    bottom_left: u32,
    bottom_right: u32,
}

/// Interpolate each 8-bit channel of the neighborhood and round.
#[inline]
fn bilinear(colors: &Neighborhood, x_weight: f64, y_weight: f64) -> u32 {
    let interpolate = |shift: u32| {
        let channel = |color: u32| f64::from((color >> shift) & 255);
        let top_left = channel(colors.top_left);
        let bottom_left = channel(colors.bottom_left);
        let top = top_left + (channel(colors.top_right) - top_left) * x_weight;
        let bottom = bottom_left + (channel(colors.bottom_right) - bottom_left) * x_weight;
        let value = top + (bottom - top) * y_weight;

        // Channels lie in 0..=255. Compare with the exact half-integer to
        // match round(), even for the float immediately below a tie.
        let whole = value as u32;
        (whole + u32::from(value >= f64::from(whole) + 0.5)) << shift
    };
    let alpha = if (colors.top_left & colors.top_right & colors.bottom_left & colors.bottom_right)
        >> 24
        == 255
    {
        0xff00_0000
    } else {
        interpolate(24)
    };

    alpha | interpolate(16) | interpolate(8) | interpolate(0)
}

impl Canvas<'_> {
    pub(super) fn blit_sampled(
        &mut self,
        source: &[u32],
        size: (usize, usize),
        destination: Rect,
        opacity: u8,
        premultiply: impl Fn(u32) -> u32,
    ) {
        self.blit_region_sampled(
            source,
            size,
            Region::whole(size),
            destination,
            opacity,
            premultiply,
        );
    }

    pub(super) fn blit_region_sampled(
        &mut self,
        source: &[u32],
        (source_width, source_height): (usize, usize),
        region: Region,
        destination: Rect,
        opacity: u8,
        premultiply: impl Fn(u32) -> u32,
    ) {
        if source_width == 0 || source_height == 0 || destination.width == 0 {
            return;
        }

        assert!(source.len() / source_width >= source_height);
        let clip = self.clip.intersect(destination);
        if clip.width == 0 || clip.height == 0 || opacity == 0 {
            return;
        }

        let mut columns = [AxisSample::default(); COLUMNS];
        for left in (clip.x..clip.x + clip.width as i32).step_by(COLUMNS) {
            let count = ((clip.x + clip.width as i32 - left) as usize).min(COLUMNS);
            let columns = &mut columns[..count];
            for (i, column) in columns.iter_mut().enumerate() {
                *column = sample_axis(
                    left + i as i32,
                    (destination.x, destination.width),
                    (region.x, region.width),
                    source_width,
                );
            }

            for y in clip.y..clip.y + clip.height as i32 {
                let row = sample_axis(
                    y,
                    (destination.y, destination.height),
                    (region.y, region.height),
                    source_height,
                );
                let top = &source[row.near * source_width..][..source_width];
                let bottom = &source[row.far * source_width..][..source_width];
                let start = self.pixel_index(left, y);
                let pixels = &mut self.pixels[start..][..count];

                for (out, column) in pixels.iter_mut().zip(columns.iter()) {
                    let top_left = premultiply(top[column.near]);
                    let pixel = if column.far_weight == 0.0 && row.far_weight == 0.0 {
                        top_left
                    } else {
                        let colors = Neighborhood {
                            top_left,
                            top_right: premultiply(top[column.far]),
                            bottom_left: premultiply(bottom[column.near]),
                            bottom_right: premultiply(bottom[column.far]),
                        };
                        bilinear(&colors, column.far_weight, row.far_weight)
                    };
                    blit_pixel(out, pixel, opacity);
                }
            }
        }
    }
}

#[test]
fn interpolation_preserves_the_float_just_below_a_half_channel() {
    // Adding 0.5 before truncating would round this predecessor to 1.0.
    let colors = Neighborhood {
        top_left: 0,
        top_right: 0x0101_0101,
        bottom_left: 0,
        bottom_right: 0x0101_0101,
    };

    assert_eq!(bilinear(&colors, 0.5_f64.next_down(), 0.0), 0);
    assert_eq!(bilinear(&colors, 0.5, 0.0), 0x0101_0101);
}

#[test]
fn a_region_crops_the_source_and_fills_the_destination() {
    let source = [0xff00_0000, 0xff00_00ff, 0xffff_0000];
    let mut pixels = [0; 2];
    let mut canvas = Canvas::new(&mut pixels, 2, 1, 2);
    let region = Region {
        x: 1.0,
        y: 0.0,
        width: 2.0,
        height: 1.0,
    };

    canvas.blit_premultiplied_region(&source, (3, 1), region, Rect::new(0, 0, 2, 1), 255);
    assert_eq!(pixels, [0xff00_00ff, 0xffff_0000]);
}
