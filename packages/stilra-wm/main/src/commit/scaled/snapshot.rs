//! Snapshots of downscaled buffers live in `wm_commit_intake::snapshot`.
pub(crate) use wm_commit_intake::snapshot::{ScaledSnapshotStateOps, ScaledSnapshotSurfaceOps};

#[cfg(feature = "unit-tests")]
mod tests {
    use crate::{
        commit::scaled::{
            ScaledStateOps as _, gpu::ScaledGpuSurfaceOps as _,
            snapshot::ScaledSnapshotSurfaceOps as _,
        },
        scale::surface::Transform,
        state::PixelStorage,
    };
    use wm_buffer::staged::Update;

    #[stilra_unit::test]
    fn hidden_downscale_recrops_retained_pixels_in_client_coordinates() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        let surface = &mut state.surfaces[1];
        surface.drag.role = true;
        surface.scaling.current.buffer_scale = 2;
        surface.scaling.downscale.snapshot_buffer = Some((32, 16));
        surface.image.w = 20;
        surface.image.h = 10;
        surface.image.pixels = PixelStorage::new(20 * 10 * 4);
        for row in surface.image.pixels.as_chunks_mut::<80>().0 {
            row[..40].fill(33);
            row[40..].fill(77);
        }
        for (transform, source, expected) in [
            (0, [16., 0., 16., 16.], 77),
            (0, [0., 0., 16., 16.], 33),
            (1, [0., 0., 16., 16.], 77),
        ] {
            let geometry = &mut state.surfaces[1].scaling.pending;
            geometry.buffer_scale = 1;
            geometry.source = Some(source);
            geometry.destination = Some((10, 10));
            geometry.transform = Transform(transform);
            assert!(state.begin_scaled_import(1));
            state.finish_scaled_import(1);
            let s = &state.surfaces[1];
            assert_eq!((s.image.w, s.image.h), (10, 10));
            assert!(s.physical_pixels().iter().all(|&b| b == expected));
        }
        let surface = &mut state.surfaces[1];
        surface.staged.buffer = Update::Clear;
        assert!(surface.retained_source(true).is_none());
        assert_eq!(surface.scaling.downscale.snapshot_buffer, None);
    }
}
