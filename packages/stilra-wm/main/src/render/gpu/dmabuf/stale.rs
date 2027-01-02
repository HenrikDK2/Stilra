//! Lives in `wm_gpu_frame`; tests that need the whole compositor stay here.

#[cfg(feature = "unit-tests")]
use crate::state::PixelStorage;
#[cfg(feature = "unit-tests")]
use wm_gpu_model::dmabuf::Imports;
#[cfg(feature = "unit-tests")]
use wm_gpu_model::dmabuf::Sampling;

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use crate::commit::dmabuf::sampled::import::ImportsMark;

    #[stilra_unit::test]
    fn stale_pixels_reclaims_repopulated_cpu_pixels_on_repeat_calls() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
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
}
