use crate::State;
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum,
    protocol::{wl_keyboard, wl_pointer, wl_seat, wl_surface::WlSurface},
};

mod keyboard;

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
            if self.pointer_popup || screen.inline_detail() {
                let area = if self.pointer_popup {
                    screen.popup.as_ref().map(crate::popup::Popup::bounds)
                } else {
                    screen.drawer.map(|origin| {
                        crate::drawer::Layout::new(screen.logical.1 as i32, origin).calendar
                    })
                };
                screen.option_hover = area.zip(position).and_then(|(area, (x, y))| {
                    (0..3)
                        .find(|row| {
                            crate::details::Options::row_rect(area, *row)
                                .contains(x as i32, y as i32)
                        })
                        .map(|row| screen.options.first() + row)
                        .filter(|row| *row < screen.options.rows.len())
                });

                if self.pointer_popup || screen.option_hover.is_some() {
                    return;
                }
            } else {
                screen.option_hover = None;
            }

            screen.drawer_click = position.and_then(|(x, y)| {
                let layout = crate::drawer::Layout::new(screen.logical.1 as i32, screen.drawer?);
                let index = layout.hit(x as i32, y as i32)?;
                let rect = layout.controls[index];
                let notification_button = (crate::drawer::CONTROLS[index]
                    == crate::popup::Control::Notifications
                    && screen.drawer
                        == Some(stilra_panel_protocol::panel::wm_panel_v1::Origin::Clock))
                .then(|| {
                    crate::drawer::notification_buttons(rect)
                        .iter()
                        .position(|button| button.contains(x as i32, y as i32))
                })
                .flatten();
                Some(crate::drawer::Hit {
                    index,
                    percent: (x as i32 - rect.x) * 100 / rect.width,
                    notification_button,
                })
            });
            screen.drawer_interaction(false, screen.drawer_click.map(|hit| hit.index));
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
                state.pointer_popup = state
                    .pointer_output
                    .and_then(|id| state.screens.get(&id))
                    .and_then(|screen| screen.popup.as_ref())
                    .is_some_and(|popup| popup.surface == surface);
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
                    if let Some(row) = screen.option_hover {
                        screen.options.selected = row;
                        screen.choose();
                    } else if !state.pointer_popup {
                        activate_drawer(screen, false);
                    }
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

fn activate_drawer(screen: &mut crate::Screen, keyboard: bool) {
    use crate::widgets::Kind;
    use stilra_panel_protocol::panel::wm_panel_v1::Origin;

    if !keyboard && let Some(hit) = screen.drawer_click {
        match hit.notification_button {
            Some(0) => {
                screen.pending_reply = screen.control_values[hit.index].reply_id;
                screen.detail = Some(crate::popup::Detail::Status(
                    crate::popup::Control::Notifications,
                ));
                screen.damage_detail();
            }
            Some(1) => screen.commands.push(crate::drawer::Command::Activate(
                crate::popup::Control::Notifications,
            )),
            _ => screen.activate_control(hit.index, Some(hit.percent)),
        }

        return;
    }

    let Some(rail) = &screen.rail else { return };
    let index = if keyboard { rail.focus } else { rail.hover };
    let Some(index) = index else { return };

    let origin = match rail.widgets[index].kind {
        Kind::Clock => Origin::Clock,
        Kind::Status(indicator) if indicator.icon != stilra_raster::IconKind::ChevronRight => {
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
