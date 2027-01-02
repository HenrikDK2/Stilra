use wm::testing::internals::commit::apply::ApplyStateOps as _;
use wm_buffer::staged::Update;
use wm_commit_pixels::lazy_leave::LazyLeaveStateOps as _;
use wm_commit_pixels::shm::ShmStateOps as _;

#[stilra_unit::test]
fn failed_texture_readback_requires_full_pixels_at_the_next_commit() {
    use std::os::unix::fs::FileExt;
    use wayland_server::Resource;
    use wayland_server::protocol::wl_buffer::WlBuffer;
    use wm_buffer::shm::Buffer;
    use wm_ops_base::profile::storage::Read;

    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let Some(mut gpu) = wm_testbed::vulkan::renderer((64, 64)) else {
        return;
    };

    let surface = &mut state.surfaces[1];
    surface.mapped = true;
    surface.image.w = 8;
    surface.image.h = 4;
    surface.image.upload.lazy = true;

    state.materialize_from(1, &mut gpu, Read::Shm);
    assert!(state.surfaces[1].image.upload.lost);

    let client = state.surfaces[1].obj.client().unwrap();
    let resource = client
        .create_resource::<WlBuffer, _, wm_state::State>(
            &display.handle(),
            1,
            Buffer::test_shm(&client, 8, 4),
        )
        .unwrap();
    let pixels = [16, 44, 99, 255].repeat(32);
    resource
        .data::<Buffer>()
        .unwrap()
        .file
        .write_all_at(&pixels, 0)
        .unwrap();
    let attachment = wm_gpu_frame::direct::DirectPresent::from_resource(&resource).unwrap();
    let surface = &mut state.surfaces[1];
    surface.damage.clear();
    surface.damage.add(wm_core::layout::Rect::new(0, 0, 1, 1));
    assert!(state.import_shm(1, &attachment, false));
    let surface = &state.surfaces[1];
    assert!(!surface.image.upload.lost);
    assert_eq!(&surface.image.pixels[..], &pixels);
}

#[stilra_unit::test]
fn detach_without_a_renderer_forgets_the_old_texture_hashes() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let surface = &mut state.surfaces[1];
    surface.mapped = true;
    surface.image.upload.lazy = true;
    surface.image.committed = true;
    surface.image.upload.rows.seed(vec![47, 42]);
    surface.staged.buffer = Update::Clear;
    state.apply_commit(1);
    let surface = &state.surfaces[1];
    assert!(!surface.mapped);
    assert!(surface.image.upload.rows.hashes().is_empty());
}
