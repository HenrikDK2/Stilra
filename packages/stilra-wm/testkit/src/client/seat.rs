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
