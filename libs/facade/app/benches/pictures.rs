//! One frame of the image viewer: a photo resampled over the whole window, as while
//! panning or zooming, a window of icons, and the half-size levels built before a photo is
//! first shown. Run with `just bench stilra-app pictures`.

use stilra_app::ui::{Painter, Pyramid, Rect, Region, Shapes};
use stilra_microbench::{Bench, black_box};
use stilra_wlclient::Scale;

const WINDOW: (i32, i32) = (1920, 1080);

fn photo(width: usize, height: usize) -> Vec<u32> {
    (0..width * height)
        .map(|index| {
            let (x, y) = (index % width, index / width);
            let grain = (index as u32).wrapping_mul(2_654_435_761) >> 28;
            let red = (x * 239 / width) as u32 + grain;
            let green = (y * 239 / height) as u32 + grain;
            0xff00_0000 | red << 16 | green << 8 | (grain * 9)
        })
        .collect()
}

fn main() {
    let mut bench = Bench::from_args();
    let size = (4000, 2250);
    let source = photo(size.0, size.1);
    let mut levels = Pyramid::build(&source, size);
    let mut pixels = vec![0; (WINDOW.0 * WINDOW.1) as usize];
    let mut shapes = Shapes::default();

    // Source pixels per window pixel: fitted, slightly reduced, 1.5x and 4x.
    for (name, step) in [("fit", 2.08), ("near", 1.3), ("1.5x", 0.667), ("4x", 0.25)] {
        let region = Region {
            x: 10.3,
            y: 7.7,
            width: f64::from(WINDOW.0) * step,
            height: f64::from(WINDOW.1) * step,
        };
        bench.run(&format!("pictures/frame_{name}"), || {
            let mut painter = Painter::new(&mut pixels, WINDOW, Scale::ONE, &mut shapes);
            let whole = Rect::new(0, 0, WINDOW.0, WINDOW.1);
            painter.image_region(whole, region, (size, &source), &mut levels, 255);
            drop(painter);
            black_box(pixels[1000])
        });
    }

    let icon = photo(48, 48);
    for width in [30, 60] {
        bench.run(&format!("pictures/icons_48_to_{width}"), || {
            let mut painter = Painter::new(&mut pixels, WINDOW, Scale::ONE, &mut shapes);
            for index in 0..400 {
                let area = Rect::new(index % 25 * 64, index / 25 * 64, width, width);
                let whole = Region::whole((48, 48));
                let none = &mut Pyramid::default();
                painter.image_region(area, whole, ((48, 48), &icon), none, 255);
            }
            drop(painter);
            black_box(pixels[1000])
        });
    }

    bench.run("pictures/levels", || {
        black_box(Pyramid::build(&source, size).levels())
    });
}
