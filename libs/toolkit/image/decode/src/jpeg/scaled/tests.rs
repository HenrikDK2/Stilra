//! The scaled path alone, without the full-decode fallback of `decode_oriented`.

#[path = "../../../../tests/jpeg_encoder/mod.rs"]
#[expect(dead_code, reason = "the encoder serves the integration tests too")]
mod jpeg_encoder;

use super::super::JpegScale;
use jpeg_encoder::{encode_restart, smooth};

const SIZES: [(usize, usize); 7] = [
    (1, 1),
    (7, 5),
    (8, 8),
    (16, 16),
    (33, 17),
    (100, 75),
    (257, 129),
];

/// Rounded mean of the source pixels under reduced pixel `(x, y)`, clipped at the edges.
fn box_average(
    pixels: &[u32],
    size: (usize, usize),
    divisor: usize,
    (x, y): (usize, usize),
) -> [u8; 4] {
    let mut sums = [0u32; 4];
    let mut count = 0;

    for row in y * divisor..((y + 1) * divisor).min(size.1) {
        for column in x * divisor..((x + 1) * divisor).min(size.0) {
            let bytes = pixels[row * size.0 + column].to_be_bytes();
            sums.iter_mut()
                .zip(bytes)
                .for_each(|(sum, b)| *sum += u32::from(b));
            count += 1;
        }
    }

    sums.map(|sum| ((sum + count / 2) / count) as u8)
}

/// Scaled IDCT against the box average of the full decode: mean and largest channel error.
fn scaled_error(file: &[u8], size: (usize, usize), scale: JpegScale, divisor: usize) -> (f64, u8) {
    let full = crate::jpeg::decode(file).unwrap();
    let image = super::decode(file, scale).unwrap();
    let (cols, rows) = (size.0.div_ceil(divisor), size.1.div_ceil(divisor));
    assert_eq!(
        (image.width, image.height),
        (cols, rows),
        "{size:?} {scale:?}"
    );
    let (mut total, mut largest) = (0u64, 0u8);

    for (index, &pixel) in image.pixels.iter().enumerate() {
        let want = box_average(&full.pixels, size, divisor, (index % cols, index / cols));
        for (a, b) in pixel.to_be_bytes().into_iter().zip(want) {
            total += u64::from(a.abs_diff(b));
            largest = largest.max(a.abs_diff(b));
        }
    }

    (total as f64 / (3 * cols * rows) as f64, largest)
}

/// Tolerance of the scaled IDCT (switch `jpeg-dct-scale`): the reduced transform keeps only
/// low frequencies, so on images of 64 px or more per side it differs from the box average of
/// the full decode by a mean under 3 levels per channel and at most 24 on any channel. Smaller
/// images here carry a full 255-level ramp over a few pixels plus block edge padding, which
/// the box average clips and the transform does not; they only bound gross errors.
#[test]
fn stays_close_to_box_averages() {
    for size in SIZES {
        let rgb = smooth(size.0, size.1);

        for (gray, sampling, restart) in [
            (false, (1, 1), 0),
            (false, (2, 1), 3),
            (false, (1, 2), 0),
            (false, (2, 2), 1),
            (false, (2, 2), 7),
            (true, (1, 1), 2),
        ] {
            let file = encode_restart(&rgb, size, gray, sampling, None, restart);

            for (scale, divisor) in [
                (JpegScale::Half, 2),
                (JpegScale::Quarter, 4),
                (JpegScale::Eighth, 8),
            ] {
                let (mean, largest) = scaled_error(&file, size, scale, divisor);
                let case = format!("{size:?} gray={gray} {sampling:?} rst={restart} {scale:?}");
                let (mean_limit, largest_limit) = if size.0.min(size.1) >= 64 {
                    (3.0, 24)
                } else {
                    (28.0, 48)
                };

                assert!(
                    mean < mean_limit && largest <= largest_limit,
                    "{case}: mean {mean} max {largest}"
                );
            }
        }
    }
}

#[test]
fn refuses_truncated_files_like_the_full_path() {
    let size = (64, 48);
    let file = encode_restart(&smooth(size.0, size.1), size, false, (2, 2), None, 2);
    let scaled = |bytes: &[u8]| super::decode(bytes, JpegScale::Eighth);

    assert!(scaled(&file).is_ok());
    assert!(scaled(&file[..file.len() / 2]).is_err(), "truncated");

    // A lost tail is tolerated like on the full path, a truncated file is not.
    for cut in [file.len() - 2, file.len() - 3] {
        assert!(crate::jpeg::decode(&file[..cut]).is_ok());
        assert!(
            scaled(&file[..cut]).is_ok(),
            "cut to {cut} of {}",
            file.len()
        );
    }
}

#[test]
fn leaves_progressive_and_adobe_files_to_the_full_path() {
    let progressive = include_bytes!("../../../../tests/images/2x2-progressive.jpg");
    assert!(super::decode(progressive, JpegScale::Eighth).is_err());
    let baseline = include_bytes!("../../../../tests/images/2x2-baseline.jpg");
    assert!(super::decode(baseline, JpegScale::Eighth).is_ok());
    let size = (16, 16);
    let mut adobe = encode_restart(&smooth(size.0, size.1), size, false, (1, 1), None, 0);
    adobe.splice(
        2..2,
        [
            0xff, 0xee, 0, 14, b'A', b'd', b'o', b'b', b'e', 0, 100, 0, 0, 0, 0, 0,
        ],
    );
    assert!(super::decode(&adobe, JpegScale::Eighth).is_err());
    assert!(crate::jpeg::decode(&adobe).is_ok());
}

#[test]
fn scaled_scan_requires_a_complete_nonzero_quantizer() {
    let rgb = smooth(33, 17);
    let valid = encode_restart(&rgb, (33, 17), false, (2, 2), None, 0);
    let table = valid.windows(2).position(|w| w == [255, 219]).unwrap();
    for offset in [4, 5] {
        let mut bytes = valid.clone();
        bytes[table + offset] = if offset == 4 { 3 } else { 0 };
        assert_eq!(
            super::decode(&bytes, JpegScale::Eighth).err(),
            Some("missing or invalid JPEG quantization table")
        );
    }
}
