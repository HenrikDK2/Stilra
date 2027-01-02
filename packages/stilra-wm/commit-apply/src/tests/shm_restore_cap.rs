use std::sync::Arc;
use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::ZwlrLayerSurfaceV1;
use wayland_server::Resource;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wm_buffer::shm::Buffer;
use wm_commit_model::shm_source::Attachment;
use wm_commit_pixels::lazy::LazyStateOps as _;
use wm_commit_pixels::shm::ShmSurfaceOps as _;
use wm_commit_pixels::shm_restore::{
    MAX_KEPT_POOL_BYTES, ShmRestoreStateOps as _, ShmRestoreSurfaceOps as _,
};
use wm_core_api::layout::Rect;
use wm_state::Configure;
use wm_state::State;
use wm_testbed::SurfaceData;

#[test]
fn oversized_pool_is_not_pinned_and_requests_repaint_on_loss() {
    // 8 MiB + 4 KiB exceeds MAX_KEPT_POOL_BYTES; exact 8 MiB is still eligible.
    const OVER_W: i32 = 1024;
    const OVER_H: i32 = 2049;
    const CAP_W: i32 = 1024;
    const CAP_H: i32 = 2048;
    const {
        assert!(OVER_W as usize * OVER_H as usize * 4 > MAX_KEPT_POOL_BYTES);
        assert!(CAP_W as usize * CAP_H as usize * 4 == MAX_KEPT_POOL_BYTES);
    }

    let mut scene = wm_testbed::Scene::new(2);
    let index = scene.surface(1, 1);
    let handle = scene.display.handle();
    let surface = &mut scene.state.surfaces[index];
    let client = surface.obj.client().unwrap();

    let layer = client
        .create_resource::<ZwlrLayerSurfaceV1, _, State>(&handle, 1, SurfaceData)
        .unwrap();
    surface.layer_shell.role = Some(layer);
    surface.layer_shell.namespace = "panel".into();
    surface.configures.sent = Some(Configure {
        w: OVER_W,
        h: OVER_H,
        active: false,
        fullscreen: false,
    });

    let at_cap = client
        .create_resource::<WlBuffer, _, State>(&handle, 1, Buffer::test_shm(&client, CAP_W, CAP_H))
        .unwrap();
    surface.note_shm_source(&at_cap);
    assert!(matches!(
        surface.image.upload.source.as_ref().unwrap().buffer,
        Attachment::Kept(_)
    ));
    drop(at_cap);

    let buffer = Buffer::test_shm(&client, OVER_W, OVER_H);
    let file = buffer.file.clone();
    let mapping = Arc::downgrade(&buffer.map);
    let bounds = Rect::new(0, 0, OVER_W, OVER_H);
    surface.set_shm_image(bounds, &buffer);
    surface.image.upload.lazy = true;

    let resource = client
        .create_resource::<WlBuffer, _, State>(&handle, 1, buffer)
        .unwrap();
    surface.note_shm_source(&resource);
    assert!(matches!(
        surface.image.upload.source.as_ref().unwrap().buffer,
        Attachment::Live(_)
    ));

    scene.destroy(&resource);
    drop(resource);

    if let Err(error) = scene
        .display
        .backend()
        .dispatch_single_client(&mut scene.state, client.id())
    {
        assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
    }

    drop(file);
    assert_eq!(scene.state.kept_shm_bytes(), 0);
    assert!(
        mapping.upgrade().is_none(),
        "oversized SHM pool mapping must drop once the client destroys its buffer"
    );

    let serial_before = scene.state.serial;
    scene.state.forget_lazy_pixels();
    let surface = &scene.state.surfaces[index];
    assert!(surface.image.upload.lost);
    assert_eq!(
        scene.state.serial,
        serial_before.wrapping_add(1),
        "GPU loss on unpinned oversized pool must fall back to request_repaint"
    );
}
