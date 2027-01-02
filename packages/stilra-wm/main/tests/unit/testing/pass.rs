pub(crate) mod activation;
pub(crate) mod input;
pub(crate) mod pointer;
pub(crate) mod session_lock;
pub(crate) mod subsurface;

use stilra_journey::testing::PassHarness;
use wm::internals::input::keys::KeyEntryState as _;
use wm::internals::input::ownership::OwnershipStateApi as _;
use wm_input_ops::pointer::motion::PointerMotionState as _;
use wm_lifecycle::pass::PassState as _;

#[stilra_unit::test]
fn key_and_button_reach_the_client_before_composition_in_wire_order() {
    use stilra_journey::testing::Client;
    use wayland_server::protocol::wl_pointer::ButtonState;

    let (mut harness, socket) = PassHarness::new(false);
    let mut client = Client::connect(socket).unwrap();
    client.dispatch().unwrap();
    harness.dispatch_and_flush();
    client.dispatch().unwrap();
    client.listen_for_input();
    client.create_window("frame-input", 0x123456);
    client.dispatch().unwrap();
    harness.dispatch_and_flush();
    harness.map_toplevels(1);
    client.dispatch().unwrap();

    let (mut display, mut state) = harness.into_parts();
    state.motion(1, 960.0, 540.0);
    state.flush_client_events(&mut display).unwrap();
    client.dispatch().unwrap();
    state.dirty.add(state.bounds());
    let serial = state.serial;
    state.key(2, 30, true);
    state.pointer_button(3, 0x110, ButtonState::Pressed);
    state.before_draw(&display.handle());
    client.dispatch().unwrap();
    assert!(client.take_input().is_empty());

    // Observe the socket at the point a slow render starts, without waiting on a timer.
    let input = state.pending_input(serial, &mut display);
    state.flush_before_compose(input).unwrap();
    client.dispatch().unwrap();
    assert_eq!(client.take_input(), [(30, true), (0x110, true)]);

    state.pointer_button(4, 0x110, ButtonState::Released);
    state.key(5, 30, false);
    state.flush_client_events(&mut display).unwrap();
    client.dispatch().unwrap();
    assert_eq!(client.take_input(), [(0x110, false), (30, false)]);
}

#[stilra_unit::test]
fn sync_stays_batched_without_damage_or_a_new_serial() {
    let (harness, socket) = PassHarness::new(false);
    let (mut display, mut state) = harness.into_parts();
    let mut client = stilra_journey::testing::Client::connect(socket).unwrap();
    client.dispatch().unwrap();
    display.dispatch_clients(&mut state).unwrap();
    state.flush_client_events(&mut display).unwrap();
    client.dispatch().unwrap();

    for damaged in [false, true] {
        let sync = client.sync();
        client.dispatch().unwrap();
        display.dispatch_clients(&mut state).unwrap();
        let serial = state.serial;
        if damaged {
            state.dirty.add(state.bounds());
        } else {
            state.dirty.clear();
            state.key(1, 30, true);
        }
        let input = state.pending_input(serial, &mut display);
        state.flush_before_compose(input).unwrap();
        client.dispatch().unwrap();
        assert!(!client.synced(sync));
        state.flush_client_events(&mut display).unwrap();
        client.dispatch().unwrap();
        assert!(client.synced(sync));
    }
}
