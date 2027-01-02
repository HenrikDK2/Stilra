//! H31: per-client cap and disconnect cleanup for `zwp_relative_pointer_v1`.

use super::MAX_RELATIVE_POINTERS_PER_CLIENT;
use stilra_wlclient::noop_core;
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop, protocol::*};
use wayland_protocols::wp::relative_pointer::zv1::client::{
    zwp_relative_pointer_manager_v1 as client_manager, zwp_relative_pointer_v1 as client_relative,
};

#[derive(Default)]
struct Client {
    seat: Option<wl_seat::WlSeat>,
    manager: Option<client_manager::ZwpRelativePointerManagerV1>,
}

impl Dispatch<wl_registry::WlRegistry, ()> for Client {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name, interface, ..
        } = event
        {
            match interface.as_str() {
                "wl_seat" => state.seat = Some(registry.bind(name, 5, queue, ())),
                "zwp_relative_pointer_manager_v1" => {
                    state.manager = Some(registry.bind(name, 1, queue, ()))
                }
                _ => {}
            }
        }
    }
}

noop_core!(Client: wl_seat::WlSeat, wl_pointer::WlPointer);
delegate_noop!(Client: ignore client_manager::ZwpRelativePointerManagerV1);
delegate_noop!(Client: ignore client_relative::ZwpRelativePointerV1);

#[stilra_unit::test]
fn relative_pointer_enforces_cap_and_prunes_on_disconnect() {
    let (harness, socket) = stilra_journey::testing::PassHarness::new(false);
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

    let pointer = client.seat.as_ref().unwrap().get_pointer(&handle, ());
    let manager = client.manager.as_ref().unwrap().clone();
    let mut objs = Vec::new();
    for _ in 0..MAX_RELATIVE_POINTERS_PER_CLIENT {
        objs.push(manager.get_relative_pointer(&pointer, &handle, ()));
    }

    connection.flush().unwrap();
    display.dispatch_clients(&mut state).unwrap();
    display.flush_clients().unwrap();
    stilra_journey::testing::wayland::dispatch_available(&mut queue, &mut client).unwrap();
    assert_eq!(
        state.pointer.lock.relative.len(),
        MAX_RELATIVE_POINTERS_PER_CLIENT
    );

    // Cap + 1 must be rejected.
    let _extra = manager.get_relative_pointer(&pointer, &handle, ());
    connection.flush().unwrap();
    display.dispatch_clients(&mut state).unwrap();
    display.flush_clients().unwrap();
    assert!(
        stilra_journey::testing::wayland::dispatch_available(&mut queue, &mut client).is_err(),
        "cap + 1 relative pointer must disconnect client"
    );

    // Disconnect must prune immediately on dispatch without requiring pointer motion.
    drop((objs, pointer, client, queue, connection));
    display.dispatch_clients(&mut state).unwrap();
    assert!(state.pointer.lock.relative.is_empty());
}
