use stilra_image::{decode, thumbnail::Tile};

struct Reference {
    name: &'static str,
    size: (usize, usize),
    webp: &'static [u8],
    rgba: &'static [u8],
}

// Synthetic gradients and a three-color pattern, encoded with cwebp 1.6.0.
// The corresponding .rgba files are the straight decoded pixels from dwebp.
const REFERENCES: &[Reference] = &[
    Reference {
        name: "lossless",
        size: (23, 19),
        webp: include_bytes!("images/webp-lossless.webp"),
        rgba: include_bytes!("images/webp-lossless.rgba"),
    },
    Reference {
        name: "packed palette",
        size: (11, 7),
        webp: include_bytes!("images/webp-palette.webp"),
        rgba: include_bytes!("images/webp-palette.rgba"),
    },
    Reference {
        name: "lossy simple filter",
        size: (31, 21),
        webp: include_bytes!("images/webp-lossy.webp"),
        rgba: include_bytes!("images/webp-lossy.rgba"),
    },
    Reference {
        name: "lossy compressed alpha",
        size: (23, 19),
        webp: include_bytes!("images/webp-alpha.webp"),
        rgba: include_bytes!("images/webp-alpha.rgba"),
    },
    Reference {
        name: "lossy raw alpha",
        size: (5, 3),
        webp: include_bytes!("images/webp-raw-alpha.webp"),
        rgba: include_bytes!("images/webp-raw-alpha.rgba"),
    },
];

#[test]
fn webp_rasters_match_reference() {
    for reference in REFERENCES {
        let image =
            decode(reference.webp).unwrap_or_else(|error| panic!("{}: {error}", reference.name));
        assert_eq!((image.width, image.height), reference.size);
        assert_eq!(image.pixels.len() * 4, reference.rgba.len());

        for (index, (&pixel, rgba)) in image
            .pixels
            .iter()
            .zip(reference.rgba.as_chunks::<4>().0)
            .enumerate()
        {
            let expected = u32::from_be_bytes([rgba[3], rgba[0], rgba[1], rgba[2]]);
            assert_eq!(pixel, expected, "{} pixel {index}", reference.name);
        }
    }
}

#[test]
fn webp_thumbnail_checks_limit_and_premultiplies() {
    let reference = &REFERENCES[1];
    let (width, height) = reference.size;
    let count = width * height;
    assert!(Tile::decode(reference.webp, reference.size, count - 1).is_err());
    let tile = Tile::decode(reference.webp, reference.size, count).unwrap();
    assert_eq!(tile.source_pixels(), count);

    for (&pixel, rgba) in tile.pixels.iter().zip(reference.rgba.as_chunks::<4>().0) {
        let alpha = rgba[3];
        let scale = |channel: u8| ((u32::from(channel) * u32::from(alpha) + 127) / 255) as u8;
        assert_eq!(
            pixel.to_be_bytes(),
            [alpha, scale(rgba[0]), scale(rgba[1]), scale(rgba[2])]
        );
    }
}

#[test]
fn webp_applies_exif_orientation() {
    let reference = &REFERENCES[1];
    let (width, height) = reference.size;
    let mut extended = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\x18\0\0\0\x0a\0\0\x06\0\0".to_vec();
    extended.extend_from_slice(&reference.webp[12..]);
    extended.extend_from_slice(
        b"EXIF\x1a\0\0\0II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0",
    );
    let length = (extended.len() - 8) as u32;
    extended[4..8].copy_from_slice(&length.to_le_bytes());
    let upright = decode(reference.webp).unwrap();
    let oriented = decode(&extended).unwrap();
    assert_eq!((oriented.width, oriented.height), (height, width));

    for (index, pixel) in upright.pixels.into_iter().enumerate() {
        let dest = index % width * height + height - 1 - index / width;
        assert_eq!(oriented.pixels[dest], pixel);
    }
}

/// Read files outside the timed interval, then decode each file once.
#[test]
#[ignore = "one-pass timing with paths in WEBP_BENCH_FILES"]
fn webp_decode_throughput() {
    let paths = std::env::var_os("WEBP_BENCH_FILES")
        .expect("set WEBP_BENCH_FILES with a colon-separated path list");

    for path in std::env::split_paths(&paths) {
        let bytes = std::fs::read(&path).unwrap();
        let start = std::time::Instant::now();
        let image = std::hint::black_box(decode(std::hint::black_box(&bytes)).unwrap());
        let elapsed = start.elapsed();
        let megabytes = elapsed.as_secs_f64() * 1_000_000.0;
        let input_rate = bytes.len() as f64 / megabytes;
        let output_rate = (4 * image.pixels.len()) as f64 / megabytes;
        println!(
            "{} {}x{} {:.3} ms {:.2} MB/s input, {:.2} MB/s ARGB",
            path.display(),
            image.width,
            image.height,
            elapsed.as_secs_f64() * 1000.0,
            input_rate,
            output_rate
        );
    }
}
