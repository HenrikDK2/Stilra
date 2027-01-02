use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::ZwlrLayerSurfaceV1;
use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};
use wm::{
    testing::internals::commit::apply::ApplyStateOps as _,
    testing::internals::handlers::cleanup::LifecycleCleanupState as _,
    testing::internals::user_data::Data,
};
use wm_buffer::shm::Buffer;
use wm_capture_ops::surface_scale::SurfaceTargetScaleState as _;
use wm_commit_pixels::fast::FastStateOps as _;
use wm_core::pixels::PixelStorage;
use wm_state::State;

#[stilra_unit::test]
fn output_bindings_can_outlive_all_surfaces() {
    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let handle = display.handle();
    let backend = handle.backend_handle();
    let client = state.surfaces[0].obj.client().unwrap();
    let output = client
        .create_resource::<wayland_server::protocol::wl_output::WlOutput, _, State>(
            &handle,
            1,
            wm_dispatch_base::output_globals::OutputGlobal(1),
        )
        .unwrap();
    let removed_output = client
        .create_resource::<wayland_server::protocol::wl_output::WlOutput, _, State>(
            &handle,
            1,
            wm_dispatch_base::output_globals::OutputGlobal(1),
        )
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
    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let handle = display.handle();
    let surface = &mut state.surfaces[1];
    let object = surface.obj.clone();
    let callback = surface.frames.callbacks[0].clone();
    let layer = object
        .client()
        .unwrap()
        .create_resource::<ZwlrLayerSurfaceV1, _, State>(&handle, 1, Data(object.clone()))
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
    use wm_buffer::staged::Update;
    for destroy_role in [false, true] {
        let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
        let handle = display.handle();
        let surface = &mut state.surfaces[1];
        let client = surface.obj.client().unwrap();
        let layer = client
            .create_resource::<ZwlrLayerSurfaceV1, _, State>(&handle, 1, Data(surface.obj.clone()))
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

#[stilra_unit::test]
fn quiet_empty_dispatch_keeps_o1_housekeeping_and_clears_row_scratch_on_non_destructive_pass() {
    let (mut display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let focused_id = state.surfaces[0].id;
    state.focused = Some(state.surfaces[0].obj.clone());
    // Prime the initial quiet scan and clear initial destroyed flag.
    state.dispatch_clients(&mut display).unwrap();

    // Even on a quiet empty poll (count == 0, !lost, !scan), O(1) urgent cleanup still runs.
    assert!(state.shell.activation.set_urgent(focused_id, true));
    state.dispatch_clients(&mut display).unwrap();
    assert!(!state.shell.activation.is_urgent(focused_id));

    // Non-destructive cleanup_resources(false) still releases row_scratch when no alpha surface is mapped.
    state.shm.row_scratch = PixelStorage::new(64);
    state.surfaces[0].mapped = false;
    state.surfaces[1].mapped = false;
    state.cleanup_resources(false);
    assert!(state.shm.row_scratch.is_empty());
}

#[stilra_unit::test]
fn tracked_layer_and_power_destruction_sets_loss_and_cleans_up_on_dispatch() {
    use wayland_server::Dispatch;

    let (mut display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let handle = display.handle();
    let backend = handle.backend_handle();
    let client = state.surfaces[0].obj.client().unwrap();
    let client_id = client.id();
    let layer_surface = state.surfaces[1].obj.clone();
    let layer = client
        .create_resource::<ZwlrLayerSurfaceV1, _, State>(&handle, 1, Data(layer_surface.clone()))
        .unwrap();
    let power =
        wm_proto_base::handlers::output::output_power::test_power(&client, &handle, 0).unwrap();
    state.surfaces[1].layer_shell.role = Some(layer.clone());
    state.surfaces[1].mapped = true;
    state.session.idle.power_objects.push((power.clone(), 0));

    // Prime quiet state so only tracked destruction can trigger the full sweep.
    state.dispatch_clients(&mut display).unwrap();
    assert!(!state.cleanup.destroyed);

    backend.destroy_object::<State>(&layer.id()).unwrap();
    <State as Dispatch<ZwlrLayerSurfaceV1, _>>::destroyed(
        &mut state,
        client_id.clone(),
        &layer,
        &Data(layer_surface),
    );
    assert!(state.cleanup.destroyed);

    backend.destroy_object::<State>(&power.id()).unwrap();
    wm_proto_base::handlers::output::output_power::destroy_test_power(
        &mut state, client_id, &power,
    );

    state.dispatch_clients(&mut display).unwrap();
    assert!(!state.surfaces[1].mapped);
    assert!(state.surfaces[1].layer_shell.role.is_none());
    assert!(state.session.idle.power_objects.is_empty());
}

#[stilra_unit::test]
fn dispatch_clients_records_work_for_requests_and_resource_loss_only() {
    use std::{env, process::Command};
    use stilra_sys::event::{
        Poll, Timer, handler_done, handler_start, set_wakeup_counting, wakeup_sources,
    };

    const TOKEN: u64 = 0x7e57_c1ea;

    if env::var_os("ISOLATED_CLIENT_DISPATCH_WORK").is_none() {
        let status = Command::new(env::current_exe().unwrap())
            .env("ISOLATED_CLIENT_DISPATCH_WORK", "1")
            .arg("dispatch_clients_records_work_for_requests_and_resource_loss_only")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }

    let (mut display, mut state, mut client) = crate::backend::kms::tests::timing::cursor_state();
    // Prime initial scan so subsequent empty polls take the quiet fast-path.
    state.dispatch_clients(&mut display).unwrap();

    let poll = Poll::new().unwrap();
    let mut timer = Timer::registered(&poll, TOKEN).unwrap();
    set_wakeup_counting(true);

    timer.set_at(1).unwrap();
    assert_eq!(poll.wait_timeout(100).unwrap(), Some(TOKEN));
    let _ = timer.consume();

    // 1. Quiet empty poll: count == 0 && !lost -> must remain `no_work`.
    let empty_stamp = handler_start();
    state.dispatch_clients(&mut display).unwrap();
    handler_done(TOKEN, empty_stamp);

    // 2. Resource loss without client requests: lost == true -> records work.
    state.note_resource_loss();
    let loss_stamp = handler_start();
    state.dispatch_clients(&mut display).unwrap();
    handler_done(TOKEN, loss_stamp);

    // 3. Real Wayland client request (zero damage): count > 0 -> records work.
    client.send_surface_request();
    let req_stamp = handler_start();
    state.dispatch_clients(&mut display).unwrap();
    handler_done(TOKEN, req_stamp);

    set_wakeup_counting(false);

    let source = wakeup_sources()
        .into_iter()
        .find(|source| source.token == Some(TOKEN))
        .expect("recorded client dispatch token");
    assert_eq!(source.cpu.dispatches, 3);
    assert_eq!(source.cpu.no_work, 1);
}

#[stilra_unit::test]
fn dispatch_clients_tracks_pure_callback_only_commits_conservatively() {
    let (mut display, mut state, mut client) = crate::backend::kms::tests::timing::cursor_state();
    let handle = display.handle();
    let surface_obj = state.surfaces[1].obj.clone();
    let wl_client = surface_obj.client().unwrap();
    let layer = wl_client
        .create_resource::<ZwlrLayerSurfaceV1, _, State>(&handle, 1, Data(surface_obj))
        .unwrap();

    let scale = state.target_scale(1);
    let surface = &mut state.surfaces[1];
    surface.layer_shell.role = Some(layer);
    surface.mapped = true;
    surface.scale = scale;
    surface.decoration.scale = scale;
    surface.staged.dirty = false;
    assert!(state.callbacks_only(1));

    // Prime initial quiet scan and clear initial destroyed flag.
    state.dispatch_clients(&mut display).unwrap();
    assert!(!state.cleanup.callbacks_only);

    // 1. Pure `wl_surface.frame` + `wl_surface.commit` marks callbacks_only.
    let before = state.surfaces[1].frames.committed;
    client.send_frame_and_commit(1, 10);
    state.dispatch_clients(&mut display).unwrap();
    assert!(state.cleanup.callbacks_only);
    assert_eq!(state.surfaces[1].frames.committed, before + 1);

    // 2. Empty poll clears callbacks_only.
    state.dispatch_clients(&mut display).unwrap();
    assert!(!state.cleanup.callbacks_only);

    // 3. Damage + frame + commit is NOT pure callback-only.
    client.send_damage_frame_and_commit(1, 11);
    state.dispatch_clients(&mut display).unwrap();
    assert!(!state.cleanup.callbacks_only);
    state.surfaces[1].damage.clear();
    state.surfaces[1].staged.dirty = false;

    // 4. Pure callback commit mixed with another Wayland request is NOT pure callback-only.
    client.send_frame_and_commit(1, 12);
    client.send_surface_request();
    state.dispatch_clients(&mut display).unwrap();
    assert!(!state.cleanup.callbacks_only);

    // 5. Pure callback commit combined with resource loss is NOT pure callback-only.
    state.note_resource_loss();
    client.send_frame_and_commit(1, 13);
    state.dispatch_clients(&mut display).unwrap();
    assert!(!state.cleanup.callbacks_only);
}
