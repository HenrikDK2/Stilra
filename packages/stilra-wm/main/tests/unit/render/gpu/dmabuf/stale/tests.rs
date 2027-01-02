use wm_commit_intake::sampled::import::ImportsMark;
use wm_core::pixels::PixelStorage;
use wm_gpu_model::dmabuf::{Imports, Sampling};

#[stilra_unit::test]
fn stale_pixels_reclaims_repopulated_cpu_pixels_on_repeat_calls() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let mut imports = Imports::default();
    let surface = &mut state.surfaces[1];
    surface.image.w = 64;
    surface.image.h = 64;

    let mut pixels = PixelStorage::new(64 * 64 * 4);
    assert!(!pixels.touched());
    pixels[0] = 1;
    assert!(pixels.touched());
    surface.image.pixels = pixels;

    imports.stale_pixels(surface, Sampling::Gain(1.0));
    assert!(!surface.image.pixels.touched());
    assert_eq!(surface.image.pixels.resident_bytes(), 0);

    // Repeat call on untouched mapping keeps it in place without mincore work.
    let backing_before = surface.image.pixels.backing_len();
    imports.stale_pixels(surface, Sampling::Gain(1.0));
    assert!(!surface.image.pixels.touched());
    assert_eq!(surface.image.pixels.backing_len(), backing_before);

    // Simulate fallback/readback refilling CPU pixels without clearing `stale`.
    let mut refilled = PixelStorage::new(64 * 64 * 4);
    refilled[0] = 2;
    assert!(refilled.touched());
    surface.image.pixels = refilled;

    imports.stale_pixels(surface, Sampling::Gain(1.0));
    assert!(!surface.image.pixels.touched());
    assert_eq!(
        surface.image.pixels.resident_bytes(),
        0,
        "already-stale surface must still drop repopulated CPU pixels"
    );
}
