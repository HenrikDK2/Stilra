use super::*;
use wayland_client::Proxy;

#[test]
fn follow_retires_submitted_buffers_only_on_release() {
    struct Registry;
    delegate_noop!(Registry: ignore wl_registry::WlRegistry);

    let (client, _server) = std::os::unix::net::UnixStream::pair().unwrap();
    let conn = Connection::from_socket(client).unwrap();
    let queue = conn.new_event_queue::<Client>();
    let handle = &queue.handle();
    let registry_queue = conn.new_event_queue::<Registry>();
    let registry = conn.display().get_registry(&registry_queue.handle(), ());
    let compositor: wl_compositor::WlCompositor = registry.bind(1, 4, handle, ());

    let shm = harness::test_shm(&conn, handle);
    let len = STRIDE * 240;
    let file = harness::shm_file(len as usize).unwrap();
    let pool = shm.create_pool(file.as_fd(), len, handle, ());
    let format = wl_shm::Format::Xrgb8888;
    let first = pool.create_buffer(0, 80, 60, STRIDE, format, handle, ());

    let backend = conn.backend().downgrade();
    let mut state = Client {
        surface: compositor.create_surface(handle, ()),
        buffer: first.clone(),
        follow: Some(Follow {
            pool,
            format,
            size: (80, 60),
            resized: false,
        }),
        data_device: wl_data_device::WlDataDevice::inert(backend.clone()),
        source: wl_data_source::WlDataSource::inert(backend),
        primary: primary_client::PrimarySide::inert(&conn),
        transfers: selection::Exchange::new().unwrap(),
        dialog: None,
        title: None,
        layer: None,
        fullscreen: None,
        offer: None,
        drag_offer: None,
        uri_manager: None,
        serial: 0,
        popup: None,
        busy: Vec::new(),
        done: false,
        feedback: Default::default(),
        layout_probe: None,
    };
    state.draw();
    state.follow_configure((90, 60), false, handle);
    assert!(first.is_alive());
    let skipped = state.buffer.clone();
    state.follow_configure((100, 60), false, handle);
    assert!(!skipped.is_alive());
    state.draw();
    let active = state.buffer.clone();
    let release = |state: &mut Client, buffer| {
        Client::event(state, buffer, wl_buffer::Event::Release, &(), &conn, handle);
    };

    release(&mut state, &active);
    assert!(first.is_alive() && active.is_alive());
    release(&mut state, &first);
    assert!(!first.is_alive());
    assert!(active.is_alive());
    state.follow_configure((110, 60), false, handle);
    assert!(!active.is_alive());
}
