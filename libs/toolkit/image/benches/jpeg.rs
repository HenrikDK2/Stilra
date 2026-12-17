//! Reduced JPEG decode (switch `jpeg-dct-scale`) at 1, 1/2, 1/4 and 1/8 on 6 MP 4:2:0 photos:
//! one smooth, one noisy (dense AC data). `just bench stilra-image jpeg -- --counters` adds peak
//! bytes. The full-scale rows ignore the switch.

use stilra_image::{JpegScale, decode_jpeg};
use stilra_microbench::{Bench, CountingAlloc, black_box};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[path = "../tests/jpeg_encoder/mod.rs"]
mod jpeg_encoder;

/// 3072 x 2048, a camera-like 3:2 frame.
const SIZE: (usize, usize) = (3072, 2048);

fn noisy(width: usize, height: usize) -> Vec<[u8; 3]> {
    let mut state = 0x2545_f491_u32;
    jpeg_encoder::smooth(width, height)
        .into_iter()
        .map(|pixel| {
            pixel.map(|channel| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                channel
                    .saturating_add((state % 48) as u8)
                    .saturating_sub(24)
            })
        })
        .collect()
}

fn main() {
    let mut bench = Bench::from_args();
    let (width, height) = SIZE;

    for (name, rgb) in [
        ("smooth", jpeg_encoder::smooth(width, height)),
        ("noisy", noisy(width, height)),
    ] {
        let file = jpeg_encoder::encode(&rgb, SIZE, false, (2, 2), None);
        drop(rgb);

        bench.run(&format!("jpeg_decode/{name}-1"), || {
            decode_jpeg(black_box(&file), JpegScale::Full, 1).unwrap()
        });

        for (label, scale) in [
            ("1_2", JpegScale::Half),
            ("1_4", JpegScale::Quarter),
            ("1_8", JpegScale::Eighth),
        ] {
            bench.run_switch(
                &format!("jpeg_decode/{name}-{label}"),
                "jpeg-dct-scale",
                || decode_jpeg(black_box(&file), scale, 1).unwrap(),
            );
        }
    }
}
