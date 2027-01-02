use wm_buffer::staged::Update;
use wm_commit_intake::snapshot::ScaledSnapshotSurfaceOps as _;
use wm_commit_pixels::scaled::ScaledStateOps as _;
use wm_core::pixels::PixelStorage;
use wm_ops_base::pixels::PhysicalPixels as _;
use wm_output::scale::surface::Transform;

#[stilra_unit::test]
fn hidden_downscale_recrops_retained_pixels_in_client_coordinates() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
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
