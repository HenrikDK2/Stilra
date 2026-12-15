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

delegate_noop!(Client: ignore wl_callback::WlCallback);
delegate_noop!(Client: ignore wl_region::WlRegion);

struct Handles {
    parent: wl_surface::WlSurface,
    child: wl_surface::WlSurface,
    compositor: wl_compositor::WlCompositor,
    queue: QueueHandle<Client>,
}

pub(crate) fn pair() -> (Display<State>, State, Connection) {
    let (display, state, connection, _) = connected();
    (display, state, connection)
}

fn connected() -> (Display<State>, State, Connection, Handles) {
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

    (
        display,
        state,
        connection,
        Handles {
            parent,
            child,
            compositor: compositor.clone(),
            queue: handle,
        },
    )
}

#[test]
fn frame_only_requests_stay_clean_and_child_regions_wait_for_parent() {
    let (mut display, mut state, connection, handles) = connected();
    let mut dispatch = |state: &mut State| {
        connection.flush().unwrap();
        display.dispatch_clients(state).unwrap();
    };

    handles.parent.commit();
    dispatch(&mut state);
    let _callback = handles.parent.frame(&handles.queue, ());
    dispatch(&mut state);
    assert!(!state.surfaces[0].pending_dirty);
    assert_eq!(state.surfaces[0].callbacks.len(), 1);
    handles.parent.commit();
    dispatch(&mut state);
    assert_eq!(state.surfaces[0].committed_callbacks, 1);

    let region = handles.compositor.create_region(&handles.queue, ());
    region.add(0, 0, 3, 5);
    for value in [Some(&region), None] {
        handles.child.set_input_region(value);
        dispatch(&mut state);
        assert!(state.surfaces[1].pending_dirty);
        handles.child.commit();
        dispatch(&mut state);
        assert!(!state.surfaces[1].pending_dirty);
        assert_eq!(state.surfaces[1].input_region.is_some(), value.is_none());
        handles.parent.commit();
        dispatch(&mut state);
        // Synchronized trees queue all members, even without a fence.
        assert_eq!(state.surfaces[1].dma.queue_len(), 1);
        assert_eq!(state.surfaces[1].input_region.is_some(), value.is_none());
        state.ready_dma();
        assert_eq!(state.surfaces[1].dma.queue_len(), 0);
        assert_eq!(state.surfaces[1].input_region.is_some(), value.is_some());
    }
}
