//! Scrolling a 1200x800 list one glide step at fractional scales: copy plus exposed band,
//! or a repaint of the whole region. The paint closure stands in for row drawing.
//! Run with `just bench stilra-app scroll`.

use std::hint::black_box;
use stilra_app::{bench_scroll, scroll_step, ui::Rect};
use stilra_microbench::Bench;
use stilra_wlclient::Scale;

fn main() {
    let mut bench = Bench::from_args();
    let area = Rect::new(0, 0, 1200, 800);

    for units in [150, 180] {
        let scale = Scale::from_units(units);
        let physical = area.scaled(scale);
        let stride = physical.width as usize;
        let mut pixels = vec![0u32; stride * physical.height as usize];
        let step = scroll_step(scale);
        let mut position = 0;
        let name = format!("scroll/step-{}x", f64::from(units) / 120.0);

        bench.run_switch(&name, "scroll-blit-fractional", || {
            position += step * 3;
            bench_scroll(
                &mut pixels,
                (area, position, position + step * 3),
                (stride, scale),
                |pixels, rect| {
                    let rect = rect.scaled(scale);
                    for y in rect.y..rect.bottom() {
                        let row = y as usize * stride + rect.x as usize;
                        for (i, px) in pixels[row..row + rect.width as usize]
                            .iter_mut()
                            .enumerate()
                        {
                            // Four dependent blends per pixel: a floor for row drawing
                            // (real rows add text and icons on top).
                            let mut v = (i as u32).wrapping_mul(2654435761) ^ y as u32;
                            for _ in 0..4 {
                                v = (v & 0x00ff_00ff).wrapping_mul(3).wrapping_add(0x0010_0010)
                                    >> 2
                                    | (v & 0xff00_ff00) >> 1;
                            }
                            *px = v;
                        }
                    }
                },
            );
            black_box(pixels[stride * 7]);
        });
    }
}
