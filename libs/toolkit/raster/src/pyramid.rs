//! Prefiltered half-size levels, so a large downscale averages its source pixels
//! instead of skipping most of them.

use crate::{Canvas, Rect, Region};

struct Level {
    size: (usize, usize),
    pixels: Vec<u32>,
}

/// Lazily built 2×2 box-filtered levels of one premultiplied image.
///
/// ```
/// use stilra_raster::Pyramid;
/// let pyramid = Pyramid::default();
/// assert_eq!(pyramid.levels(), 0);
/// ```
#[derive(Default)]
pub struct Pyramid {
    levels: Vec<Level>,
}

/// Mean of four premultiplied pixels, channel by channel, rounded.
#[inline]
fn average(pixels: [u32; 4]) -> u32 {
    // Two channels per half, 16 bits apart: four bytes and the rounding fit in 10 bits.
    const HALF: u32 = 0x00ff_00ff;
    let sum = |shift: u32| {
        pixels
            .iter()
            .fold(0x0002_0002, |sum, pixel| sum + (pixel >> shift & HALF))
    };

    (sum(8) << 6 & !HALF) | (sum(0) >> 2 & HALF)
}

fn halve((width, height): (usize, usize), pixels: &[u32]) -> Level {
    let size = (width.div_ceil(2), height.div_ceil(2));
    let mut half = Vec::with_capacity(size.0 * size.1);

    for y in 0..size.1 {
        let top = &pixels[2 * y * width..][..width];
        let bottom = &pixels[(2 * y + 1).min(height - 1) * width..][..width];

        let (top, top_edge) = top.as_chunks::<2>();
        let (bottom, bottom_edge) = bottom.as_chunks::<2>();
        half.extend(
            top.iter()
                .zip(bottom)
                .map(|(&[a, b], &[c, d])| average([a, b, c, d])),
        );
        if let (&[top], &[bottom]) = (top_edge, bottom_edge) {
            half.push(average([top, top, bottom, bottom]));
        }
    }

    Level { size, pixels: half }
}

impl Pyramid {
    /// Every level of `source` down to a single pixel, for a decoder thread to
    /// build ahead of drawing. About a third of the image's memory and work.
    pub fn build(source: &[u32], size: (usize, usize)) -> Self {
        let mut pyramid = Self::default();
        pyramid.level_for(source, size, f64::INFINITY);
        pyramid
    }

    /// Number of levels built so far, below the full-size image.
    pub fn levels(&self) -> usize {
        self.levels.len()
    }

    /// The level to sample when each destination pixel spans `step` source pixels:
    /// 0 is the image itself and level `n` is built on demand.
    fn level_for(&mut self, source: &[u32], size: (usize, usize), step: f64) -> usize {
        let wanted = step.log2().floor().max(0.0) as usize;

        while self.levels.len() < wanted {
            let (size, pixels) = self
                .levels
                .last()
                .map_or((size, source), |level| (level.size, &level.pixels));

            if size.0 <= 1 && size.1 <= 1 {
                break;
            }

            let level = halve(size, pixels);
            self.levels.push(level);
        }

        wanted.min(self.levels.len())
    }

    /// Blit `region` of the premultiplied `source` over `destination`, averaging when
    /// the image shrinks by more than half and interpolating when it grows.
    pub fn blit(
        &mut self,
        canvas: &mut Canvas,
        (source, size): (&[u32], (usize, usize)),
        region: Region,
        destination: Rect,
        opacity: u8,
    ) {
        let clip = canvas.clip.intersect(destination);
        if opacity == 0 || clip.width == 0 || clip.height == 0 || size.0 == 0 || size.1 == 0 {
            return;
        }

        let step = (region.width / f64::from(destination.width))
            .min(region.height / f64::from(destination.height));
        let level = self.level_for(source, size, step);

        if level == 0 {
            canvas.blit_premultiplied_region(source, size, region, destination, opacity);
            return;
        }

        let Level { size, pixels } = &self.levels[level - 1];
        let shrink = f64::from(1_u32 << level);
        let region = Region {
            x: region.x / shrink,
            y: region.y / shrink,
            width: region.width / shrink,
            height: region.height / shrink,
        };
        canvas.blit_premultiplied_region(pixels, *size, region, destination, opacity);
    }
}

#[test]
fn halving_averages_each_block_and_keeps_odd_edges() {
    let level = halve((3, 1), &[0xff00_0000, 0xffff_ffff, 0xff10_2030]);

    assert_eq!(level.size, (2, 1));
    assert_eq!(level.pixels[0], 0xff80_8080);
    assert_eq!(level.pixels[1], 0xff10_2030);
}

#[test]
fn deep_levels_stop_at_a_single_pixel() {
    let mut pyramid = Pyramid::default();
    let level = pyramid.level_for(&[0xff00_0000; 16], (4, 4), 64.0);

    assert_eq!((level, pyramid.levels()), (2, 2));
}

#[test]
fn a_prebuilt_pyramid_holds_every_level_and_builds_nothing_more() {
    let source = [0xff00_0000; 64];
    let mut pyramid = Pyramid::build(&source, (8, 8));

    assert_eq!(pyramid.levels(), 3);
    assert_eq!(pyramid.level_for(&source, (8, 8), 64.0), 3);
    assert_eq!(pyramid.levels(), 3);
}

#[test]
fn averages_round_every_channel_on_its_own() {
    let channel = |pixels: [u32; 4], shift: u32| {
        let sum: u32 = pixels.iter().map(|pixel| pixel >> shift & 255).sum();
        ((sum + 2) / 4) << shift
    };

    for pixels in [
        [u32::MAX; 4],
        [0xffff_ffff, 0xffff_ffff, 0xffff_ffff, 0xfefd_fcfb],
        [0x0100_0100, 0x0100_01ff, 0x0000_ff00, 0x00ff_0002],
        [0x1234_5678, 0x9abc_def0, 0x0fed_cba9, 0x8765_4321],
        [0, 0, 0x0001_0001, 0x0101_0101],
    ] {
        let expected = [0, 8, 16, 24].map(|shift| channel(pixels, shift));
        assert_eq!(average(pixels), expected.iter().sum::<u32>(), "{pixels:x?}");
    }
}

#[test]
fn invisible_blits_do_not_build_levels() {
    let mut p = Pyramid::default();
    let mut pixels = [0; 4];
    let mut canvas = Canvas::new(&mut pixels, 2, 2, 2);
    let src = [0xff123456; 64];
    for (x, a, levels) in [(0, 0, 0), (2, 255, 0), (0, 255, 2)] {
        p.blit(
            &mut canvas,
            (&src, (8, 8)),
            Region::whole((8, 8)),
            Rect::new(x, 0, 2, 2),
            a,
        );
        assert_eq!(p.levels(), levels);
    }

    assert_eq!(pixels, [0xff123456; 4]);
}
