//! PNG decoding over a corpus generated here: every colour type and depth, Adam7, tRNS, limits.

mod png_writer;

use png::ColorType;
use png_writer::*;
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
    let mut crc = good.clone();
    crc[29] ^= 1;
    assert!(decode(&crc).is_err());
    assert!(decode(b"\x89PNG\r\n\x1a\n").is_err());
}
