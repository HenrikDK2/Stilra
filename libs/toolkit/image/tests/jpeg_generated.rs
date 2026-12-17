//! JPEG decoding over a corpus generated here with a minimal baseline encoder.

mod jpeg_encoder;

use jpeg_encoder::{encode, smooth};
use stilra_image::{JpegScale, decode, decode_jpeg};

/// Rounded mean of the source pixels under reduced pixel `(x, y)`, clipped at the edges.
fn box_average(pixels: &[u32], size: (usize, usize), divisor: usize, at: (usize, usize)) -> u32 {
    let (x, y) = at;
    let covered: Vec<[u8; 4]> = (y * divisor..((y + 1) * divisor).min(size.1))
        .flat_map(|row| {
            (x * divisor..((x + 1) * divisor).min(size.0))
                .map(move |column| pixels[row * size.0 + column].to_be_bytes())
        })
        .collect();
    let count = covered.len() as u32;
    let mean = |channel: usize| {
        let sum: u32 = covered.iter().map(|p| u32::from(p[channel])).sum();
        ((sum + count / 2) / count) as u8
    };

    u32::from_be_bytes([255, mean(1), mean(2), mean(3)])
}

fn mean_error(image: &stilra_image::Image, rgb: &[[u8; 3]], gray: bool) -> f64 {
    let mut total = 0u64;

    for (&p, src) in image.pixels.iter().zip(rgb) {
        let [_, r, g, b] = p.to_be_bytes();
        let luma =
            (0.299 * f64::from(src[0]) + 0.587 * f64::from(src[1]) + 0.114 * f64::from(src[2]))
                .round() as u8;
        let want = if gray { [luma; 3] } else { *src };
        total += [r, g, b]
            .iter()
            .zip(want)
            .map(|(a, b)| u64::from(a.abs_diff(b)))
            .sum::<u64>();
    }

    total as f64 / (3 * rgb.len()) as f64
}

const SIZES: [(usize, usize); 7] = [
    (1, 1),
    (7, 5),
    (8, 8),
    (16, 16),
    (33, 17),
    (100, 75),
    (257, 129),
];

#[test]
fn baseline_variants_decode_close_to_the_source() {
    for size in SIZES {
        let rgb = smooth(size.0, size.1);

        for (gray, sampling) in [
            (false, (1, 1)),
            (false, (2, 1)),
            (false, (1, 2)),
            (false, (2, 2)),
            (true, (1, 1)),
        ] {
            let image = decode(&encode(&rgb, size, gray, sampling, None)).unwrap();
            assert_eq!((image.width, image.height), size);
            let error = mean_error(&image, &rgb, gray);
            assert!(
                error < if size.0 < 16 { 8.0 } else { 4.0 },
                "{size:?} gray={gray} {sampling:?}: mean error {error}"
            );
        }
    }
}

fn tiff_orientation(orientation: u16) -> Vec<u8> {
    let mut exif = b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01".to_vec();
    exif.extend(orientation.to_be_bytes());
    exif.extend([0, 0, 0, 0, 0, 0]);

    exif
}

#[test]
fn exif_orientation_rotates_decoded_pixels() {
    for scale in [
        JpegScale::Full,
        JpegScale::Half,
        JpegScale::Quarter,
        JpegScale::Eighth,
    ] {
        check_orientation(scale);
    }
}

fn check_orientation(scale: JpegScale) {
    // Partial edge blocks and more than one transpose strip.
    let size = (67, 45);
    let rgb = smooth(size.0, size.1);
    let file = encode(&rgb, size, false, (1, 1), None);
    let upright = decode_jpeg(&file, scale, 1).unwrap();
    let (w, h) = (upright.width, upright.height);

    for orientation in 1..=8u16 {
        let file = encode(
            &rgb,
            size,
            false,
            (1, 1),
            Some(&tiff_orientation(orientation)),
        );
        let image = decode_jpeg(&file, scale, 1).unwrap();
        assert_eq!(
            (image.width, image.height),
            if orientation >= 5 { (h, w) } else { (w, h) }
        );

        for (index, &pixel) in upright.pixels.iter().enumerate() {
            let (x, y) = (index % w, index / w);

            let (column, row) = match orientation {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (h - 1 - y, x),
                7 => (h - 1 - y, w - 1 - x),
                8 => (y, w - 1 - x),
                _ => (x, y),
            };

            assert_eq!(
                image.pixels[row * image.width + column],
                pixel,
                "orientation {orientation}"
            );
        }
    }
}

#[test]
fn reduced_decode_rounds_sizes_up_and_averages_blocks() {
    // Exact box averages hold on the full-decode path; the scaled IDCT has its own test.
    stilra_sys::opt::with_opt("jpeg-dct-scale", false, box_averages);
}

fn box_averages() {
    for size in SIZES {
        let file = encode(&smooth(size.0, size.1), size, false, (2, 2), None);
        let full = decode(&file).unwrap();

        for (scale, divisor) in [
            (JpegScale::Half, 2),
            (JpegScale::Quarter, 4),
            (JpegScale::Eighth, 8),
        ] {
            let image = decode_jpeg(&file, scale, 1).unwrap();
            let (cols, rows) = (size.0.div_ceil(divisor), size.1.div_ceil(divisor));
            assert_eq!(
                (image.width, image.height),
                (cols, rows),
                "{size:?} {scale:?}"
            );

            for y in 0..rows {
                for x in 0..cols {
                    let want = box_average(&full.pixels, size, divisor, (x, y));
                    assert_eq!(
                        image.pixels[y * cols + x],
                        want,
                        "{size:?} {scale:?} ({x},{y})"
                    );
                }
            }
        }
    }
}

#[test]
fn refuses_unsupported_oversized_and_damaged_files() {
    let size = (40, 30);
    let file = encode(&smooth(size.0, size.1), size, false, (2, 2), None);
    assert!(decode(&file).is_ok());
    let at = file.windows(2).position(|w| w == [0xff, 0xc0]).unwrap();

    let patch = |offset: usize, bytes: &[u8]| {
        let mut copy = file.clone();
        copy[at + offset..at + offset + bytes.len()].copy_from_slice(bytes);
        copy
    };

    assert!(decode(&patch(4, &[12])).is_err(), "12-bit precision");
    assert!(decode(&patch(9, &[4])).is_err(), "four components (CMYK)");
    assert!(
        decode(&patch(5, &[0xff, 0xff, 0xff, 0xff])).is_err(),
        "65535 x 65535"
    );
    assert!(
        decode(&patch(5, &[0x20, 0x00, 0x20, 0x00])).is_err(),
        "8192 x 8192 data missing"
    );
    assert!(decode(&patch(5, &[0, 0, 0, 0])).is_err(), "zero size");
    assert!(decode(&file[..file.len() / 2]).is_err());
    assert!(decode(&file[..at]).is_err());
    assert!(decode(&[0xff, 0xd8]).is_err());
}
