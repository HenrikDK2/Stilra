use crate::{State, popup::Detail};
use stilra_wlclient::{
    BUTTON_LEFT, BUTTON_MIDDLE, BUTTON_RIGHT, KeyEvent, PointerEvent, Seat, SeatHandler,
    wayland_client::protocol::wl_surface::WlSurface,
};

mod keyboard;
mod pointer;
mod rail;

/// The panel surface input arrived on: its output, and whether it is the popup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurfaceKey {
    pub output: u32,
    pub popup: bool,
}

stilra_wlclient::delegate_seat!(State);

impl SeatHandler for State {
    type Key = SurfaceKey;

    fn seat(&mut self) -> &mut Seat<SurfaceKey> {
        &mut self.seat
    }

    fn focus_key(&self, surface: &WlSurface) -> Option<SurfaceKey> {
        self.screens.iter().find_map(|(&output, screen)| {
            let popup = screen
                .popup
                .as_ref()
                .is_some_and(|popup| popup.surface == *surface);

            (popup || screen.surface.as_ref() == Some(surface))
                .then_some(SurfaceKey { output, popup })
        })
    }

    fn pointer_event(&mut self, key: SurfaceKey, event: PointerEvent) {
        if self.rail_pointer(key, event) {
            return;
        }

        match event {
            PointerEvent::Enter { x, y } | PointerEvent::Move { x, y } => self.hover(Some((x, y))),
            PointerEvent::Leave => self.hover(None),
            PointerEvent::Button {
                button: button @ (BUTTON_LEFT | BUTTON_MIDDLE),
                pressed,
                ..
            } => {
                let Some(screen) = self.screens.get_mut(&key.output) else {
                    return;
                };

                if button == BUTTON_MIDDLE {
                    if pressed && !key.popup {
                        middle_click(screen);
                    }

                    return;
                }

                if key.popup
                    && let Some(popup) = screen.popup.as_mut().filter(|p| p.detail == Detail::Live)
                {
                    let repaint = if pressed {
                        self.live.press()
                    } else {
                        self.live.release()
                    };

                    popup.dirty |= repaint;
                    return;
                }

                if !pressed {
                    screen.slider_drag = None;
                    return;
                }

                if key.popup
                    && screen.detail == Some(Detail::Calendar)
                    && let Some(popup) = &mut screen.popup
                {
                    if let Some(target) = screen.calendar.hover {
                        screen.calendar.click(target);
                        popup.dirty = true;
                    }

                    return;
                }

                if let Some(row) = screen.option_hover {
                    screen.options.selected = row;
                    screen.choose();
                } else if !key.popup {
                    activate_drawer(screen, false);
                }
            }
            PointerEvent::Button {
                button: BUTTON_RIGHT,
                pressed: true,
                ..
            } => self.secondary_click(key),
            PointerEvent::Scroll { vertical } => self.scroll(key, vertical),
            _ => {}
        }
    }

    fn key_event(&mut self, key: SurfaceKey, event: KeyEvent) {
        if let Some(screen) = self.screens.get_mut(&key.output) {
            keyboard::press(screen, event);
        }
    }

    fn keyboard_leave(&mut self, key: SurfaceKey) {
        if let Some(screen) = self.screens.get_mut(&key.output) {
            screen.lose_keyboard();
        }
    }
}

impl State {
    fn pointer_output(&self) -> Option<u32> {
        self.seat.pointer_focus().map(|key| key.output)
    }

    fn pointer_popup(&self) -> bool {
        self.seat.pointer_focus().is_some_and(|key| key.popup)
    }

