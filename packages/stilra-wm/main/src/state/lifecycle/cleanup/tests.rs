use super::*;
use crate::handlers::Buffer;
use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::ZwlrLayerSurfaceV1;
use wayland_server::protocol::wl_buffer::WlBuffer;

#[stilra_unit::test]
fn output_bindings_can_outlive_all_surfaces() {
    let (display, mut state, _client) = crate::backend::kms::cursor_state();
    let handle = display.handle();
    let backend = handle.backend_handle();
    let client = state.surfaces[0].obj.client().unwrap();
    let output = client
        .create_resource::<wayland_server::protocol::wl_output::WlOutput, _, State>(&handle, 1, 1)
        .unwrap();
    let removed_output = client
        .create_resource::<wayland_server::protocol::wl_output::WlOutput, _, State>(&handle, 1, 1)
        .unwrap();
    state
        .displays
        .wl
        .extend([output.clone(), removed_output.clone()]);

    backend
        .destroy_object::<State>(&removed_output.id())
        .unwrap();
    for surface in &state.surfaces {
        backend.destroy_object::<State>(&surface.obj.id()).unwrap();
    }
    state.cleanup();
    assert!(state.surfaces.is_empty());
    assert_eq!(state.displays.wl.as_slice(), std::slice::from_ref(&output));

    state.cleanup();
    assert_eq!(state.displays.wl.as_slice(), std::slice::from_ref(&output));
    backend.destroy_object::<State>(&output.id()).unwrap();
    state.cleanup();
    assert!(state.displays.wl.is_empty());
}

#[stilra_unit::test]
fn losing_a_role_keeps_the_surface_and_callbacks_until_object_destruction() {
    let (display, mut state, _client) = crate::backend::kms::cursor_state();
    let handle = display.handle();
    let surface = &mut state.surfaces[1];
    let object = surface.obj.clone();
    let callback = surface.frames.callbacks[0].clone();
    let layer = object
        .client()
        .unwrap()
        .create_resource::<ZwlrLayerSurfaceV1, _, State>(&handle, 1, object.clone())
        .unwrap();
    surface.layer_shell.role = Some(layer.clone());
    surface.mapped = true;
    surface.image.alpha = true;
    state.shm.row_scratch = PixelStorage::new(64);

    state.cleanup();
    assert_eq!(state.shm.row_scratch.len(), 64);
    assert!(state.surfaces[1].mapped);

    let backend = handle.backend_handle();
    backend.destroy_object::<State>(&layer.id()).unwrap();
    state.cleanup();
    assert!(state.shm.row_scratch.is_empty());
    assert_eq!(state.surfaces.len(), 2);
    let survivor = &state.surfaces[1];
    assert_eq!(survivor.obj, object);
    assert!(!survivor.mapped);
    assert!(survivor.layer_shell.role.is_none());
    assert_eq!(
        survivor.frames.callbacks.as_slice(),
        std::slice::from_ref(&callback)
    );
    assert!(callback.is_alive());

    backend.destroy_object::<State>(&object.id()).unwrap();
    state.cleanup();
    assert_eq!(state.surfaces.len(), 1);
    assert!(!callback.is_alive());
    assert!(state.surfaces[0].frames.callbacks[0].is_alive());
}

#[stilra_unit::test]
fn null_attachment_and_role_loss_release_scaled_images() {
    use crate::handlers::staged::Update;
    for destroy_role in [false, true] {
        let (display, mut state, _client) = crate::backend::kms::cursor_state();
        let handle = display.handle();
        let surface = &mut state.surfaces[1];
        let client = surface.obj.client().unwrap();
        let layer = client
            .create_resource::<ZwlrLayerSurfaceV1, _, State>(&handle, 1, surface.obj.clone())
            .unwrap();
        surface.layer_shell.role = Some(layer.clone());
        surface.scaling.pending.buffer_scale = 2;
        let buffer = client
            .create_resource::<WlBuffer, _, State>(&handle, 1, Buffer::test_shm(&client, 32, 24))
            .unwrap();
        surface.staged.buffer = Update::Set(buffer.clone());
        state.apply_commit(1);
        let surface = &state.surfaces[1];
        assert!(surface.mapped);
        assert_eq!(
            surface.scaling.other.as_ref().unwrap().pixels.len(),
            32 * 24 * 4
        );

        state.surfaces[1].scaling.downscale.snapshot_buffer = Some((64, 48));
        if destroy_role {
            handle
                .backend_handle()
                .destroy_object::<State>(&layer.id())
                .unwrap();
            state.cleanup();
        } else {
            state.surfaces[1].staged.buffer = Update::Clear;
            state.apply_commit(1);
        }

        let surface = &state.surfaces[1];
        assert!(!surface.mapped);
        assert!(
            surface.scaling.other.is_none(),
            "retained the previous buffer"
        );
        assert!(surface.scaling.gpu_pixels.is_none());
        assert!(surface.scaling.placement.is_none());
        assert!(surface.scaling.downscale.snapshot_buffer.is_none());
        assert!(surface.image.pixels.is_empty());
        assert_eq!(surface.scaling.current.buffer_scale, 2);

        if !destroy_role {
            state.surfaces[1].staged.buffer = Update::Set(buffer);
            state.apply_commit(1);
            let surface = &state.surfaces[1];
            assert!(surface.mapped);
            assert_eq!((surface.image.w, surface.image.h), (16, 12));
        }
    }
}
