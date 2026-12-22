//! PNG export of a 4K screenshot-like picture at the levels the desktop uses.

use stilra_image::{Image, Level, Png};
use stilra_microbench::{Bench, black_box};

/// Flat window areas, text-like rows and one noisy photo area.
fn screenshot(width: usize, height: usize) -> Image {
    let mut noise = 0x9e37_79b9u32;
    let pixels = (0..width * height)
        .map(|index| {
            let (x, y) = (index % width, index / width);
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;

            0xff00_0000
                | if x > width * 2 / 3 && y < height / 2 {
                    let shade = ((x + y) as u32 >> 4) & 0x7f;
                    shade * 0x01_01_01 + (noise & 0x07_07_07)
                } else if y % 24 < 12 && (x / 7 + y / 24).is_multiple_of(3) {
                    (x * 37 % 11 * 23) as u32 * 0x01_01_01
                } else {
                    0x1d_20_26
                }
        })
        .collect();

    Image {
        width,
        height,
        pixels,
    }
}

fn main() {
    let mut bench = Bench::from_args();
    let image = screenshot(3840, 2160);

    for (name, level) in [("fast", Level::Fast), ("balanced", Level::Balanced)] {
        let encoder = Png::with_level(level);
        bench.run(&format!("png_encode/{name}-3840x2160"), || {
            encoder.write(black_box(&image)).unwrap()
        });
    }

    let file = Png::with_level(Level::Fast).write(&image).unwrap();
    bench.run("png_checked_prefix/3840x2160", || {
        Png::checked_prefix(black_box(&file)).map(<[u8]>::len)
    });
}
