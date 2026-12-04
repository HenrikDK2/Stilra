//! Solid fills and border rectangles for the software frame.
use wm_core::layout::Rect;

pub(crate) fn edges(r: Rect) -> [Rect; 4] {
    [
        Rect::new(r.x, r.y, r.w, 2),
        Rect::new(r.x, r.y + r.h - 2, r.w, 2),
        Rect::new(r.x, r.y, 2, r.h),
        Rect::new(r.x + r.w - 2, r.y, 2, r.h),
    ]
}

pub(super) fn fill(frame: &mut [u8], stride: usize, r: Rect, color: [u8; 4]) {
    if r.w == 0 {
        return;
    }

    for y in r.y..r.y + r.h {
        let start = (y as usize * stride + r.x as usize) * 4;

        for p in frame[start..start + r.w as usize * 4]
            .as_chunks_mut::<4>()
            .0
        {
            p.copy_from_slice(&color)
        }
    }
}

pub(super) const BACKGROUND: [u8; 4] = [30, 24, 21, 255];

pub(super) fn clear_around(frame: &mut [u8], stride: usize, r: Rect, cover: Rect, color: [u8; 4]) {
    if cover.w == 0 || cover.h == 0 {
        fill(frame, stride, r, color);
        return;
    }

    let right = cover.x + cover.w;
    let bottom = cover.y + cover.h;

    for gap in [
        Rect::new(r.x, r.y, r.w, cover.y - r.y),
        Rect::new(r.x, bottom, r.w, r.y + r.h - bottom),
        Rect::new(r.x, cover.y, cover.x - r.x, cover.h),
        Rect::new(right, cover.y, r.x + r.w - right, cover.h),
    ] {
        if gap.w > 0 && gap.h > 0 {
            fill(frame, stride, gap, color);
        }
    }
}
