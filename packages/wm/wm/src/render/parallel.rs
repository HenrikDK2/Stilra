use wm_core::layout::Rect;

pub(super) fn min_rows(damage: Rect) -> Option<usize> {
    let width = damage.w as usize;

    if width == 0 {
        return None;
    }

    let rows = 16384usize.div_ceil(width);

    (damage.h as usize >= 2 * rows).then_some(rows)
}
