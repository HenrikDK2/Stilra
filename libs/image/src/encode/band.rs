//! One horizontal band of the image: filtered, summed and compressed on its
//! own so bands can run on separate threads.

use super::{
    adler::adler32,
    bits::BitWriter,
    blocks::write_block,
    filter::Candidates,
    lz77::{Effort, Matcher},
};

use crate::Image;

use std::ops::Range;

/// Tokens per deflate block.
const BLOCK_TOKENS: usize = 1 << 16;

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
    image: &Image,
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
fn filter_rows(image: &Image, channels: Channels, rows: Range<usize>) -> Vec<u8> {
    let stride = image.width * channels.count();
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
fn raw_row(image: &Image, channels: Channels, row: usize, output: &mut [u8]) {
    let pixels = &image.pixels[row * image.width..(row + 1) * image.width];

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
