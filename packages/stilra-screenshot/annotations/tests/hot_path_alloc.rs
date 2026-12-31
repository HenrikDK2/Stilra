//! Zero-allocation hot-path verification for raster shading, damage diffing,
//! selection projection, and reusable-scratch blur/pixelate effects.

use screenshot_annotations::{
    Tool,
    annotations::effect,
    damage, raster,
    selection::{logical_rect, pixel_point, pixel_rect, preview_rect},
};
use stilra_microbench::CountingAlloc;
use stilra_sys::bench_host::{allocation_totals, count_allocations};
use stilra_ui::Rect;
use stilra_wlclient::{Size, still::Still};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn count_allocs(work: impl FnOnce()) -> u64 {
    let (before, _) = allocation_totals();
    count_allocations(true);
    work();
    count_allocations(false);
    let (after, _) = allocation_totals();
    after - before
}

#[test]
fn raster_damage_selection_and_effects_allocate_zero() {
    let size = Size::new(640, 360);
    let bounds = raster::extent(size);
    let src: Vec<u32> = (0..size.area() as u32)
        .map(|i| 0xff00_0000 | i.wrapping_mul(2_654_435_761) >> 8)
        .collect();
    let mut dst = src.clone();
    let mut next = src.clone();
    next[100 * 640 + 200] ^= 0x0010_2030;
    let crop = Rect::new(80, 60, 400, 220);
    let still = Still {
        size,
        pixels: Vec::new(),
    };
    let mut scratch = Vec::with_capacity(256);

    let allocs = count_allocs(|| {
        for _ in 0..8 {
            raster::copy_shaded(&mut dst, &src, size, crop, None::<fn(&mut [u32])>);
            raster::shaded_row(&mut dst[..640], &src[..640], (0, 80), crop);
            raster::shade(&mut dst, size, crop);
            let _ = damage::between(&src, &next, size);
            let _ = damage::changed(&src[..640], &next[..640], (0, 0));
            let _ = preview_rect(crop, bounds, size);
            let _ = pixel_rect(crop, bounds, &still);
            let _ = pixel_point((120, 90), bounds, &still);
            let _ = logical_rect(crop, bounds, &still);
            effect::apply_with_scratch(
                &mut dst,
                bounds,
                Rect::new(100, 100, 120, 120),
                8,
                Tool::Blur,
                &mut scratch,
            );
            effect::apply_with_scratch(
                &mut dst,
                bounds,
                Rect::new(100, 100, 120, 120),
                8,
                Tool::Pixelate,
                &mut scratch,
            );
        }
    });

    assert_eq!(
        allocs, 0,
        "raster/damage/selection/effect hot paths must allocate zero bytes, got {allocs} allocs"
    );
}
