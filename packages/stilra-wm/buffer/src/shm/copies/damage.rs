//! The damage a commit copies: inside its buffer, and whether it is worth the worker.

use super::THRESHOLD;
use wm_core_api::layout::Rect;

/// Damage of `damage` inside `bounds`, as an inline copy takes it.
pub fn clipped(damage: impl Iterator<Item = Rect>, bounds: Rect) -> Vec<Rect> {
    clipped_rects(damage, bounds).collect()
}

pub fn clipped_rects(
    damage: impl Iterator<Item = Rect>,
    bounds: Rect,
) -> impl Iterator<Item = Rect> {
    damage
        .map(move |damage| damage.clip(bounds))
        .filter(|damage| damage.w != 0 && damage.h != 0)
}

pub(super) fn rect_bytes(rect: &Rect) -> usize {
    rect.w as usize * rect.h as usize * 4
}

/// Only the threshold matters here. Superseding a queued copy can still change
/// the damage before we collect the rectangles for the worker.
pub fn large_damage(damage: impl Iterator<Item = Rect>, bounds: Rect) -> bool {
    let mut bytes = 0;
    clipped_rects(damage, bounds).any(|rect| {
        bytes += rect_bytes(&rect);
        bytes >= THRESHOLD
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold_counts_only_visible_damage_across_rectangles() {
        let bounds = Rect::new(0, 0, 512, 512);
        let outside = Rect::new(512, 0, 512, 512);
        let top = Rect::new(-512, 0, 1024, 256);
        let bottom = Rect::new(0, 256, 512, 512);

        assert!(!large_damage([outside, top].into_iter(), bounds));
        assert!(large_damage([outside, top, bottom].into_iter(), bounds));
    }
}
