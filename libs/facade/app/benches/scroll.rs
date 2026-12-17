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
                    draw_rows(pixels, rect.scaled(scale), stride);
                },
            );
            black_box(pixels[stride * 7]);
        });
    }
}

/// Four dependent blends per pixel: a floor for row drawing (real rows add text and icons on
/// top).
fn draw_rows(pixels: &mut [u32], rect: Rect, stride: usize) {
    for y in rect.y..rect.bottom() {
        let row = y as usize * stride + rect.x as usize;

        for (index, pixel) in pixels[row..row + rect.width as usize]
            .iter_mut()
            .enumerate()
        {
            let mut value = (index as u32).wrapping_mul(2654435761) ^ y as u32;

            for _ in 0..4 {
                value = (value & 0x00ff_00ff)
                    .wrapping_mul(3)
                    .wrapping_add(0x0010_0010)
                    >> 2
                    | (value & 0xff00_ff00) >> 1;
            }

            *pixel = value;
        }
    }
}
