//! Placing an ultrawide wallpaper on common outputs, as at login.
//! Run with `just bench stilra-image wallpaper`.

use stilra_image::{Image, Mode, render};
use stilra_microbench::{Bench, black_box};

/// Smooth shades with grain, like a photo.
fn picture(width: usize, height: usize) -> Image {
    let pixels = (0..width * height)
        .map(|index| {
            let (x, y) = (index % width, index / width);
            let grain = (index as u32).wrapping_mul(2_654_435_761) >> 29;
            let red = (x * 200 / width) as u32 + grain;
            let green = (y * 200 / height) as u32 + grain;
            let blue = ((x + y) * 200 / (width + height)) as u32 + grain;
            0xff00_0000 | red << 16 | green << 8 | blue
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
    let image = picture(5120, 1440);

    for (width, height) in [(1280, 800), (1920, 1080), (3440, 1440), (3840, 2160)] {
        for workers in [1, usize::MAX] {
            let threads = if workers == 1 { "one" } else { "all" };
            bench.run(
                &format!("wallpaper/fill_{width}x{height}/{threads}"),
                || {
                    let color = 0x001e_1e2e;
                    let pixels = stilra_image::render_with_workers(
                        Some(&image),
                        width,
                        height,
                        Mode::Fill,
                        color,
                        workers,
                    );
                    black_box(pixels.expect("placed").len())
                },
            );
        }
    }

    // Many taps per pixel: the direct kernel's fallback costs the most here.
    for size in [256, 48, 16] {
        bench.run(&format!("wallpaper/reduce_{size}"), || {
            let pixels = render(Some(&image), size, size, Mode::Fill, 0);
            black_box(pixels.expect("placed").len())
        });
    }

    bench.run("wallpaper/stretch_2560x1440", || {
        let pixels = render(Some(&image), 2560, 1440, Mode::Stretch, 0);
        black_box(pixels.expect("placed").len())
    });
}
