//! Corner detection from the probe blocks alone, as `buffer_corners` copies them.
use super::{Corners, corner_probe_area};
use crate::render::corner_key::{detect_corners, has_pixel_corners};

#[stilra_unit::test]
fn too_small_for_a_corner_probe_does_not_create_a_readback_key() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let small = &mut state.surfaces[1];
    small.x.window = Some(7);
    small.image.alpha = true;
    small.image.w = 8;
    small.image.h = 8;
    small.image.upload.lazy = true;
    assert!(has_pixel_corners(small));
    assert!(corner_probe_area(small).is_none());
    assert!(detect_corners(&mut state, 1, None) == Corners::default());
    assert!(state.surfaces[1].decoration.corner_key.is_none());
}
