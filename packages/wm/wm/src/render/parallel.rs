use stilra_color::SdrPqRows;
use stilra_sys::pool::Pool;
use wm_core::layout::Rect;

pub(super) fn min_rows(damage: Rect) -> Option<usize> {
    let width = damage.w as usize;

    if width == 0 {
        return None;
    }

    let rows = 16384usize.div_ceil(width);

    (damage.h as usize >= 2 * rows).then_some(rows)
}

pub(super) fn convert(
    pool: Option<&Pool>,
    rows: &SdrPqRows,
    frame: &[u8],
    pixels: &mut [u32],
    stride: usize,
    damage: Rect,
) -> bool {
    let Some(pool) = pool else { return false };
    let width = damage.w as usize;
    let height = damage.h as usize;
    let Some(min_rows) = min_rows(damage) else {
        return false;
    };

    let Some(frame) = stilra_sys::pool::pixel_words(frame) else {
        return false;
    };

    let top = damage.y as usize;
    let x = damage.x as usize;
    let bands = &mut pixels[top * stride..(top + height) * stride];
    #[cfg(debug_assertions)]
    let panic_worker = x > 0 && stilra_os::fixture_var("WM_TEST_PIXEL_PANIC").is_some();
    pool.run_rows_mut(bands, stride, min_rows, |first, band| {
        #[cfg(debug_assertions)]
        assert!(!(panic_worker && first > 0), "test pixel worker panic");

        for (dy, row) in band.chunks_exact_mut(stride).enumerate() {
            let at = (top + first + dy) * stride + x;
            let y = top + first + dy;
            rows.xrgb2101010_at(&frame[at..at + width], &mut row[x..x + width], x, y);
        }
    });
    true
}
