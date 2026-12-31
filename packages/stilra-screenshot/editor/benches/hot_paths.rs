//! Microbenchmarks for screenshot editor hot paths: raster shading, damage diffing,
//! annotation effects, toolbar layout/hit-testing, and 4K partial-damage repaint.
//! Run with `cargo bench -p stilra-screenshot-editor --bench hot_paths -- --counters`.

use stilra_microbench::{Bench, CountingAlloc, black_box};
use stilra_screenshot_editor::bench_api::{
    PartialBench, blur_rect, copy_shaded, damage_between, pixelate_rect, shaded_row,
    toolbar_layout_and_hit,
};
use stilra_ui::Rect;
use stilra_wlclient::Size;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

const FONT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../libs/toolkit/font/tests/fixtures/NotoSans.ttf"
);

fn main() {
    let mut bench = Bench::from_args();

    let size_1080p = Size::new(1920, 1080);
    let src_1080p: Vec<u32> = (0..size_1080p.area() as u32)
        .map(|i| 0xff00_0000 | i.wrapping_mul(2_654_435_761) >> 8)
        .collect();
    let mut dst_1080p = src_1080p.clone();
    let crop_1080p = Rect::new(320, 180, 1280, 720);

    bench.run("raster/copy_shaded_1080p", || {
        copy_shaded(&mut dst_1080p, &src_1080p, size_1080p, crop_1080p);
        black_box(dst_1080p[0])
    });

    let src_row = vec![0xff33_6699u32; 3840];
    let mut dst_row = vec![0u32; 3840];
    let vis_4k = Rect::new(400, 0, 2400, 100);
    bench.run("raster/shaded_row_4k", || {
        shaded_row(&mut dst_row, &src_row, (0, 50), vis_4k);
        black_box(dst_row[0])
    });

    let mut next_1080p = src_1080p.clone();
    for y in 400..424 {
        let start = y * 1920 + 600;
        for p in &mut next_1080p[start..start + 120] {
            *p ^= 0x0001_0101;
        }
    }

    bench.run("damage/between_1080p_small", || {
        black_box(damage_between(&src_1080p, &next_1080p, size_1080p))
    });

    let mut eff_pixels = vec![0xff44_88ccu32; 400 * 400];
    let eff_bounds = Rect::new(0, 0, 400, 400);
    let eff_region = Rect::new(100, 100, 200, 200);
    let mut blur_scratch = Vec::with_capacity(256);
    bench.run("annotations/blur_200x200", || {
        blur_rect(
            &mut eff_pixels,
            eff_bounds,
            eff_region,
            12,
            &mut blur_scratch,
        );
        black_box(eff_pixels[200 * 400 + 200])
    });

    bench.run("annotations/pixelate_200x200", || {
        pixelate_rect(
            &mut eff_pixels,
            eff_bounds,
            eff_region,
            12,
            &mut blur_scratch,
        );
        black_box(eff_pixels[200 * 400 + 200])
    });

    let tb_bounds = Rect::new(0, 0, 1920, 1080);
    bench.run("toolbar/layout_and_hit", || {
        black_box(toolbar_layout_and_hit(tb_bounds, (960, 1040)))
    });

    let mut partial = PartialBench::new(3840, 2160, FONT);
    // Warm up one partial repaint so saved buffer capacity is established.
    assert!(partial.step());
    bench.run("partial/repaint_4k_drag", || black_box(partial.step()));
}
