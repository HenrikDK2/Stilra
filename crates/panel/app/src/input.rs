use crate::State;
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum,
    protocol::{wl_keyboard, wl_pointer, wl_seat, wl_surface::WlSurface},
};
impl State {
    pub fn remove_seat(&mut self) {
        self.hover(None);
        self.pointer_output = None;
        if let Some(screen) = self
            .keyboard_output
            .take()
            .and_then(|id| self.screens.get_mut(&id))
        {
            screen.interaction(true, None);
        }
        if let Some(pointer) = self.pointer.take()
            && pointer.version() >= 3
        {
            pointer.release();
        }
        if let Some(keyboard) = self.keyboard.take()
            && keyboard.version() >= 3
        {
            keyboard.release();
        }
        if let Some(seat) = self.seat.take()
            && seat.version() >= 5
        {
            seat.release();
        }
        self.seat_name = None;
    }

    fn output(&self, surface: &WlSurface) -> Option<u32> {
        self.screens
            .iter()
            .find(|(_, s)| s.surface.as_ref() == Some(surface))
            .map(|(&id, _)| id)
    }
    fn hover(&mut self, position: Option<(f64, f64)>) {
        if let Some(s) = self.pointer_output.and_then(|id| self.screens.get_mut(&id)) {
            let index = position
                .and_then(|(x, y)| s.rail.as_ref()?.hit(x.floor() as i32, y.floor() as i32));
            s.interaction(false, index);
        }
    }
}
impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        s: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        use wl_seat::Capability;
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(caps),
        } = event
        {
            if caps.contains(Capability::Pointer) {
                s.pointer.get_or_insert_with(|| seat.get_pointer(q, ()));
            } else if let Some(pointer) = s.pointer.take() {
                s.hover(None);
                s.pointer_output = None;
                if pointer.version() >= 3 {
                    pointer.release()
                }
            }
            if caps.contains(Capability::Keyboard) {
                s.keyboard.get_or_insert_with(|| seat.get_keyboard(q, ()));
            } else if let Some(keyboard) = s.keyboard.take() {
                if let Some(screen) = s
                    .keyboard_output
                    .take()
                    .and_then(|id| s.screens.get_mut(&id))
                {
                    screen.interaction(true, None)
                }
                if keyboard.version() >= 3 {
                    keyboard.release()
                }
            }
        }
    }
}
impl Dispatch<wl_pointer::WlPointer, ()> for State {
    fn event(
        s: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_pointer::Event::*;
        match event {
            Enter {
                surface,
                surface_x,
                surface_y,
                ..
            } => {
                s.hover(None);
                s.pointer_output = s.output(&surface);
                s.hover(Some((surface_x, surface_y)))
            }
            Motion {
                surface_x,
                surface_y,
                ..
            } => s.hover(Some((surface_x, surface_y))),
            Leave { .. } => {
                s.hover(None);
                s.pointer_output = None
            }
            _ => (),
        }
    }
}
impl Dispatch<wl_keyboard::WlKeyboard, ()> for State {
    fn event(
        s: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_keyboard::Event::*;
        match event {
            Enter { surface, .. } => {
                s.keyboard_output = s.output(&surface);
            }
            Leave { .. } => {
                if let Some(screen) = s
                    .keyboard_output
                    .take()
                    .and_then(|id| s.screens.get_mut(&id))
                {
                    screen.interaction(true, None)
                }
            }
            Key {
                key,
                state: WEnum::Value(wl_keyboard::KeyState::Pressed),
                ..
            } => {
                let Some(screen) = s.keyboard_output.and_then(|id| s.screens.get_mut(&id)) else {
                    return;
                };
                let Some(rail) = &screen.rail else { return };
                let pos = rail.focus.unwrap_or(0);
                let index = match key {
                    103 | 108 | 105 | 106 | 15 if rail.focus.is_none() => Some(0),
                    103 => Some(pos.saturating_sub(if (3..=10).contains(&pos) { 2 } else { 1 })),
                    108 => Some(
                        (pos + if (1..=8).contains(&pos) { 2 } else { 1 })
                            .min(rail.widgets.len() - 1),
                    ),
                    105 => Some(pos.saturating_sub(1)),
                    106 | 15 => Some((pos + 1).min(rail.widgets.len() - 1)),
                    1 => None,
                    _ => return,
                };
                screen.interaction(true, index)
            }
            _ => (),
        }
    }
}
