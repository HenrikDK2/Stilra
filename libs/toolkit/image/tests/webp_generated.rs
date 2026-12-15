//! WebP decoding over a corpus generated here with the `image-webp` encoder.

use stilra_image::decode;

/// Gradient with a hard-edged block: straight RGBA bytes and 0xAARRGGBB pixels.
fn synthetic(width: usize, height: usize, alpha: bool) -> (Vec<u8>, Vec<u32>) {
    let mut rgba = Vec::new();
    let mut argb = Vec::new();

    for y in 0..height {
        for x in 0..width {
            let block = x > width / 4 && x < width / 2 && y > height / 4 && y < height / 2;

            let r = if block {
                255
            } else {
                (x * 255 / width.max(2)) as u8
            };
            let g = (y * 255 / height.max(2)) as u8;
            let b = ((x + y) * 3) as u8;

            let a = if alpha {
                ((x * 9 + y * 5) % 256) as u8
            } else {
                255
            };
            rgba.extend([r, g, b, a]);
            argb.push(u32::from_be_bytes([a, r, g, b]));
        }
    }

    (rgba, argb)
}

fn encode(
    rgba: &[u8],
    size: (usize, usize),
    alpha: bool,
    lossy: Option<u8>,
    exif: &[u8],
) -> Vec<u8> {
    use image_webp::{ColorType, EncoderParams, WebPEncoder};
    let channels = if alpha { 4 } else { 3 };
    let data: Vec<u8> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| p[..channels].to_vec())
        .collect();
    let mut out = Vec::new();
    let mut encoder = WebPEncoder::new(&mut out);
    let mut params = EncoderParams::default();
    params.use_lossy = lossy.is_some();
    params.lossy_quality = lossy.unwrap_or(95);
    encoder.set_params(params);

    if !exif.is_empty() {
        encoder.set_exif_metadata(exif.to_vec());
    }

    let color = if alpha {
        ColorType::Rgba8
    } else {
        ColorType::Rgb8
    };
    encoder
        .encode(&data, size.0 as u32, size.1 as u32, color)
        .unwrap();
    out
}

#[test]
fn fixtures_match_dwebp_reference() {
    let fixtures: [(&[u8], &[u8]); 5] = [
        (
            include_bytes!("images/webp-lossless.webp"),
            include_bytes!("images/webp-lossless.rgba"),
        ),
        (
            include_bytes!("images/webp-lossy.webp"),
            include_bytes!("images/webp-lossy.rgba"),
        ),
        (
            include_bytes!("images/webp-alpha.webp"),
            include_bytes!("images/webp-alpha.rgba"),
        ),
        (
            include_bytes!("images/webp-palette.webp"),
            include_bytes!("images/webp-palette.rgba"),
        ),
        (
            include_bytes!("images/webp-raw-alpha.webp"),
            include_bytes!("images/webp-raw-alpha.rgba"),
        ),
    ];

    for (index, (webp, rgba)) in fixtures.into_iter().enumerate() {
        let image = decode(webp).unwrap();
        assert_eq!(image.pixels.len() * 4, rgba.len(), "fixture {index}");

        for (&pixel, rgba) in image.pixels.iter().zip(rgba.as_chunks::<4>().0) {
            let want = u32::from_be_bytes([rgba[3], rgba[0], rgba[1], rgba[2]]);
            assert_eq!(pixel, want, "fixture {index}");
        }
    }
}

#[test]
fn lossless_is_exact_with_and_without_alpha() {
    for size in [(1, 1), (7, 5), (33, 17), (100, 75)] {
        for alpha in [false, true] {
            let (rgba, argb) = synthetic(size.0, size.1, alpha);
            let image = decode(&encode(&rgba, size, alpha, None, &[])).unwrap();
            assert_eq!((image.width, image.height), size);
            assert_eq!(image.pixels, argb, "{size:?} alpha={alpha}");
        }
    }
}

