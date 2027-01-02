//! Lives in `wm_capture_ops::surface_scale`; its tests need the whole compositor.
#[cfg(feature = "unit-tests")]
pub(crate) use wm_capture_ops::surface_scale::*;

#[cfg(feature = "unit-tests")]
use crate::render::corner_key::CornerOutlineState as _;
#[cfg(feature = "unit-tests")]
use crate::scale::Scale;

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn retained_corners_are_detected_again_at_each_surface_scale() {
    use crate::state::PixelStorage;
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let surface = &mut state.surfaces[1];
    surface.x.window = Some(7);
    surface.image.alpha = true;
    surface.image.committed = true;
    surface.image.w = 64;
    surface.image.h = 64;
    surface.image.pixels = PixelStorage::new(64 * 64 * 4);
    surface.scale = Scale::ONE;

    for y in 0_i32..64 {
        for x in 0_i32..64 {
            let dx = (12 - x.min(63 - x)).max(0);
            let dy = (12 - y.min(63 - y)).max(0);
            if dx * dx + dy * dy <= 144 {
                surface.image.pixels[((y * 64 + x) * 4 + 3) as usize] = 255;
            }
        }
    }

    state.update_outline_corners(1, None);
    let original = state.surfaces[1].decoration.corners.radius();
    assert!((9..=15).contains(&original));
    for units in [180, 240, 120] {
        let scale = Scale::from_120(units);
        state.change_surface_scale(1, scale);
        let surface = &state.surfaces[1];
        assert_eq!(surface.geometry_rect().w, scale.to_physical(64));
        let detected = surface.decoration.corners.radius();
        assert!(
            (detected - scale.to_physical(original)).abs() <= 3,
            "{units}: {detected}"
        );
    }
}
