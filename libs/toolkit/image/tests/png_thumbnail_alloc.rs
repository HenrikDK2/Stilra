//! Standalone test binary so no other tests contribute to the process allocation probe.
use stilra_image::thumbnail::Tile;
use stilra_sys::bench_host::{
    CountingAlloc, allocation_totals, count_allocations, peak_bytes, reset_peak,
};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn sample(data: &[u8], workers: usize, stream: bool) -> (u64, Vec<Tile>) {
    count_allocations(true);
    let before = allocation_totals();
    reset_peak();
    let tiles = std::thread::scope(|scope| {
        let tasks: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(move || {
                    stilra_sys::opt::with_opt("image-png-rows", stream, || {
                        Tile::decode(data, (240, 240), 2_000_000).unwrap()
                    })
                })
            })
            .collect();
        let mut tiles = Vec::with_capacity(workers);
        for task in tasks {
            tiles.push(task.join().unwrap());
        }
        tiles
    });
    let peak = peak_bytes();
    let allocations = allocation_totals().0 - before.0;
    count_allocations(false);
    eprintln!("workers={workers} stream={stream} peak={peak} allocations={allocations}");
    (peak, tiles)
}

#[test]
fn downscale_bounds_transient_pixels_at_one_and_four_workers() {
    isolated_jpeg_cases();
    exact_scaling();
    encode_aspect_ratios();
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 1536, 864);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    let pixels: Vec<_> = (0..1536 * 864u32)
        .flat_map(|x| x.wrapping_mul(101).to_le_bytes())
        .collect();
    writer.write_image_data(&pixels).unwrap();
    writer.finish().unwrap();
    for workers in [1, 4] {
        let (full, expected) = sample(&bytes, workers, false);
        let (rows, actual) = sample(&bytes, workers, true);
        for (a, b) in actual.iter().zip(&expected) {
            assert_eq!(a.pixels, b.pixels);
            assert_eq!(a.source_pixels(), b.source_pixels());
        }
        assert!(rows < full, "{rows} vs {full}");
    }
}

#[path = "../benches/jpeg/cases.rs"]
mod cases;

fn isolated_jpeg_cases() {
    const PIXELS: usize = 3072 * 2048;
    reset_peak();
    count_allocations(true);
    for (name, rgb) in cases::cases(|| vec![[128; 3]; PIXELS]) {
        assert_eq!(rgb.iter().all(|pixel| *pixel == [128; 3]), name == "smooth");
        assert_eq!(peak_bytes(), (PIXELS * 3) as u64);
    }

    count_allocations(false);
}

fn exact_scaling() {
    use stilra_image::{Image, Mode, render_with_workers};
    let image = Image {
        width: 512,
        height: 512,
        pixels: (0..512 * 512).map(|x| 0xff000000 | x).collect(),
    };
    let run = |workers| {
        reset_peak();
        let before = allocation_totals().0;
        count_allocations(true);
        let pixels =
            render_with_workers(Some(&image), 1024, 1024, Mode::Stretch, 0, workers).unwrap();
        count_allocations(false);
        let allocations = allocation_totals().0 - before;
        let scratch = peak_bytes() - 4 * pixels.len() as u64;
        eprintln!("exact workers={workers} allocations={allocations} scratch={scratch}");
        if workers == 1 {
            assert!(allocations <= 3);
        }
        // One shared pair table, two filtered rows per worker and thread setup.
        let setup = if workers == 1 { 0 } else { 8192 };
        assert!(scratch <= (workers as u64 + 1) * 32768 + setup);
        pixels
    };
    assert_eq!(run(1), run(4));
}

fn encode_aspect_ratios() {
    use stilra_image::{Image, Png};
    for (width, height) in [(524288, 1), (1, 524288)] {
        let image = Image {
            width,
            height,
            pixels: vec![0xff123456; width * height],
        };
        reset_peak();
        count_allocations(true);
        let file = Png::encode(&image).unwrap();
        count_allocations(false);
        let peak = peak_bytes();
        eprintln!("PNG {width}x{height} peak={peak}");
        assert!(peak < 6 << 20);
        assert_eq!(stilra_image::decode(&file).unwrap().pixels, image.pixels);
    }
}
