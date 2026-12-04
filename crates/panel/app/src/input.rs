use crate::State;
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum,
    protocol::{wl_keyboard, wl_pointer, wl_seat, wl_surface::WlSurface},
};

// wl_keyboard.key uses Linux evdev keycodes.
const KEY_ESCAPE: u32 = 1;
const KEY_TAB: u32 = 15;
const KEY_UP: u32 = 103;
const KEY_LEFT: u32 = 105;
const KEY_RIGHT: u32 = 106;
const KEY_DOWN: u32 = 108;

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
            .find(|(_, screen)| {
                screen.surface.as_ref() == Some(surface)
                    || screen
                        .popup
                        .as_ref()
                        .is_some_and(|popup| popup.surface == *surface)
            })
            .map(|(&id, _)| id)
    }

    fn hover(&mut self, position: Option<(f64, f64)>) {
        if let Some(screen) = self.pointer_output.and_then(|id| self.screens.get_mut(&id)) {
            screen.drawer_click = position.and_then(|(x, y)| {
                let layout = crate::drawer::Layout::new(screen.logical.1 as i32, screen.drawer?);
                let index = layout.hit(x as i32, y as i32)?;
                let rect = layout.controls[index];
                Some((index, (x as i32 - rect.x) * 100 / rect.w))
            });
            screen.drawer_interaction(false, screen.drawer_click.map(|(index, _)| index));
            let index = position.and_then(|(x, y)| {
                screen
                    .rail
                    .as_ref()?
                    .hit(x.floor() as i32, y.floor() as i32)
            });
            screen.interaction(false, index);
            let workspace = index.filter(|i| (1..=10).contains(i));

            if workspace.is_some()
                || matches!(screen.detail, Some(crate::popup::Detail::Workspace(_)))
            {
                screen.detail = workspace.map(crate::popup::Detail::Workspace);
            }
        }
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
        use wl_seat::Capability;

        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(caps),
        } = event
        {
            if caps.contains(Capability::Pointer) {
                state
                    .pointer
                    .get_or_insert_with(|| seat.get_pointer(queue, ()));
            } else if let Some(pointer) = state.pointer.take() {
                state.hover(None);
                state.pointer_output = None;

                if pointer.version() >= 3 {
                    pointer.release()
                }
            }

            if caps.contains(Capability::Keyboard) {
                state
                    .keyboard
                    .get_or_insert_with(|| seat.get_keyboard(queue, ()));
            } else if let Some(keyboard) = state.keyboard.take() {
                if let Some(screen) = state
                    .keyboard_output
                    .take()
                    .and_then(|id| state.screens.get_mut(&id))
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
        state: &mut Self,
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
                state.hover(None);
                state.pointer_output = state.output(&surface);
                state.hover(Some((surface_x, surface_y)))
            }
            Motion {
                surface_x,
                surface_y,
                ..
            } => state.hover(Some((surface_x, surface_y))),
            Button {
                button: 0x110,
                state: WEnum::Value(wl_pointer::ButtonState::Pressed),
                ..
            } => {
                if let Some(screen) = state
                    .pointer_output
                    .and_then(|id| state.screens.get_mut(&id))
                {
                    activate_drawer(screen, false);
                }
            }
            Leave { .. } => {
                state.hover(None);
                state.pointer_output = None
            }
            _ => (),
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
        use wl_keyboard::Event::*;

        match event {
            Enter { surface, .. } => {
                state.keyboard_output = state.output(&surface);
            }
            Leave { .. } => {
                if let Some(screen) = state
                    .keyboard_output
                    .take()
                    .and_then(|id| state.screens.get_mut(&id))
                {
                    screen.interaction(true, None)
                }
            }
            Key {
                key,
                state: WEnum::Value(wl_keyboard::KeyState::Pressed),
                ..
            } => {
                let Some(screen) = state
                    .keyboard_output
                    .and_then(|id| state.screens.get_mut(&id))
                else {
                    return;
                };
                let Some(rail) = &screen.rail else { return };

                if matches!(key, KEY_DOWN | KEY_UP)
                    && let Some(popup) = &mut screen.popup
                    && popup.detail == crate::popup::Detail::Status(crate::popup::Control::Media)
                {
                    popup.page(key == KEY_DOWN);
                    return;
                }

                if key == KEY_ESCAPE && screen.detail.take().is_some() {
                    if screen.drawer.is_some() {
                        screen.dirty[rail.widgets.len() + 3] = true;
                    }

                    return;
                }

                if key == KEY_ESCAPE && screen.drawer.is_some() {
                    screen.set_drawer(None);
                    return;
                }

                if screen.drawer.is_some() {
                    let index = screen.drawer_focus.unwrap_or(0);

                    let next = match key {
                        KEY_UP | KEY_LEFT => index.saturating_sub(1),
                        KEY_RIGHT => {
                            screen.drawer_detail(index);
                            return;
                        }
                        KEY_DOWN | KEY_TAB if screen.drawer_focus.is_none() => 0,
                        KEY_DOWN | KEY_TAB => (index + 1) % crate::drawer::CONTROLS.len(),
                        28 | 57 => {
                            screen.activate_control(index, None);
                            return;
                        }
                        _ => return,
                    };

                    screen.drawer_interaction(true, Some(next));
                    return;
                }

                if matches!(key, 28 | 57) {
                    activate_drawer(screen, true);
                    return;
                }

                let pos = rail.focus.unwrap_or(0);

                let index = match key {
                    KEY_UP | KEY_DOWN | KEY_LEFT | KEY_RIGHT | KEY_TAB if rail.focus.is_none() => {
                        Some(0)
                    }
                    KEY_UP => Some(pos.saturating_sub(if (3..=10).contains(&pos) { 2 } else { 1 })),
                    KEY_DOWN => Some(
                        (pos + if (1..=8).contains(&pos) { 2 } else { 1 })
                            .min(rail.widgets.len() - 1),
                    ),
                    KEY_LEFT => Some(pos.saturating_sub(1)),
                    KEY_RIGHT | KEY_TAB => Some((pos + 1).min(rail.widgets.len() - 1)),
                    KEY_ESCAPE => None,
                    _ => return,
                };

                let index = index.map(|mut index| {
                    while matches!(rail.widgets[index].kind, crate::widgets::Kind::Hidden) {
                        if index < pos {
                            index -= 1;
                        } else {
                            index += 1;
                        }
                    }

                    index
                });
                screen.interaction(true, index)
            }
            _ => (),
        }
    }
}

fn activate_drawer(screen: &mut crate::Screen, keyboard: bool) {
    use crate::widgets::Kind;
    use panel_protocol::panel::wm_panel_v1::Origin;

    if !keyboard && let Some((index, percent)) = screen.drawer_click {
        screen.activate_control(index, Some(percent));
        return;
    }

    let Some(rail) = &screen.rail else { return };
    let index = if keyboard { rail.focus } else { rail.hover };
    let Some(index) = index else { return };

    let origin = match rail.widgets[index].kind {
        Kind::Clock => Origin::Clock,
        Kind::Status(indicator) if indicator.icon != shared_raster::IconKind::ChevronRight => {
            let Some(control) = crate::popup::Control::from_icon(indicator.icon) else {
                return;
            };

            let detail = crate::popup::Detail::Status(control);
            screen.detail = (screen.detail != Some(detail)).then_some(detail);
            return;
        }
        Kind::Status(_) => Origin::Status,
        _ => return,
    };

    screen.set_drawer((screen.drawer != Some(origin)).then_some(origin));
}
