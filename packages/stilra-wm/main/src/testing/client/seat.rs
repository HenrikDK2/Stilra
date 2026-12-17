//! Optional ordinary seat events received by an in-process Wayland test client.
use super::{Client, Handlers};
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum,
    protocol::{wl_keyboard, wl_pointer},
};

impl Client {
    pub fn listen_for_input(&self) {
        let seat = self.handlers.clipboard.seat.as_ref().expect("wl_seat");
        let queue = self.queue.handle();
        seat.get_keyboard(&queue, ());
        seat.get_pointer(&queue, ());
    }

    /// Evdev key or button code and its press/release state, in delivery order.
    pub fn take_input(&mut self) -> Vec<(u32, bool)> {
        std::mem::take(&mut self.handlers.input)
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for Handlers {
    fn event(
        handlers: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_keyboard::Event::Key {
            key,
            state: WEnum::Value(state),
            ..
        } = event
        {
            handlers
                .input
                .push((key, state == wl_keyboard::KeyState::Pressed));
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for Handlers {
    fn event(
        handlers: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        #[cfg(feature = "unit-tests")]
        if matches!(
            event,
            wl_pointer::Event::AxisDiscrete { .. } | wl_pointer::Event::Axis { .. }
        ) {
            handlers.axes.push(event);
            return;
        }
        if let wl_pointer::Event::Button {
            button,
            state: WEnum::Value(state),
            ..
        } = event
        {
            handlers
                .input
                .push((button, state == wl_pointer::ButtonState::Pressed));
        }
    }
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn motion_and_wheel_reach_the_pointer_before_composition() {
    use crate::testing::{Input, PassHarness, input::Devices};
    use std::{os::fd::AsFd, time::Duration};
    use wl_pointer::{
        Axis::{HorizontalScroll as H, VerticalScroll as V},
        Event,
    };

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

    let a = state.add_input_device("fine", crate::input_devices::Spec::Mouse);
    let b = state.add_input_device("other", crate::input_devices::Spec::Mouse);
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

#[cfg(feature = "unit-tests")]
fn wheel_frame(state: &mut crate::State, id: usize, horizontal: i32, vertical: i32) {
    use stilra_input::{Raw, codes::*};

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
