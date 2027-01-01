use super::super::pixel_copy::needs_full_copy;
use super::*;
use crate::commit::PixelStorage;
use crate::commit::scaled::rescale::ScaledRescaleStateOps as _;

#[stilra_unit::test]
fn full_copy_tracks_the_retained_image_across_viewport_changes() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let buffer = pool(&state);
    let surface = &mut state.surfaces[1];
    let size = (WIDTH, HEIGHT);
    assert!(needs_full_copy(surface, &buffer, size));
    surface.mapped = true;
    surface.scale = crate::scale::Scale::ONE;
    surface.set_shm_image(Rect::new(0, 0, WIDTH, HEIGHT), &buffer);
    surface.image.pixels = PixelStorage::new(WIDTH as usize * HEIGHT as usize * 4);
    assert!(!needs_full_copy(surface, &buffer, size));
    surface.scaling.current.source = Some([0., 0., 512., 384.]);
    state.show_buffer_image(1);
    let surface = &mut state.surfaces[1];
    assert_eq!(surface.image.h, 384);
    assert!(!needs_full_copy(surface, &buffer, size));
    // Removing the viewport with a new shorter buffer is a real resize.
    surface.scaling.pending.source = None;
    assert!(needs_full_copy(surface, &buffer, (WIDTH, 384)));
    assert!(!needs_full_copy(surface, &buffer, size));
    surface.image.upload.lost = true;
    assert!(needs_full_copy(surface, &buffer, size));
    surface.image.upload.lost = false;
    surface.image.alpha = !buffer.alpha;
    assert!(needs_full_copy(surface, &buffer, size));
    surface.image.alpha = buffer.alpha;
    surface.image.ten_bit = true;
    assert!(needs_full_copy(surface, &buffer, size));
}
