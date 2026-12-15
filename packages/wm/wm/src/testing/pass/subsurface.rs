//! A Wayland parent with one synchronized child, before either attaches a buffer.
use super::{Display, State};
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

pub(crate) fn pair() -> (Display<State>, State, Connection) {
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

    (display, state, connection)
}
