//! H31: per-client cap and disconnect cleanup for `zwp_pointer_gestures_v1`.

pub(crate) mod target;

use stilra_wlclient::noop_core;
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop, protocol::*};
use wayland_protocols::wp::pointer_gestures::zv1::client::{
    zwp_pointer_gesture_hold_v1 as client_hold, zwp_pointer_gesture_pinch_v1 as client_pinch,
    zwp_pointer_gesture_swipe_v1 as client_swipe, zwp_pointer_gestures_v1 as client_gestures,
};
use wm_proto_base::handlers::seat::pointer_gestures::protocol::MAX_GESTURES_PER_CLIENT;

#[derive(Default)]
struct Client {
    seat: Option<wl_seat::WlSeat>,
    gestures: Option<client_gestures::ZwpPointerGesturesV1>,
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
                "zwp_pointer_gestures_v1" => {
                    state.gestures = Some(registry.bind(name, 3, queue, ()))
                }
                _ => {}
            }
        }
    }
}

noop_core!(Client: wl_seat::WlSeat, wl_pointer::WlPointer);
delegate_noop!(Client: ignore client_gestures::ZwpPointerGesturesV1);
delegate_noop!(Client: ignore client_swipe::ZwpPointerGestureSwipeV1);
delegate_noop!(Client: ignore client_pinch::ZwpPointerGesturePinchV1);
delegate_noop!(Client: ignore client_hold::ZwpPointerGestureHoldV1);

#[stilra_unit::test]
fn pointer_gestures_enforce_cap_and_prune_on_disconnect() {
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
    let manager = client.gestures.as_ref().unwrap().clone();
    let mut swipes = Vec::new();
    let mut pinches = Vec::new();
    let mut holds = Vec::new();

    for i in 0..MAX_GESTURES_PER_CLIENT {
        match i % 3 {
            0 => swipes.push(manager.get_swipe_gesture(&pointer, &handle, ())),
            1 => pinches.push(manager.get_pinch_gesture(&pointer, &handle, ())),
            _ => holds.push(manager.get_hold_gesture(&pointer, &handle, ())),
        }
    }

    connection.flush().unwrap();
    display.dispatch_clients(&mut state).unwrap();
    display.flush_clients().unwrap();
    stilra_journey::testing::wayland::dispatch_available(&mut queue, &mut client).unwrap();

    let total = state.seat.handlers.gestures.swipes.len()
        + state.seat.handlers.gestures.pinches.len()
        + state.seat.handlers.gestures.holds.len();
    assert_eq!(total, MAX_GESTURES_PER_CLIENT);

    // Cap + 1 must fail with protocol error without growing the vectors.
    let _extra = manager.get_swipe_gesture(&pointer, &handle, ());
    connection.flush().unwrap();
    display.dispatch_clients(&mut state).unwrap();
    display.flush_clients().unwrap();
    assert!(
        stilra_journey::testing::wayland::dispatch_available(&mut queue, &mut client).is_err(),
        "cap + 1 gesture object must disconnect client"
    );

    // Dropping the client connection must prune all gesture vectors immediately on dispatch
    // (without requiring a gesture input event).
    drop((swipes, pinches, holds, pointer, client, queue, connection));
    display.dispatch_clients(&mut state).unwrap();
    assert!(state.seat.handlers.gestures.swipes.is_empty());
    assert!(state.seat.handlers.gestures.pinches.is_empty());
    assert!(state.seat.handlers.gestures.holds.is_empty());
}
