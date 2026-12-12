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

#[cfg(test)]
#[test]
fn motion_and_wheel_reach_the_pointer_before_composition() {
    use crate::testing::{Input, PassHarness, input::Devices};
    use std::{os::fd::AsFd, time::Duration};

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
}
