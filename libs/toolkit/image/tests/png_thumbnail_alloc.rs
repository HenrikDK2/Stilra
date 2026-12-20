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
