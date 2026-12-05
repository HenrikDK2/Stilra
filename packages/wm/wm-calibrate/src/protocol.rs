use super::State;
use stilra_wlclient::{Scale, ScaleHandler, XdgHandler, xdg::Configure};
use wayland_client::protocol::{wl_keyboard, wl_seat};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum};

stilra_wlclient::delegate_core!(State);
stilra_wlclient::delegate_registry!(State);
stilra_wlclient::delegate_xdg!(State);
stilra_wlclient::delegate_scaling!(State);

impl ScaleHandler for State {
    type Key = ();

    fn scale_changed(&mut self, _: (), _: Scale) {
        self.dirty = true;
    }
}

impl XdgHandler for State {
    type Key = ();

    /// Zero on an axis keeps the current size.
    fn xdg_configure(&mut self, _: (), configure: Configure) {
        if configure.size.width > 0 {
            self.size.0 = configure.size.width as usize;
        }

        if configure.size.height > 0 {
            self.size.1 = configure.size.height as usize;
        }

        self.configured = true;
        self.dirty = true;
    }

    fn xdg_close(&mut self, _: ()) {
        self.done = Some(false);
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        state: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(cap),
        } = event
        {
            if cap.contains(wl_seat::Capability::Keyboard) {
                state
                    .keyboard
                    .get_or_insert_with(|| seat.get_keyboard(queue, ()));
            } else if let Some(keyboard) = state.keyboard.take() {
                keyboard.release();
            }
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_keyboard::Event::Key {
            key,
            state: WEnum::Value(wl_keyboard::KeyState::Pressed),
            ..
        } = event
        {
            state.key(key);
        }
    }
}
