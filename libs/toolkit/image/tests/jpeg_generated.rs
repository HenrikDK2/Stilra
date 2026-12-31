//! JPEG decoding over a corpus generated here with a minimal baseline encoder.

use crate::jpeg_encoder::{encode, smooth};
use stilra_image::{JpegScale, decode, decode_jpeg, thumbnail::Tile};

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
    // Exact box averages hold on Half (full decode + reduce); Quarter/Eighth use the scaled IDCT
    // whose pixel tolerance is covered in `scaled/tests.rs`.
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

            if scale == JpegScale::Half {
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

/// Offset of the first `marker` segment.
fn segment_at(file: &[u8], marker: u8) -> usize {
    file.windows(2).position(|w| w == [0xff, marker]).unwrap()
}

#[test]
fn stray_bytes_before_a_marker_are_skipped() {
    let size = (67, 45);
    let clean = encode(
        &smooth(size.0, size.1),
        size,
        false,
        (2, 2),
        Some(&tiff_orientation(6)),
    );

    for marker in [0xe1, 0xdb, 0xc0, 0xda] {
        for stray in [&[0][..], &[7, 0, 9, 1, 2, 3], &[1, 0xff, 0, 2], &[0xff; 5]] {
            let mut file = clean.clone();
            let at = segment_at(&file, marker);
            file.splice(at..at, stray.iter().copied());

            for scale in [JpegScale::Full, JpegScale::Half, JpegScale::Eighth] {
                let image = decode_jpeg(&file, scale, 1).unwrap();
                let expected = decode_jpeg(&clean, scale, 1).unwrap();
                assert_eq!(image.width, expected.width);
                assert!(
                    image.pixels == expected.pixels,
                    "{marker:x} {stray:?} {scale:?}"
                );
            }
        }
    }
}

#[test]
fn a_damaged_header_reports_what_is_wrong() {
    let size = (16, 16);
    let file = encode(&smooth(16, 16), size, false, (1, 1), None);
    let at = segment_at(&file, 0xc0);
    assert_eq!(decode(&file[..at + 3]).err(), Some("truncated JPEG"));
    assert_eq!(
        decode(b"\xff\xd8\xff\xd9").err(),
        Some("missing JPEG frame")
    );
    assert_eq!(decode(b"\xff\xd8nothing").err(), Some("truncated JPEG"));
}

/// Light everywhere, so that a dark edge can only come from bars.
fn light(size: (usize, usize)) -> Vec<[u8; 3]> {
    let mut pixels = smooth(size.0, size.1);
    pixels
        .iter_mut()
        .flatten()
        .for_each(|value| *value = *value / 2 + 100);
    pixels
}

/// TIFF data with an orientation and an embedded preview.
fn tiff_preview(orientation: u16, preview: &[u8]) -> Vec<u8> {
    let mut exif = b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01".to_vec();
    exif.extend(orientation.to_be_bytes());
    exif.extend([0, 0]);
    // The second directory follows: two entries, no further directory, then the preview.
    exif.extend(26u32.to_be_bytes());
    exif.extend(b"\0\x02\x02\x01\0\x04\0\0\0\x01");
    exif.extend(56u32.to_be_bytes());
    exif.extend(b"\x02\x02\0\x04\0\0\0\x01");
    exif.extend((preview.len() as u32).to_be_bytes());
    exif.extend([0; 4]);
    assert_eq!(exif.len(), 56);
    exif.extend(preview);
    exif
}

#[test]
fn bars_of_an_embedded_preview_stay_out_of_the_thumbnail() {
    let (size, small) = ((240, 160), (160, 120));
    let whole = light(size);
    let mut barred = vec![[0; 3]; small.0 * small.1];

    // The camera scales the picture to 160 x 107 and centers it.
    for (index, pixel) in barred[6 * small.0..][..107 * small.0]
        .iter_mut()
        .enumerate()
    {
        let (x, y) = (index % small.0, index / small.0);
        *pixel = whole[y * size.1 / 107 * size.0 + x * size.0 / small.0];
    }

    let preview = encode(&barred, small, false, (2, 1), None);

    for (orientation, tile) in [(1, (96, 72)), (6, (72, 96))] {
        let file = |exif: &[u8]| encode(&whole, size, false, (1, 1), Some(exif));
        let cropped = file(&tiff_preview(orientation, &preview));
        let tile = |bytes: &[u8]| Tile::decode(bytes, tile, 1 << 20).unwrap().pixels;
        let expected = tile(&file(&tiff_orientation(orientation)));

        for (index, (got, want)) in tile(&cropped).iter().zip(&expected).enumerate() {
            let apart = got
                .to_be_bytes()
                .into_iter()
                .zip(want.to_be_bytes())
                .map(|(got, want)| got.abs_diff(want))
                .max();
            assert!(apart < Some(48), "{orientation} {index}: {got:x} {want:x}");
        }
    }

    let fitted = Tile::decode_fit(
        &encode(
            &whole,
            size,
            false,
            (1, 1),
            Some(&tiff_preview(1, &preview)),
        ),
        (90, 90),
        1 << 20,
    )
    .unwrap();
    assert_eq!(fitted.size, (90, 60));
    assert!(fitted.pixels.iter().all(|pixel| pixel & 0xff00 > 0x5000));
}

#[test]
fn a_preview_of_another_shape_without_bars_is_used_whole() {
    let (size, small) = ((240, 160), (160, 120));
    let preview = encode(&light(small), small, false, (1, 1), None);
    let exif = tiff_preview(1, &preview);
    let file = encode(&light(size), size, false, (1, 1), Some(&exif));
    let tile = |bytes: &[u8]| Tile::decode(bytes, (96, 72), 1 << 20).unwrap().pixels;
    assert!(tile(&file) == tile(&preview));
}

#[path = "jpeg_generated/invalid.rs"]
mod invalid;