    fn hover(&mut self, position: Option<(f64, f64)>) {
        let popup = self.pointer_popup();

        if let Some(screen) = self
            .pointer_output()
            .and_then(|id| self.screens.get_mut(&id))
        {
            if popup
                && let Some(popup) = screen
                    .popup
                    .as_mut()
                    .filter(|p| p.detail == Detail::Calendar)
            {
                let geometry = crate::calendar::Geometry {
                    body: popup.bounds(),
                    week_numbers: screen.calendar.week_numbers,
                };

                let target = position.and_then(|(x, y)| {
                    geometry.target_at(x as i32, y as i32, screen.calendar.away())
                });

                if screen.calendar.hover != target {
                    screen.calendar.hover = target;
                    popup.dirty = true;
                }

                return;
            }

            if popup && let Some(popup) = screen.popup.as_mut().filter(|p| p.detail == Detail::Live)
            {
                let body = popup.bounds();
                let at = position.map(|(x, y)| (x as i32 - body.x, y as i32 - body.y));

                if self.live.point(at) {
                    popup.dirty = true;
                }

                return;
            }

            if popup || screen.inline_detail() {
                let area = if popup {
                    screen.popup.as_ref().map(crate::popup::Popup::bounds)
                } else {
                    screen.drawer.map(|_| screen.drawer_layout().detail)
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

                if popup || screen.option_hover.is_some() {
                    return;
                }
            } else {
                screen.option_hover = None;
            }

            if let (Some((index, last)), Some((x, _))) = (screen.slider_drag, position) {
                let track = crate::drawer::slider_track(screen.drawer_layout().controls[index]);
                let percent = stilra_ui::widgets::Slider::percent_at(track, x as i32);

                if percent != last {
                    screen.slider_drag = Some((index, percent));
                    screen.commands.push(crate::drawer::Command::Level(
                        crate::drawer::CONTROLS[index],
                        percent,
                    ));
                }

                return;
            }

            screen.drawer_click = position.and_then(|(x, y)| {
                screen.drawer?;
                let layout = screen.drawer_layout();
                let index = layout.hit(x as i32, y as i32)?;
                Some(crate::drawer::Hit {
                    index,
                    zone: layout.zone(index, x as i32),
                })
            });
            screen.hover_drawer(screen.drawer_click.map(|hit| hit.index));
            let index = position.and_then(|(x, y)| {
                screen
                    .rail
                    .as_ref()?
                    .hit(x.floor() as i32, y.floor() as i32)
            });
            screen.hover_rail(index);
            screen.tip_hovered(index);
            let workspace = index
                .zip(screen.rail.as_ref())
                .and_then(|(index, rail)| rail.workspace_at(index));

            if screen.app_menu.is_some() {
                return;
            }

            if workspace.is_some()
                || matches!(screen.detail, Some(crate::popup::Detail::Workspace(_)))
            {
                screen.detail = workspace.map(crate::popup::Detail::Workspace);
            }
        }
    }
}

/// Middle click on an app tile: another window of the app.
fn middle_click(screen: &mut crate::Screen) {
    let Some(rail) = &screen.rail else { return };
    let Some(index) = rail.pointer.hovered() else {
        return;
    };

    screen
        .rail_actions
        .extend(crate::rail_actions::middle(rail, index));
}

fn activate_drawer(screen: &mut crate::Screen, keyboard: bool) {
    use crate::widgets::Kind;
    use stilra_panel_protocol::panel::wm_panel_v1::Origin;

    if !keyboard && let Some(hit) = screen.drawer_click {
        screen.activate_control(hit.index, Some(hit.zone));

        return;
    }

    let Some(rail) = &screen.rail else { return };

    let index = if keyboard {
        rail.focus.current()
    } else {
        rail.pointer.hovered()
    };
    let Some(index) = index else { return };

    let origin = match rail.widgets[index].kind {
        Kind::Clock => {
            screen.toggle_calendar();
            return;
        }
        Kind::Live(_) => {
            let detail = crate::popup::Detail::Live;
            screen.detail = (screen.detail != Some(detail)).then_some(detail);
            return;
        }
        Kind::Status(indicator) if indicator.icon != stilra_raster::IconKind::ChevronRight => {
            let Some(control) = crate::popup::Control::from_icon(indicator.icon) else {
                return;
            };

            let detail = crate::popup::Detail::Status(control);
            screen.detail = (screen.detail != Some(detail)).then_some(detail);
            return;
        }
        Kind::Status(_) => Origin::Status,
        Kind::Cell(_) | Kind::Dock(_) => {
            screen
                .rail_actions
                .extend(crate::rail_actions::primary(rail, index));
            return;
        }
        _ => return,
    };

    screen.set_drawer((screen.drawer != Some(origin)).then_some(origin));
}
