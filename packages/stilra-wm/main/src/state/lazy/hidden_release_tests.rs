use super::*;
use crate::handlers::viewporter::Swapped;

#[stilra_unit::test]
fn hidden_uploaded_scaled_surface_drops_parked_pixels_without_gpu() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let native_bytes = 64 * 64 * 4;
    let surface = &mut state.surfaces[1];
    surface.mapped = true;
    surface.rect = None;
    surface.visual = None;
    surface.image.alpha = false;
    surface.image.upload.lazy = false;
    surface.image.w = 96;
    surface.image.h = 96;
    surface.scaling.other = Some(Box::new(Swapped {
        pixels: PixelStorage::new(native_bytes),
        width: 64,
        height: 64,
    }));
    surface.scaling.gpu_pixels = Some(Default::default());

    // Un-uploaded software damage keeps scaling.other.pixels intact.
    state.release_uploaded_pixels_with(|_| false);
    assert!(state.surfaces[1].native_pixels_held());
    assert!(!state.surfaces[1].image.upload.lazy);

    // Captured surfaces keep scaling.other.pixels even when uploaded.
    state.surfaces[1].captured = true;
    state.release_uploaded_pixels_with(|_| true);
    assert!(state.surfaces[1].native_pixels_held());
    state.surfaces[1].captured = false;

    // Hidden mapped surface with uploaded GPU texture drops scaling.other.pixels to 0 B.
    state.release_uploaded_pixels_with(|_| true);
    let surface = &state.surfaces[1];
    assert!(surface.image.upload.lazy);
    let parked = surface.scaling.other.as_deref().unwrap();
    assert!(parked.pixels.is_empty());
    assert_eq!(parked.pixels.backing_len(), 0);
}
