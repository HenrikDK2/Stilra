use stilra_image::{decode, thumbnail::Tile};

struct Reference {
    size: (usize, usize),
    webp: &'static [u8],
    rgba: &'static [u8],
}

// Synthetic gradients and a three-color pattern, encoded with cwebp 1.6.0.
// The corresponding .rgba files are the straight decoded pixels from dwebp.
const REFERENCES: &[Reference] = &[Reference {
    size: (11, 7),
    webp: include_bytes!("images/webp-palette.webp"),
    rgba: include_bytes!("images/webp-palette.rgba"),
}];

#[test]
fn webp_thumbnail_checks_limit_and_premultiplies() {
    let reference = &REFERENCES[0];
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
