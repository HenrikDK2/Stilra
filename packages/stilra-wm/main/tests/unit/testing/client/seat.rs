//! Ordinary seat events reach an in-process client.
use super::Client;
use wm::internals::input::input_devices::apply::DeviceApplyState as _;
use wm_input_base::input::pointer::coalesce::CoalesceState as _;
use wm_input_ops::pointer::motion::PointerMotionState as _;
use wm_lifecycle::pass::PassState as _;

#[stilra_unit::test]
fn motion_and_wheel_reach_the_pointer_before_composition() {
    use std::os::fd::AsFd;
    use std::time::Duration;
    use stilra_journey::testing::input::Devices;
    use stilra_journey::testing::{Input, PassHarness};
    use wayland_client::WEnum;
    use wayland_client::protocol::wl_pointer;
    use wl_pointer::Axis::{HorizontalScroll as H, VerticalScroll as V};
    use wl_pointer::Event;

    let (mut harness, socket) = PassHarness::new(false);
    let mut client = Client::connect(socket).unwrap();
    client.dispatch().unwrap();
    harness.dispatch_and_flush();
    client.dispatch().unwrap();
    client.listen_for_input();
    client.create_window("frame-pointer", 0x123456);
    client.dispatch().unwrap();
    harness.dispatch_and_flush();
    harness.map_toplevels(1);
    client.dispatch().unwrap();

    let (mut display, mut state) = harness.into_parts();
    let devices = Devices::add(&mut state, (1920, 1080));
    state.motion(1, 960.0, 540.0);
    state.flush_client_events(&mut display).unwrap();
    client.dispatch().unwrap();
    state.dirty.add(state.bounds());

    for event in [
        Input::PointerTo { x: 975.0, y: 545.0 },
        Input::Wheel { notches: 1 },
    ] {
        let serial = state.serial;
        devices.deliver(&mut state, event);
        state.flush_motion();
        state.before_draw(&display.handle());
        let input = state.pending_input(serial, &mut display);
        state.flush_before_compose(input).unwrap();
        assert!(
            stilra_sys::event::wait_readable(client.connection.as_fd(), Duration::ZERO).unwrap()
        );
        client.dispatch().unwrap();
        state.flush_client_events(&mut display).unwrap();
        assert!(state.pending_input(state.serial, &mut display).is_none());
    }

    let a = state.add_input_device("fine", wm::internals::input_devices::Spec::Mouse);
    let b = state.add_input_device("other", wm::internals::input_devices::Spec::Mouse);
    wheel_frame(&mut state, a, 60, 30);
    wheel_frame(&mut state, b, -60, -60);
    wheel_frame(&mut state, a, 60, 30);
    wheel_frame(&mut state, b, -60, -60);
    wheel_frame(&mut state, a, 0, 30);
    wheel_frame(&mut state, a, 0, 30);
    state.flush_client_events(&mut display).unwrap();
    client.dispatch().unwrap();

    let mut axes = client.handlers.axes.iter();
    for (expected, steps) in [(V, -1), (H, 1), (H, -1), (V, 1), (V, -1)] {
        let Some(Event::AxisDiscrete { axis, discrete }) = axes.next() else {
            panic!("missing discrete event");
        };
        assert_eq!((*axis, *discrete), (WEnum::Value(expected), steps));
        let Some(Event::Axis { axis, value, .. }) = axes.next() else {
            panic!("missing accompanying axis");
        };
        assert_eq!(
            (*axis, *value),
            (WEnum::Value(expected), f64::from(steps) * 10.)
        );
    }
    assert!(axes.next().is_none());
}

fn wheel_frame(state: &mut wm_state::State, id: usize, horizontal: i32, vertical: i32) {
    use stilra_input::Raw;
    use stilra_input::codes::*;

    let frame = [
        (EV_REL, REL_HWHEEL_HI_RES, horizontal),
        (EV_REL, REL_WHEEL_HI_RES, vertical),
        (EV_SYN, SYN_REPORT, 0),
    ];
    state.device_records(
        id,
        &frame.map(|(kind, code, value)| Raw {
            time_us: 1000,
            kind,
            code,
            value,
        }),
    );
}
