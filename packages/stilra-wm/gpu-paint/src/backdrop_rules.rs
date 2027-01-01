//! Which surfaces filter their backdrop, shared by the filter pass and damage spreading.
use wm_commit::hints::HintsSurfaceOps;
use wm_core_api::layout::Rect;
use wm_state::Surface;

#[inline]
/// Whether `surface` shows a filtered backdrop: an opaque surface at full
/// opacity hides it.
pub fn filtered(effects_enabled: bool, surface: &Surface) -> bool {
    effects_enabled
        && (surface.rect.is_some() || surface.visual.is_some())
        && (surface.material.effects.blur != 0 || surface.material.effects.frost != 0)
        && (surface.image.alpha || !surface.full_opacity())
}

#[inline]
pub fn expand(rect: Rect, by: i32) -> Rect {
    Rect::new(
        rect.x.saturating_sub(by),
        rect.y.saturating_sub(by),
        rect.w.saturating_add(2 * by),
        rect.h.saturating_add(2 * by),
    )
}
