//! Pixel kernels on output-sized rows: premultiplied blend and damage row hashing.
//! Run side by side with `just bench stilra-sys-pixels`.

use stilra_microbench::{Bench, black_box};
use stilra_sys_pixels::{blend::blend_argb, row_hash};

/// Deterministic premultiplied BGRA pixels with varied alpha.
fn pixels(count: usize, seed: usize) -> Vec<[u8; 4]> {
    (0..count)
        .map(|index| {
            let alpha = ((index * 29 + seed) % 256) as u8;
            let channel = |factor: usize| ((index * factor) % (usize::from(alpha) + 1)) as u8;
            [channel(13), channel(7), channel(3), alpha]
        })
        .collect()
}

fn main() {
    let mut bench = Bench::from_args();

    for width in [1920, 5120] {
        let source = pixels(width, 17);
        let mut target = pixels(width, 101);
        bench.run(&format!("blend_argb/row{width}"), || {
            blend_argb(&mut target, black_box(&source), None);
        });
        bench.run(&format!("blend_argb/row{width}-background"), || {
            blend_argb(&mut target, black_box(&source), Some([30, 30, 30, 255]));
        });
    }

    for (width, height) in [(1920 * 4, 64), (5120 * 4, 64)] {
        let image: Vec<u8> = (0..width * height).map(|i| (i * 7 % 251) as u8).collect();
        let mut hashes = Vec::with_capacity(height);
        if !row_hash::append(&image, width, width, &mut hashes) {
            eprintln!("row_hash unavailable for {}x{height}", width / 4);
            continue;
        }
        bench.run(&format!("row_hash/{}x{height}", width / 4), || {
            hashes.clear();
            assert!(row_hash::append(
                black_box(&image),
                width,
                width,
                &mut hashes
            ));
        });
    }
}
