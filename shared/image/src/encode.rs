//! PNG encoder: adaptive row filters, LZ77 with dynamic Huffman blocks,
//! compressed in horizontal bands on parallel threads.
//!
//! Fully opaque images are written as 8-bit RGB, others as RGBA.

mod adler;
mod band;
mod bits;
mod blocks;
mod filter;
mod huffman;
mod lz77;
mod tables;

use crate::{Error, Image, PNG_SIGNATURE, crc::crc32, dimensions, spawn_worker};
use band::{Band, Channels, encode_band};
use lz77::Effort;

/// Fewest image rows worth a band of their own.
const MIN_BAND_ROWS: usize = 64;
const MAX_THREADS: usize = 8;

/// zlib header: deflate, 32 KiB window, fastest-compression hint.
const ZLIB_HEADER: [u8; 2] = [0x78, 0x01];

/// An empty final block (fixed Huffman, end-of-block only).
const FINAL_BLOCK: [u8; 2] = [0x03, 0x00];

const COLOR_TYPE_RGB: u8 = 2;
const COLOR_TYPE_RGBA: u8 = 6;
const BIT_DEPTH: u8 = 8;

/// Speed against size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    /// Shortest search; largest files.
    Fast,
    /// Close to the smallest size at a fraction of the time.
    #[default]
    Balanced,
    /// Longest search; smallest files.
    Best,
}

impl Level {
    fn effort(self) -> Effort {
        match self {
            Self::Fast => Effort {
                chain: 4,
                nice_length: 32,
                lazy: false,
            },
            Self::Balanced => Effort {
                chain: 16,
                nice_length: 128,
                lazy: true,
            },
            Self::Best => Effort {
                chain: 256,
                nice_length: 258,
                lazy: true,
            },
        }
    }
}

/// PNG encoder settings.
///
/// ```
/// use shared_image::{Image, Png};
///
/// let image = Image {
///     width: 2,
///     height: 1,
///     pixels: vec![0xffff0000, 0xff0000ff],
/// };
///
/// let bytes = Png::encode(&image).unwrap();
/// let decoded = shared_image::decode(&bytes).unwrap();
///
/// assert_eq!(decoded.pixels, image.pixels);
/// ```
#[derive(Clone, Copy, Debug, Default)]
pub struct Png {
    level: Level,
}

impl Png {
    /// Encodes `image` with the default level.
    pub fn encode(image: &Image) -> Result<Vec<u8>, Error> {
        Self::default().write(image)
    }

    pub fn with_level(level: Level) -> Self {
        Self { level }
    }

    /// Encodes `image` at this encoder's level.
    pub fn write(&self, image: &Image) -> Result<Vec<u8>, Error> {
        let pixel_count = dimensions(image.width, image.height)?;

        if image.pixels.len() != pixel_count {
            return Err("pixel count does not match dimensions");
        }

        let opaque = image.pixels.iter().all(|pixel| pixel >> 24 == 0xff);

        let channels = if opaque {
            Channels::Rgb
        } else {
            Channels::Rgba
        };
        let bands = encode_bands(image, channels, self.level.effort());

        Ok(assemble(image, channels, &bands))
    }
}

/// Compresses the image in bands, one thread per band beyond the first.
fn encode_bands(image: &Image, channels: Channels, effort: Effort) -> Vec<Band> {
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let count = threads
        .min(MAX_THREADS)
        .min(image.height / MIN_BAND_ROWS)
        .max(1);

    let ranges: Vec<_> = (0..count)
        .map(|index| image.height * index / count..image.height * (index + 1) / count)
        .collect();

    let mut bands: Vec<Option<Band>> = (0..count).map(|_| None).collect();

    std::thread::scope(|scope| {
        let (first, rest) = bands.split_first_mut().expect("at least one band");

        for (slot, rows) in rest.iter_mut().zip(&ranges[1..]) {
            let rows = rows.clone();

            // A band whose thread cannot start is encoded below instead.
            let _ = spawn_worker(
                scope,
                Box::new(move || *slot = Some(encode_band(image, channels, rows, effort))),
            );
        }

        *first = Some(encode_band(image, channels, ranges[0].clone(), effort));
    });

    bands
        .into_iter()
        .zip(ranges)
        .map(|(band, rows)| band.unwrap_or_else(|| encode_band(image, channels, rows, effort)))
        .collect()
}

/// The PNG file: signature, IHDR, one IDAT holding the zlib stream, IEND.
fn assemble(image: &Image, channels: Channels, bands: &[Band]) -> Vec<u8> {
    let deflate_len: usize = bands.iter().map(|band| band.deflate.len()).sum();

    let mut zlib = Vec::with_capacity(deflate_len + 8);

    zlib.extend_from_slice(&ZLIB_HEADER);

    let mut adler = 1;

    for band in bands {
        zlib.extend_from_slice(&band.deflate);
        adler = adler::combine(adler, band.adler, band.filtered_len);
    }

    zlib.extend_from_slice(&FINAL_BLOCK);
    zlib.extend_from_slice(&adler.to_be_bytes());

    let mut header = Vec::with_capacity(13);

    header.extend_from_slice(&(image.width as u32).to_be_bytes());
    header.extend_from_slice(&(image.height as u32).to_be_bytes());
    header.push(BIT_DEPTH);
    header.push(match channels {
        Channels::Rgb => COLOR_TYPE_RGB,
        Channels::Rgba => COLOR_TYPE_RGBA,
    });
    // Compression, filter method, no interlace.
    header.extend_from_slice(&[0, 0, 0]);

    let mut file = Vec::with_capacity(zlib.len() + 64);

    file.extend_from_slice(PNG_SIGNATURE);
    push_chunk(&mut file, b"IHDR", &header);
    push_chunk(&mut file, b"IDAT", &zlib);
    push_chunk(&mut file, b"IEND", &[]);

    file
}

fn push_chunk(file: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    file.extend_from_slice(&(data.len() as u32).to_be_bytes());

    let typed_start = file.len();

    file.extend_from_slice(kind);
    file.extend_from_slice(data);

    let crc = crc32(&file[typed_start..]);

    file.extend_from_slice(&crc.to_be_bytes());
}
