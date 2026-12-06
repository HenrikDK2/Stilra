use wm_core::layout::Rect;

pub(crate) const ALPHA: u8 = 115;

pub(super) fn paint_tile_preview(
    preview: Option<Rect>,
    target: (&mut [u8], usize),
    damage: Rect,
    painted: &mut Option<Rect>,
    background: [u8; 4],
) {
    let Some(area) = preview
        .map(|rect| rect.clip(damage))
        .filter(|area| !area.is_empty())
    else {
        return;
    };

    let (frame, stride) = target;
    let under = super::animated::beneath(frame, stride, damage, *painted, background);
    super::fill::blend_rect(frame, stride, area, [0, 0, 0, ALPHA]);
    *painted = Some(under.union(area));
}
