//! Damaged image files fail cleanly: no panic, hang or huge allocation.

mod tiff_fixture;

use stilra_image::{Image, Png, decode};
use stilra_test::{AllocationCap, AllocationProbe, robustness_capped};
use tiff_fixture::{Compression, Spec, build, samples};

#[path = "support/legacy.rs"]
mod legacy;

/// Header dimensions legitimately size the output: up to 64 Mpixel x 4 bytes
/// (`MAX_PIXELS`) or 2 Mi JPEG coefficient blocks x 128 bytes, so the cap is the
/// decoder's documented ceiling rather than a multiple of the file size.
const IMAGE_CAP: AllocationCap = AllocationCap {
    per_byte: 0,
    floor: 320 << 20,
};

#[global_allocator]
static ALLOCATOR: AllocationProbe = AllocationProbe;

const BASELINE_JPEG: &[u8] = include_bytes!("images/2x2-baseline.jpg");
const PROGRESSIVE_JPEG: &[u8] = include_bytes!("images/2x2-progressive.jpg");

#[test]
fn pnm_rejects_bad_dimensions_sample_limits_and_truncated_pixels() {
    for bytes in [
        b"".as_slice(),
        b"P6\n0 1\n255\n",
        b"P6\n4294967295 4294967295\n255\n",
        b"P6\n4294967296 1\n255\n",
        b"P6\n1 1\n0\n\0\0\0",
        b"P6\n1 1\n255\n\0\0",
    ] {
        assert!(decode(bytes).is_err(), "{bytes:?}");
    }
}

fn png_sample() -> Vec<u8> {
    let image = Image {
        width: 5,
        height: 3,
        pixels: (0..15)
            .map(|index| 0xff00_0000 | (index * 0x0001_0203))
            .collect(),
    };

    Png::encode(&image).unwrap()
}

/// One TIFF per compression, one of them tiled with the predictor.
fn tiff_samples() -> Vec<Vec<u8>> {
    let pixels = samples(3);
    let mut files = Vec::new();

    for compression in [
        Compression::None,
        Compression::PackBits,
        Compression::Lzw,
        Compression::Deflate,
    ] {
        let spec = Spec {
            compression,
            ..Spec::default()
        };

        files.push(build(&spec, &pixels));
    }

    let tiled = Spec {
        compression: Compression::Lzw,
        predictor: true,
        tile: Some((2, 2)),
        ..Spec::default()
    };

    files.push(build(&tiled, &pixels));

    files
}

#[test]
fn tiny_progressive_jpeg_cannot_reserve_coefficient_storage() {
    // SOI, progressive SOF2 for an 8000 x 8000 gray image, EOI: ~25 bytes, 128 MB of blocks.
    let file = b"\xff\xd8\xff\xc2\x00\x0b\x08\x1f\x40\x1f\x40\x01\x01\x11\x00\xff\xd9";

    assert_eq!(decode(file).err(), Some("JPEG coefficient storage limit"));
}

#[test]
fn small_progressive_jpeg_cannot_reserve_hundreds_of_megabytes() {
    // 8000 x 8000 gray progressive frame followed by 32 KiB of filler: 128 MB of blocks.
    let mut file = b"\xff\xd8\xff\xc2\x00\x0b\x08\x1f\x40\x1f\x40\x01\x01\x11\x00".to_vec();
    file.extend(vec![0; 32 * 1024]);
    file.extend(b"\xff\xd9");

    assert_eq!(decode(&file).err(), Some("JPEG coefficient storage limit"));
}

#[test]
fn decoders_survive_damaged_files() {
    let png = png_sample();
    let tiffs = tiff_samples();
    let mut samples: Vec<&[u8]> = vec![
        &png,
        BASELINE_JPEG,
        PROGRESSIVE_JPEG,
        b"P6\n2 2\n255\n\x01\x02\x03\x04\x05\x06\x07\x08\x09\x0a\x0b\x0c",
        b"P3\n2 1\n255\n1 2 3 4 5 6\n",
    ];
    samples.extend(tiffs.iter().map(Vec::as_slice));

    for bytes in &samples {
        assert!(decode(bytes).is_ok());
    }

    robustness_capped("image", &samples, IMAGE_CAP, |bytes| {
        let _ = decode(bytes);
    });
}

#[test]
fn legacy_decoders_survive_damaged_files() {
    let png = png_sample();
    let png_icon = legacy::ico(&[((5, 3), &png)]);
    let rle4 = legacy::rle4();
    let rle8 = legacy::rle8();
    let bitfields = legacy::bitfields();
    let masked = legacy::masked_icon();
    let samples = [legacy::GIF, &rle4, &rle8, &bitfields, &masked, &png_icon];

    // Check seed validity as well as mutations.
    for bytes in samples {
        assert!(decode(bytes).is_ok());
    }

    assert_eq!(
        decode(&bitfields).unwrap().pixels,
        [legacy::RED, legacy::GREEN, legacy::BLUE]
    );
    robustness_capped("gif-bmp-ico", &samples, IMAGE_CAP, |bytes| {
        let _ = decode(bytes);
        let _ = stilra_image::thumbnail::Tile::decode(bytes, (4, 4), 1024);
    });
}

#[test]
fn webp_survives_damaged_files() {
    let samples: [&[u8]; 6] = [
        include_bytes!("images/webp-green.webp"),
        include_bytes!("images/webp-palette.webp"),
        include_bytes!("images/webp-lossless.webp"),
        include_bytes!("images/webp-lossy.webp"),
        include_bytes!("images/webp-alpha.webp"),
        include_bytes!("images/webp-raw-alpha.webp"),
    ];

    robustness_capped("webp", &samples, IMAGE_CAP, |bytes| {
        let _ = decode(bytes);
    });
}

#[test]
fn jpeg_fixture_names_describe_sampling() {
    for bytes in [BASELINE_JPEG, PROGRESSIVE_JPEG] {
        let full = decode(bytes).unwrap();
        assert_eq!((full.width, full.height), (33, 17));
        let reduced = stilra_image::decode_jpeg(bytes, stilra_image::JpegScale::Eighth, 1).unwrap();
        assert_eq!((reduced.width, reduced.height), (5, 3));
    }
}
