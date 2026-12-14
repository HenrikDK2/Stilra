//! A synchronized child retains cached attachments until its parent applies them.
use super::*;
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop, protocol::*};

#[derive(Default)]
struct Client {
    compositor: Option<wl_compositor::WlCompositor>,
    subcompositor: Option<wl_subcompositor::WlSubcompositor>,
}

impl Dispatch<wl_registry::WlRegistry, ()> for Client {
    fn event(
        client: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wl_compositor" => {
                    client.compositor = Some(registry.bind(name, version.min(6), queue, ()))
                }
                "wl_subcompositor" => {
                    client.subcompositor = Some(registry.bind(name, 1, queue, ()))
                }
                _ => {}
            }
        }
    }
}

delegate_noop!(Client: ignore wl_compositor::WlCompositor);
delegate_noop!(Client: ignore wl_subcompositor::WlSubcompositor);
delegate_noop!(Client: ignore wl_surface::WlSurface);
delegate_noop!(Client: ignore wl_subsurface::WlSubsurface);

#[test]
fn destroyed_subsurface_cached_attachment_survives_until_superseded() {
    let (harness, socket) = crate::testing::PassHarness::new(false);
    let (mut display, mut state) = harness.into_parts();
    let connection = Connection::from_socket(socket).unwrap();
    let mut queue = connection.new_event_queue::<Client>();
    let handle = queue.handle();
    let mut client = Client::default();
    connection.display().get_registry(&handle, ());
    connection.flush().unwrap();
    display.dispatch_clients(&mut state).unwrap();
    display.flush_clients().unwrap();
    queue.blocking_dispatch(&mut client).unwrap();
    let compositor = client.compositor.as_ref().unwrap();
    let parent = compositor.create_surface(&handle, ());
    let child = compositor.create_surface(&handle, ());
    let _sub = client
        .subcompositor
        .as_ref()
        .unwrap()
        .get_subsurface(&child, &parent, &handle, ());
    connection.flush().unwrap();
    display.dispatch_clients(&mut state).unwrap();
    assert_eq!(state.surfaces.len(), 2);

    let buffer = buffer(&display, &state, 1);
    let mut imports = Imports::default();
    imports.buffers.insert(buffer.clone(), (None, None));
    let object = state.surfaces[1].obj.clone();
    state.surfaces[1].pending = Update::Set(buffer.clone());
    state.commit(&object);
    assert!(state.surfaces[1].pending.is_preserved());
    assert!(state.surfaces[1].sub.as_ref().unwrap().caches(&buffer));

    destroy(&display, &mut imports, &buffer);
    imports.reap_destroyed(&state.surfaces);
    imports.purge(&state.surfaces);
    assert_eq!(imports.buffers.len(), 1);
    state.surfaces[1].pending = Update::Clear;
    state.commit(&object);
    imports.reap_destroyed(&state.surfaces);
    assert!(imports.buffers.is_empty());
    assert!(imports.destroyed.is_empty());
}
