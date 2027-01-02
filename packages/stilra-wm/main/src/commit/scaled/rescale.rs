//! Lives in `wm_commit_pixels`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::scaled::rescale::ScaledRescaleStateOps;
#[cfg(feature = "unit-tests")]
mod tests {
    use crate::{
        commit::scaled::rescale::ScaledRescaleStateOps as _, scale::Scale, state::PixelStorage,
    };
    use wm_ops_base::pixels::PhysicalPixels as _;

    #[stilra_unit::test]
    fn hidden_downscale_keeps_logical_size_until_the_client_recommits() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        let surface = &mut state.surfaces[1];
        surface.image.committed = true;
        surface.scaling.current.buffer_scale = 2;
        surface.scaling.downscale.snapshot_buffer = Some((32, 16));
        surface.image.w = 20;
        surface.image.h = 10;
        surface.image.pixels = PixelStorage::new(20 * 10 * 4);
        surface.image.pixels.fill(77);

        for (units, size) in [(180, (24, 12)), (150, (20, 10)), (120, (16, 8))] {
            state.surfaces[1].scale = Scale::from_120(units);
            state.rescale_image(1);
            let surface = &state.surfaces[1];
            assert_eq!((surface.image.w, surface.image.h), size);
            assert_eq!(surface.physical_pixels()[0], 77);
            assert_eq!(surface.scaling.current.buffer_scale, 2);
        }
    }
}