#[test]
fn lossy_stays_close_to_source() {
    for (size, alpha) in [
        ((16, 16), false),
        ((33, 17), false),
        ((100, 75), false),
        ((64, 48), true),
    ] {
        let (rgba, argb) = synthetic(size.0, size.1, alpha);
        let image = decode(&encode(&rgba, size, alpha, Some(90), &[])).unwrap();
        assert_eq!((image.width, image.height), size);
        let error: u32 = image
            .pixels
            .iter()
            .zip(&argb)
            .map(|(a, b)| {
                let (a, b) = (a.to_be_bytes(), b.to_be_bytes());
                (1..4).map(|c| u32::from(a[c].abs_diff(b[c]))).sum::<u32>()
            })
            .sum();
        let mean = f64::from(error) / (3 * argb.len()) as f64;
        assert!(mean < 30.0, "{size:?} alpha={alpha} mean error {mean}");
    }
}

#[test]
fn exif_orientation_rotates_decoded_pixels() {
    for alpha in [false, true] {
        check_orientation(alpha);
    }
}

fn check_orientation(alpha: bool) {
    let size = (6, 4);
    let (rgba, argb) = synthetic(size.0, size.1, alpha);
    let tiff = |orientation: u16| {
        let mut exif = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
        exif.extend(orientation.to_le_bytes());
        exif.extend([0, 0, 0, 0, 0, 0]);
        exif
    };

    for orientation in 1..=8u16 {
        let bytes = encode(&rgba, size, alpha, None, &tiff(orientation));
        let image = decode(&bytes).unwrap();
        let swapped = orientation >= 5;
        assert_eq!(
            (image.width, image.height),
            if swapped { (4, 6) } else { (6, 4) }
        );
        let mut want = vec![0; argb.len()];

        for (index, &pixel) in argb.iter().enumerate() {
            let (x, y) = (index % size.0, index / size.0);

            let (column, row) = match orientation {
                2 => (size.0 - 1 - x, y),
                3 => (size.0 - 1 - x, size.1 - 1 - y),
                4 => (x, size.1 - 1 - y),
                5 => (y, x),
                6 => (size.1 - 1 - y, x),
                7 => (size.1 - 1 - y, size.0 - 1 - x),
                8 => (y, size.0 - 1 - x),
                _ => (x, y),
            };

            want[row * image.width + column] = pixel;
        }

        assert_eq!(image.pixels, want, "orientation {orientation}");

        // A square search preview should preserve the rotated aspect ratio.
        let tile = stilra_image::thumbnail::Tile::decode_fit(&bytes, (6, 6), 24).unwrap();
        assert_eq!(tile.size, (image.width, image.height));
        let premultiplied = image.pixels.iter().map(|pixel| {
            let [alpha, red, green, blue] = pixel.to_be_bytes();
            let premultiply =
                |channel: u8| ((u16::from(channel) * u16::from(alpha) + 127) / 255) as u8;
            u32::from_be_bytes([
                alpha,
                premultiply(red),
                premultiply(green),
                premultiply(blue),
            ])
        });
        assert!(tile.pixels.iter().copied().eq(premultiplied));
    }
}

#[test]
fn refuses_oversized_and_damaged_files() {
    let (rgba, _) = synthetic(8, 8, false);
    let good = encode(&rgba, (8, 8), false, None, &[]);
    assert!(decode(&good).is_ok());
    // Canvas of 16384 x 16384 (more than 64 Mi pixels): rewrite the VP8L size field.
    let mut huge = good.clone();
    let at = huge.windows(4).position(|w| w == b"VP8L").unwrap() + 9;
    huge[at..at + 4].copy_from_slice(&[0xff, 0xff, 0xff, 0x0f]);
    assert!(decode(&huge).is_err());
    assert!(decode(&good[..good.len() / 2]).is_err());
    assert!(decode(b"RIFF\0\0\0\0WEBP").is_err());
}
