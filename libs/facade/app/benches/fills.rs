//! The rounded fills of one window painted in bands: its background, cards, list rows and
//! buttons. The first frame has no coverage yet, a next frame keeps it and a resize needs a
//! new one for each size. `peak` of the first case holds what a window keeps.
//! Run with `just bench stilra-app fills --counters`.

use stilra_app::ui::{Painter, Rect, Rgba, Shapes};
use stilra_app::wl::Scale;
use stilra_microbench::{Bench, CountingAlloc, black_box};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

const HEIGHT: i32 = 1376;
const BAND: i32 = 64;

fn window(shapes: &mut Shapes, pixels: &mut [u32], width: i32) {
    for top in (0..HEIGHT).step_by(BAND as usize) {
        let band = Rect::new(0, top, width, BAND.min(HEIGHT - top));
        let pixels = &mut pixels[..(band.width * band.height) as usize];
        let mut painter = Painter::in_region(pixels, band, Scale::ONE, shapes);
        painter.fill(Rect::new(0, 0, width, HEIGHT), 12, Rgba::opaque(30, 32, 38));

        for card in 0..4 {
            let area = Rect::new(16, 16 + card * 340, width - 32, 324);
            painter.fill(area, 12, Rgba::new(255, 255, 255, 16));

            for row in 0..6 {
                let row = Rect::new(area.x + 12, area.y + 12 + row * 50, area.width - 24, 44);
                painter.fill(row, 8, Rgba::new(255, 255, 255, 20));
                let button = Rect::new(row.right() - 104, row.y + 6, 96, 32);
                painter.fill(button, 8, Rgba::opaque(53, 132, 228));
            }
        }
    }
}

fn main() {
    let mut bench = Bench::from_args();
    let mut pixels = vec![0; (1260 * BAND) as usize];

    bench.run("fills/first-frame", || {
        let mut shapes = Shapes::default();
        window(&mut shapes, &mut pixels, 1260);
        shapes
    });

    let mut shapes = Shapes::default();
    bench.run("fills/next-frame", || {
        window(&mut shapes, &mut pixels, 1260);
        black_box(pixels[40])
    });

    let mut width = 700;
    bench.run("fills/resize", || {
        width = if width == 1260 { 700 } else { width + 1 };
        window(&mut shapes, &mut pixels, width);
        black_box(pixels[40])
    });
}
