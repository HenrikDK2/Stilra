use super::{Damage, Surface};
use wm_core::layout::Rect;

/// Only visible background pixels need repainting. Keep the entire surface's
/// cached pixels so exposing a covered region needs no client round trip.
pub(crate) fn project(dirty: &mut Damage, surfaces: &[Surface], index: usize) {
    let source = &surfaces[index];
    if source.rect.is_none() {
        return;
    }
    let buffer = source.buffer_rect();
    let content = source.content();
    for local in source.damage.iter() {
        let rect = Rect::new(
            buffer.x.saturating_add(local.x),
            buffer.y.saturating_add(local.y),
            local.w,
            local.h,
        )
        .clip(content);
        if source.stack == -2 {
            visible(dirty, rect, surfaces, 0);
        } else {
            dirty.add(rect);
        }
    }
}

fn visible(dirty: &mut Damage, rect: Rect, surfaces: &[Surface], depth: usize) {
    // Bound stack use for adversarial layer arrangements. Excess fragments
    // fall back to ordinary composition.
    if depth < 16 {
        for (i, s) in surfaces.iter().enumerate() {
            if s.stack <= -2 || !s.mapped || s.alpha || s.rect.is_none() {
                continue;
            }
            let image = s.buffer_rect().clip(s.content());
            let opaque = if image == s.content() {
                s.rect.unwrap()
            } else {
                image
            };
            let cover = rect.clip(opaque);
            if cover.w == 0 || cover.h == 0 {
                continue;
            }
            let right = cover.x + cover.w;
            let bottom = cover.y + cover.h;
            for gap in [
                Rect::new(rect.x, rect.y, rect.w, cover.y - rect.y),
                Rect::new(rect.x, bottom, rect.w, rect.y + rect.h - bottom),
                Rect::new(rect.x, cover.y, cover.x - rect.x, cover.h),
                Rect::new(right, cover.y, rect.x + rect.w - right, cover.h),
            ] {
                if gap.w > 0 && gap.h > 0 {
                    visible(dirty, gap, &surfaces[i + 1..], depth + 1);
                }
            }
            return;
        }
    }
    dirty.add(rect);
}
