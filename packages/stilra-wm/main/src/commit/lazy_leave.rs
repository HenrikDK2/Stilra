//! Lives in `wm_commit_pixels`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::lazy_leave::LazyLeaveStateOps;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_commit_pixels::lazy_leave::LazyLeaveSurfaceOps;
#[cfg(feature = "unit-tests")]
mod tests {
    use crate::commit::apply::ApplyStateOps as _;
    use crate::commit::lazy_leave::LazyLeaveStateOps as _;
    use crate::commit::shm::ShmStateOps as _;
    use wm_buffer::staged::Update;

    #[stilra_unit::test]
    fn failed_texture_readback_requires_full_pixels_at_the_next_commit() {
        use crate::profile::storage::Read;
        use std::os::unix::fs::FileExt;
        use wayland_server::Resource;
        use wayland_server::protocol::wl_buffer::WlBuffer;
        use wm_buffer::shm::Buffer;

        let (display, mut state, _client) = crate::backend::kms::cursor_state();
        let Some(mut gpu) = crate::gpu::test_vulkan::renderer((64, 64)) else {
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
            .create_resource::<WlBuffer, _, crate::state::State>(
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
        let attachment = crate::render::direct::DirectPresent::from_resource(&resource).unwrap();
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
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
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
}
