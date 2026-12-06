use wm_core::layout::Rect;

pub(crate) const COLOR: [u8; 4] = [160, 176, 208, 255];

pub(crate) fn width(rect: Rect) -> i32 {
    2.min(rect.w / 2).min(rect.h / 2)
}

pub(super) fn paint_tile_preview(
    preview: Option<Rect>,
    target: (&mut [u8], usize),
    damage: Rect,
    painted: &mut Option<Rect>,
    background: [u8; 4],
) {
    let Some(rect) = preview else {
        return;
    };

    let area = rect.clip(damage);

    if area.is_empty() {
        return;
    }

    let (frame, stride) = target;
    let under = super::animated::beneath(frame, stride, damage, *painted, background);
    super::fill::blend_strips(frame, stride, rect, damage, COLOR, width(rect));
    *painted = Some(under.union(area));
}
