//! PNG decoding over a corpus generated here: every colour type and depth, Adam7, tRNS, limits.

use crate::png_writer::*;
use png::ColorType;
use stilra_image::decode;

const SIZES: [(usize, usize); 5] = [(1, 1), (7, 5), (16, 16), (33, 17), (100, 3)];

fn formats() -> Vec<(ColorType, usize)> {
    let mut all = vec![];

    for depth in [1, 2, 4, 8, 16] {
        all.push((ColorType::Grayscale, depth));
    }

    for depth in [1, 2, 4, 8] {
        all.push((ColorType::Indexed, depth));
    }

    for depth in [8, 16] {
        all.extend(
            [ColorType::GrayscaleAlpha, ColorType::Rgb, ColorType::Rgba].map(|c| (c, depth)),
        );
    }

    all
}

#[test]
fn every_format_decodes_to_the_spec_pixels() {
    for (color, depth) in formats() {
        for size in SIZES {
            for interlaced in [false, true] {
                for with_trns in [false, true] {
                    let source = Source::new(color, depth, size, with_trns);
                    let image = decode(&source.encode(interlaced)).unwrap();
                    assert_eq!((image.width, image.height), size);
                    let tag = format!(
                        "{color:?}/{depth} {size:?} interlaced={interlaced} trns={with_trns}"
                    );
                    assert_eq!(image.pixels, source.expected(), "{tag}");
                }
            }
        }
    }
}

#[test]
fn refuses_oversized_hostile_and_damaged_files() {
    let source = Source::new(ColorType::Rgb, 8, (16, 16), false);
    let good = source.encode(false);
    assert!(decode(&good).is_ok());

    // 8193 x 8192 is over the 64 Mi pixel limit; refused before any pixel allocation.
    let mut huge = Vec::new();
    let mut header = Source::new(ColorType::Grayscale, 8, (1, 1), false);
    header.size = (8193, 8192);
    header.header(&mut huge, false);
    chunk(&mut huge, b"IDAT", &stored(&[0; 64]));
    chunk(&mut huge, b"IEND", &[]);
    assert!(decode(&huge).is_err());

    let mut bomb = Vec::new();
    header.size = (8000, 8000);
    header.header(&mut bomb, false);
    chunk(&mut bomb, b"IDAT", &stored(&[0; 10]));
    chunk(&mut bomb, b"IEND", &[]);
    assert!(decode(&bomb).is_err());

    assert!(decode(&good[..good.len() / 2]).is_err());
    assert!(decode(&good[..20]).is_err());
    let mut crc = good;
    crc[29] ^= 1;
    assert!(decode(&crc).is_err());
    assert!(decode(b"\x89PNG\r\n\x1a\n").is_err());
}

type DecodedTile = ((usize, usize), usize, Box<[u32]>);

fn thumbnail(
    bytes: &[u8],
    fit: bool,
    on: bool,
    size: (usize, usize),
) -> Result<DecodedTile, &'static str> {
    use stilra_image::thumbnail::Tile;
    stilra_sys::opt::with_opt("image-png-rows", on, || {
        let tile = if fit {
            Tile::decode_fit(bytes, size, 100_000)
        } else {
            Tile::decode(bytes, size, 100_000)
        }?;
        Ok((tile.size, tile.source_pixels(), tile.pixels))
    })
}

#[test]
fn row_reduction_matches_full_decode_across_formats_and_adam7() {
    for (color, depth) in formats() {
        for interlaced in [false, true] {
            for transparent in [false, true] {
                let bytes = Source::new(color, depth, (33, 17), transparent).encode(interlaced);
                for fit in [false, true] {
                    for size in [(7, 5), (3, 9), (41, 18)] {
                        let expected = thumbnail(&bytes, fit, false, size).unwrap();
                        assert_eq!(thumbnail(&bytes, fit, true, size).unwrap(), expected);
                    }
                }
            }
        }
    }
}

#[test]
fn cropped_away_rows_are_consumed_and_checked() {
    let bytes = Source::new(ColorType::Rgba, 8, (17, 113), false).encode(false);
    for end in [bytes.len() / 2, bytes.len() * 9 / 10] {
        let expected = thumbnail(&bytes[..end], false, false, (11, 3));
        assert!(expected.is_err());
        assert_eq!(thumbnail(&bytes[..end], false, true, (11, 3)), expected);
    }
}

#[test]
fn row_reduction_obeys_source_limits_and_cancellation() {
    use stilra_image::thumbnail::Tile;
    let bytes = Source::new(ColorType::Rgba, 8, (39, 101), false).encode(false);
    assert!(Tile::decode(&bytes, (9, 9), 39 * 101 - 1).is_err());
    let calls = std::cell::Cell::new(0);
    stilra_sys::opt::with_opt("image-png-rows", true, || {
        assert!(
            Tile::decode_until(&bytes, (9, 9), 39 * 101, &|| {
                calls.set(calls.get() + 1);
                calls.get() >= 3
            })
            .is_err()
        );
    });
    assert_eq!(calls.get(), 3);
}

#[test]
fn indexed_palette_fits_the_sample_depth() {
    for depth in [1, 2, 4, 8] {
        for adam in [false, true] {
            let bytes = Source::new(ColorType::Indexed, depth, (9, 3), true).encode(adam);
            let pos = bytes.windows(4).position(|w| w == b"PLTE").unwrap();
            let length = u32::from_be_bytes(bytes[pos - 4..pos].try_into().unwrap());
            assert_eq!(length, 3 * (1u32 << depth).min(16));
        }
    }
}
