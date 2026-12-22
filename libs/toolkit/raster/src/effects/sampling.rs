//! Bilinear sampling for straight and premultiplied ARGB images.

mod lanes;

use super::blit_pixel;
use crate::{Canvas, Rect};
use lanes::Stripe;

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

/// A row-major image and how its pixels become premultiplied.
struct Source<'a, P> {
    pixels: &'a [u32],
    width: usize,
    premultiply: P,
}

impl<P> Source<'_, P> {
    #[inline]
    fn row(&self, index: usize) -> &[u32] {
        &self.pixels[index * self.width..][..self.width]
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
            (source, size),
            Region::whole(size),
            destination,
            opacity,
            premultiply,
        );
    }

    pub(super) fn blit_region_sampled(
        &mut self,
        (source, (source_width, source_height)): (&[u32], (usize, usize)),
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

        let image = Source {
            pixels: source,
            width: source_width,
            premultiply,
        };
        let premultiply = &image.premultiply;
        let mut stripe = Stripe::new();
        let mut blended = [0; COLUMNS];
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

            stripe.start(columns);
            let unscaled = columns.iter().all(|column| column.far_weight == 0.0);

            for y in clip.y..clip.y + clip.height as i32 {
                let row = sample_axis(
                    y,
                    (destination.y, destination.height),
                    (region.y, region.height),
                    source_height,
                );
                let top = image.row(row.near);
                let start = self.pixel_index(left, y);
                let pixels = &mut self.pixels[start..][..count];

                if unscaled && row.far_weight == 0.0 {
                    for (out, column) in pixels.iter_mut().zip(columns.iter()) {
                        blit_pixel(out, premultiply(top[column.near]), opacity);
                    }
                    continue;
                }

                let unsure = |index: usize| {
                    let (column, bottom) = (columns[index], image.row(row.far));
                    let colors = Neighborhood {
                        top_left: premultiply(top[column.near]),
                        top_right: premultiply(top[column.far]),
                        bottom_left: premultiply(bottom[column.near]),
                        bottom_right: premultiply(bottom[column.far]),
                    };
                    bilinear(&colors, column.far_weight, row.far_weight)
                };
                stripe.blend(columns, row, &image, unsure, &mut blended);
                let blended = &blended[..count];
                let opaque = blended.iter().fold(u32::MAX, |all, pixel| all & pixel) >> 24 == 255;

                if opacity == 255 && opaque {
                    pixels.copy_from_slice(blended);
                } else {
                    for (out, &pixel) in pixels.iter_mut().zip(blended) {
                        blit_pixel(out, pixel, opacity);
                    }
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

/// The lanes must agree with the `f64` blend for every pixel, whatever the zoom.
#[test]
fn stripes_match_the_direct_blend_at_any_zoom_and_transparency() {
    let mut state = 0x9e37_79b9_u32;
    let mut random = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    let size = (61, 23);
    let noise: Vec<u32> = (0..size.0 * size.1).map(|_| random()).collect();
    // One-step differences put many blends on and beside exact ties.
    let ties = noise
        .iter()
        .map(|p| 0xff80_8080 | p & 0x0001_0101)
        .collect();

    for source in [noise, ties] {
        for (x, y, width, height) in [
            (0.0, 0.0, 61.0, 23.0),
            (3.0, 2.0, 40.0, 13.5),
            (0.3, 0.7, 55.1, 19.9),
            (10.0, 5.0, 25.0, 9.0),
            (7.125, 3.5, 12.5, 4.5),
        ] {
            let region = Region {
                x,
                y,
                width,
                height,
            };

            for (out_width, out_height) in [(200, 72), (100, 36), (50, 18), (300, 54), (61, 23)] {
                let destination = Rect::new(-3, 1, out_width, out_height);
                let mut pixels = vec![0x4455_6677; 290 * 80];
                let mut canvas = Canvas::new(&mut pixels, 290, 80, 290);
                canvas.blit_premultiplied_region(&source, size, region, destination, 255);

                for (index, &pixel) in pixels.iter().enumerate() {
                    let (px, py) = ((index % 290) as i32, (index / 290) as i32);
                    let mut expected = 0x4455_6677;
                    if destination.intersect(Rect::new(px, py, 1, 1)).width == 1
                        && destination.intersect(Rect::new(px, py, 1, 1)).height == 1
                    {
                        let column = sample_axis(px, (-3, out_width), (x, width), size.0);
                        let row = sample_axis(py, (1, out_height), (y, height), size.1);
                        let at = |x: usize, y: usize| source[y * size.0 + x];
                        let colors = Neighborhood {
                            top_left: at(column.near, row.near),
                            top_right: at(column.far, row.near),
                            bottom_left: at(column.near, row.far),
                            bottom_right: at(column.far, row.far),
                        };
                        let color = bilinear(&colors, column.far_weight, row.far_weight);
                        blit_pixel(&mut expected, color, 255);
                    }
                    assert_eq!(
                        pixel, expected,
                        "{px},{py} {region:?} {out_width}x{out_height}"
                    );
                }
            }
        }
    }
}
