//! Baseline TIFF files generated in the test decode to the expected pixels.

mod tiff_fixture;

use stilra_image::decode;
use tiff_fixture::{Compression, Spec, build, samples};

fn argb(alpha: u8, red: u8, green: u8, blue: u8) -> u32 {
    u32::from_be_bytes([alpha, red, green, blue])
}

fn rgb_expected(raw: &[u8]) -> Vec<u32> {
    raw.as_chunks::<3>()
        .0
        .iter()
        .map(|[red, green, blue]| argb(255, *red, *green, *blue))
        .collect()
}

#[test]
fn rgb_decodes_under_every_compression_layout_and_byte_order() {
    let raw = samples(3);
    let expected = rgb_expected(&raw);

    for compression in [
        Compression::None,
        Compression::PackBits,
        Compression::Lzw,
        Compression::Deflate,
    ] {
        for predictor in [false, true] {
            for (strip_rows, tile) in [
                (3, None),
                (2, None),
                (1, None),
                (3, Some((2, 2))),
                (3, Some((8, 4))),
            ] {
                for big_endian in [false, true] {
                    let spec = Spec {
                        big_endian,
                        compression,
                        predictor,
                        strip_rows,
                        tile,
                        ..Spec::default()
                    };

                    let image = decode(&build(&spec, &raw)).unwrap();

                    assert_eq!((image.width, image.height), (5, 3));
                    assert_eq!(
                        image.pixels, expected,
                        "rows {strip_rows} tile {tile:?} predictor {predictor} big {big_endian} {}",
                        compression as u8
                    );
                }
            }
        }
    }
}

#[test]
fn rgba_straight_and_associated_alpha() {
    let raw = samples(4);

    let straight = Spec {
        samples: 4,
        extra: Some(2),
        ..Spec::default()
    };

    let expected: Vec<u32> = raw
        .as_chunks::<4>()
        .0
        .iter()
        .map(|[red, green, blue, alpha]| argb(*alpha, *red, *green, *blue))
        .collect();
    assert_eq!(decode(&build(&straight, &raw)).unwrap().pixels, expected);

    let associated = Spec {
        samples: 4,
        extra: Some(1),
        ..Spec::default()
    };

    let premultiplied: Vec<u8> = [200, 100, 50, 200, 0, 0, 0, 0].repeat(8)[..60].to_vec();
    let image = decode(&build(&associated, &premultiplied)).unwrap();

    assert_eq!(image.pixels[0], argb(200, 255, 127, 63));
    assert_eq!(image.pixels[1], argb(0, 0, 0, 0));
}

#[test]
fn gray_and_palette() {
    let raw = samples(1);
    let gray = Spec {
        photometric: 1,
        samples: 1,
        ..Spec::default()
    };

    let image = decode(&build(&gray, &raw)).unwrap();
    assert_eq!(image.pixels[1], argb(255, raw[1], raw[1], raw[1]));

    let inverted = Spec {
        photometric: 0,
        samples: 1,
        compression: Compression::Lzw,
        ..Spec::default()
    };

    let image = decode(&build(&inverted, &raw)).unwrap();
    assert_eq!(
        image.pixels[1],
        argb(255, 255 - raw[1], 255 - raw[1], 255 - raw[1])
    );

    let palette = Spec {
        photometric: 3,
        samples: 1,
        palette: true,
        ..Spec::default()
    };

    let index = usize::from(raw[2]);
    let expected = |plane: usize| ((index * 3 + plane * 50) & 0xff) as u8;
    let image = decode(&build(&palette, &raw)).unwrap();
    assert_eq!(
        image.pixels[2],
        argb(255, expected(0), expected(1), expected(2))
    );

    let alpha = Spec {
        photometric: 1,
        samples: 2,
        extra: Some(2),
        ..Spec::default()
    };

    let image = decode(&build(&alpha, &samples(2))).unwrap();
    assert_eq!(
        image.pixels[0],
        argb(samples(2)[1], samples(2)[0], samples(2)[0], samples(2)[0])
    );
}

#[test]
fn unsupported_and_truncated_files_fail() {
    let raw = samples(3);
    let file = build(&Spec::default(), &raw);

    assert!(decode(&file[..file.len() - 20]).is_err());
    assert!(decode(&file[..30]).is_err());

    let planar_float = build(
        &Spec {
            photometric: 5,
            ..Spec::default()
        },
        &raw,
    );
    assert!(decode(&planar_float).is_err());
}

/// Overwrites the inline value of little-endian `tag` in the first directory.
fn patch_tag(file: &mut [u8], tag: u16, value: u32) {
    let ifd = u32::from_le_bytes(file[4..8].try_into().unwrap()) as usize;
    let count = u16::from_le_bytes(file[ifd..ifd + 2].try_into().unwrap()) as usize;

    for index in 0..count {
        let entry = ifd + 2 + index * 12;

        if u16::from_le_bytes(file[entry..entry + 2].try_into().unwrap()) == tag {
            let long = u16::from_le_bytes(file[entry + 2..entry + 4].try_into().unwrap()) == 4;
            let bytes = value.to_le_bytes();
            file[entry + 8..entry + if long { 12 } else { 10 }]
                .copy_from_slice(&bytes[..if long { 4 } else { 2 }]);

            return;
        }
    }

    panic!("tag {tag} missing");
}

#[test]
fn unit_larger_than_its_data_allows_is_rejected_before_allocation() {
    let spec = Spec {
        compression: Compression::Deflate,
        strip_rows: 1,
        size: (2048, 1),
        ..Spec::default()
    };

    let mut file = build(&spec, &vec![0; 2048 * 3]);
    assert!(decode(&file).is_ok());

    // Claim a 16384-row strip (96 MiB raw) backed by the same few hundred bytes.
    patch_tag(&mut file, 257, 16384);
    patch_tag(&mut file, 278, 16384);

    assert_eq!(
        decode(&file).err(),
        Some("TIFF unit larger than its data allows")
    );
}

#[test]
fn tiled_grid_larger_than_pixel_limit_is_rejected() {
    let spec = Spec {
        compression: Compression::Deflate,
        tile: Some((1, 1)),
        size: (1000, 1),
        ..Spec::default()
    };

    let mut file = build(&spec, &vec![0; 1000 * 3]);
    assert!(decode(&file).is_ok());

    // Claim 1000 tiles of height 100_000 (100M tile pixels for a 1000x1 image).
    patch_tag(&mut file, 323, 100_000);
    assert!(decode(&file).is_err());
}

/// `cargo test --release -p stilra-image --test tiff -- --ignored --nocapture`
#[test]
#[ignore = "benchmark: run in release mode"]
fn decode_throughput() {
    let size = (2048, 2048);
    let raw: Vec<u8> = (0..size.0 * size.1 * 3)
        .map(|index| (index % 251 / 3 * 3) as u8)
        .collect();

    for (name, compression) in [
        ("none", Compression::None),
        ("packbits", Compression::PackBits),
        ("lzw", Compression::Lzw),
        ("deflate", Compression::Deflate),
    ] {
        let spec = Spec {
            compression,
            size,
            strip_rows: 64,
            ..Spec::default()
        };

        let file = build(&spec, &raw);
        let start = std::time::Instant::now();
        let image = decode(&file).unwrap();
        let seconds = start.elapsed().as_secs_f64();

        assert_eq!(image.pixels.len(), size.0 * size.1);
        println!(
            "tiff {name}: {:.0} MB/s raw output, {:.0} MB/s file",
            raw.len() as f64 / seconds / 1e6,
            file.len() as f64 / seconds / 1e6
        );
    }
}
