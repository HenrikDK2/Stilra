//! Lives in `wm_capture_ops::close`; its tests need the whole compositor.
#[cfg(feature = "unit-tests")]
pub(crate) use wm_capture_ops::close::*;

#[cfg(feature = "unit-tests")]
use crate::animation::Visual;
#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn closing_reuses_the_last_animated_geometry_and_all_opacity_factors() {
    use crate::state::PixelStorage;
    use wm_core::layout::Rect;

    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    state.render.effects_enabled = true;
    state.render.anim.settings.enabled = true;
    let base = Rect::new(4, 8, 41, 37);
    let last = Visual {
        base,
        tile: Rect::new(26, 16, 29, 21),
        opacity: 60,
        clip: Some(Rect::new(0, 0, 50, 64)),
        stretch: true,
    };

    let surface = &mut state.surfaces[1];
    surface.x.window = Some(77);
    surface.mapped = true;
    surface.rect = Some(base);
    surface.visual = Some(last);
    surface.image.w = base.w;
    surface.image.h = base.h;
    surface.image.pixels = PixelStorage::new((base.w * base.h * 4) as usize);
    surface.material.effects.opacity = 70;
    surface.hints.alpha_modifier.apply(u32::MAX / 2);

    state.animate_close(1);
    let snapshot = state.render.anim.ghosts.last().unwrap();
    assert_eq!(snapshot.drawn, Some(last));
    assert_eq!(snapshot.visual(0.), last);
    assert_eq!(snapshot.visual(0.5).opacity, 30);
    assert!((snapshot.opacity(0.6) - 0.21).abs() < 0.0001);
    assert!(state.surfaces[1].visual.is_none());
}
