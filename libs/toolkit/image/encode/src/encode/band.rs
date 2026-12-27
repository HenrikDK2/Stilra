//! One horizontal band of the image: filtered, summed and compressed on its
//! own so bands can run on separate threads.

use super::{
    Raster,
    adler::adler32,
    bits::BitWriter,
    blocks::write_block,
    filter::Candidates,
    lz77::{Effort, Matcher},
};

use std::ops::Range;

/// Tokens per deflate block.
pub(super) const BLOCK_TOKENS: usize = 1 << 16;

/// Raw channel layout of the encoded rows.
#[derive(Clone, Copy)]
pub(super) enum Channels {
    Rgb,
    Rgba,
}

impl Channels {
    pub(super) fn count(self) -> usize {
        match self {
            Self::Rgb => 3,
            Self::Rgba => 4,
        }
    }
}

/// A compressed band: whole deflate blocks ending byte-aligned, plus the
/// Adler-32 and length of the filtered bytes it holds.
pub(super) struct Band {
    pub(super) deflate: Vec<u8>,
    pub(super) adler: u32,
    pub(super) filtered_len: usize,
}

pub(super) fn encode_band(
    image: &Raster<'_>,
    channels: Channels,
    rows: Range<usize>,
    effort: Effort,
) -> Band {
    let filtered = filter_rows(image, channels, rows);
    let adler = adler32(&filtered);
    let mut writer = BitWriter::default();

    Matcher::new(&filtered, effort).tokenize(BLOCK_TOKENS, |tokens| {
        if !tokens.is_empty() {
            write_block(&mut writer, tokens);
        }
    });

    writer.sync();

    Band {
        deflate: writer.bytes,
        adler,
        filtered_len: filtered.len(),
    }
}

/// Filtered scanlines (type byte plus row) of `rows`.
fn filter_rows(image: &Raster<'_>, channels: Channels, rows: Range<usize>) -> Vec<u8> {
    let stride = image.width * channels.count();
    if stride > BLOCK_TOKENS {
        return wide_rows(image, channels, rows);
    }

    let mut candidates = Candidates::new(stride);
    let mut filtered = Vec::with_capacity(rows.len() * (stride + 1));

    let mut above = vec![0u8; stride];
    let mut raw = vec![0u8; stride];

    if rows.start > 0 {
        raw_row(image, channels, rows.start - 1, &mut above);
    }

    for row in rows {
        raw_row(image, channels, row, &mut raw);
        candidates.filter_row(channels.count(), &raw, &above, &mut filtered);
        std::mem::swap(&mut raw, &mut above);
    }

    filtered
}

/// Unpacks image row `row` into channel bytes.
fn raw_row(image: &Raster<'_>, channels: Channels, row: usize, output: &mut [u8]) {
    let pixels = image.row(row);

    match channels {
        Channels::Rgb => {
            for (pixel, bytes) in pixels.iter().zip(output.as_chunks_mut::<3>().0.iter_mut()) {
                bytes[0] = (pixel >> 16) as u8;
                bytes[1] = (pixel >> 8) as u8;
                bytes[2] = *pixel as u8;
            }
        }
        Channels::Rgba => {
            for (pixel, bytes) in pixels.iter().zip(output.as_chunks_mut::<4>().0.iter_mut()) {
                bytes[0] = (pixel >> 16) as u8;
                bytes[1] = (pixel >> 8) as u8;
                bytes[2] = *pixel as u8;
                bytes[3] = (pixel >> 24) as u8;
            }
        }
    }
}

// Above a block, score directly from the packed source then emit the winning
// filter in a second pass. No candidate, raw or previous row allocations.
fn wide_rows(image: &Raster<'_>, channels: Channels, rows: Range<usize>) -> Vec<u8> {
    let mut out = Vec::with_capacity(rows.len() * (1 + image.width * channels.count()));
    for y in rows {
        let raw = image.row(y);
        let above = y.checked_sub(1).map(|i| image.row(i));
        let choices = || {
            let mut left = [0; 4];
            let mut corner = [0; 4];
            raw.iter().enumerate().flat_map(move |(x, pixel)| {
                let here = pixel.rotate_left(8).to_be_bytes();
                let up = above.map_or(0, |r| r[x]).rotate_left(8).to_be_bytes();
                let values = std::array::from_fn::<_, 4, _>(|i| {
                    super::filter::residuals(here[i], left[i], up[i], corner[i])
                });
                left = here;
                corner = up;
                values.into_iter().take(channels.count())
            })
        };
        let mut scores = [0u64; 5];
        for values in choices() {
            for (sum, v) in scores.iter_mut().zip(values) {
                *sum += u64::from((v as i8).unsigned_abs());
            }
        }

        let best = (0..5).min_by_key(|&i| scores[i]).unwrap();
        out.push(best as u8);
        out.extend(choices().map(|values| values[best]));
    }
    out
}

#[test]
fn wide_rows_match_all_adaptive_filters() {
    let pixels: Vec<_> = (0..390).map(|n: u32| n.wrapping_mul(123456789)).collect();
    let image = Raster {
        width: 128,
        stride: 130,
        height: 3,
        pixels: &pixels,
    };
    for channels in [Channels::Rgb, Channels::Rgba] {
        for range in [0..3, 1..3] {
            assert_eq!(
                wide_rows(&image, channels, range.clone()),
                filter_rows(&image, channels, range)
            );
        }
    }
}
