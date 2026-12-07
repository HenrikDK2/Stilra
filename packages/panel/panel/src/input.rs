use crate::{
    State,
    popup::{Control, Detail},
};

use stilra_ui::widgets::Slider;
use stilra_wlclient::{
    BUTTON_LEFT, BUTTON_MIDDLE, BUTTON_RIGHT, KeyEvent, PointerEvent, Seat, SeatHandler,
    wayland_client::protocol::wl_surface::WlSurface,
};

mod cursor;
mod field;
pub(crate) mod keyboard;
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
        self.screens.iter().find_map(|(output, screen)| {
            let popup = screen
                .popup
                .as_ref()
                .is_some_and(|popup| popup.surface == *surface);

            (popup || screen.surface.as_ref() == Some(surface))
                .then_some(SurfaceKey { output, popup })
        })
    }

    fn pointer_event(&mut self, key: SurfaceKey, event: PointerEvent) {
        self.dispatch_pointer(key, event);
        self.update_pointer_cursor(key, event);
    }

    fn key_event(&mut self, key: SurfaceKey, event: KeyEvent) {
        if self.field_clipboard_key(key, event) {
            return;
        }

        if let Some(screen) = self.screens.get_mut(key.output)
            && !screen.preview_key(event.key, &self.desktop)
        {
            keyboard::press(screen, event, self.seat.serial());
        }
    }

    fn keyboard_leave(&mut self, key: SurfaceKey) {
        if let Some(screen) = self.screens.get_mut(key.output) {
            if let Some((_, edit)) = &mut screen.options.reply {
                edit.stop_caret();
            }

            if std::mem::take(&mut screen.options.reply_focused) {
                screen.damage_detail();
            }

            screen.lose_keyboard();
        }
    }
}

impl State {
    fn dispatch_pointer(&mut self, key: SurfaceKey, event: PointerEvent) {
        if matches!(event, PointerEvent::Leave)
            && let Some(screen) = self.screens.get_mut(key.output)
        {
            screen.slider_drag = None;
            screen.press_indicator(None);
        }

        if key.popup
            && let Some(screen) = self.screens.get_mut(key.output)
            && screen.preview_pointer(event, &self.desktop)
        {
            return;
        }

        if self.field_pointer(key, event) {
            return;
        }

        if self.rail_pointer(key, event) {
            return;
        }

        if !key.popup && self.dock_press(key.output, event) {
            return;
        }

        match event {
            PointerEvent::Enter { x, y } | PointerEvent::Move { x, y } => self.hover(Some((x, y))),
            PointerEvent::Leave => self.hover(None),
            PointerEvent::Button {
                button: button @ (BUTTON_LEFT | BUTTON_MIDDLE),
                pressed,
                x,
                y,
            } => {
                let Some(screen) = self.screens.get_mut(key.output) else {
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
                    popup.dirty |= screen.calendar.click(screen.calendar.hover);

                    return;
                }

                if let Some(hit) = screen.card_hit.filter(|_| !key.popup) {
                    screen.click_card(hit);
                } else if !key.popup {
                    activate_drawer(screen, Some((x.floor() as i32, y.floor() as i32)));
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

    fn pointer_output(&self) -> Option<u32> {
        self.seat.pointer_focus().map(|key| key.output)
    }

    fn pointer_popup(&self) -> bool {
        self.seat.pointer_focus().is_some_and(|key| key.popup)
    }

    pub(crate) fn hover(&mut self, position: Option<(f64, f64)>) {
        let popup = self.pointer_popup();

        if let Some(screen) = self
            .pointer_output()
            .and_then(|id| self.screens.get_mut(id))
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
                    geometry.target_at(x as i32, y as i32, screen.calendar.month.away())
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

            if popup {
                return;
            }

            if screen.hover_card(position) {
                screen.drawer_click = None;
                screen.hover_drawer(None);
                return;
            }

            if let (Some((index, last)), Some((x, _))) = (screen.slider_drag, position) {
                let control = crate::drawer::CONTROLS[index];
                let row = screen.drawer_layout().controls[index];
                let track = Slider::control_track(row, crate::drawer::has_chevron(control));
                let percent = Slider::percent_at(track, x as i32);

                if percent != last {
                    screen.slider_drag = Some((index, percent));
                    screen.commands.push(crate::drawer::Command::Level(
                        crate::drawer::CONTROLS[index],
                        percent,
                    ));
                }

                return;
            }

            screen.drawer_click = position.and_then(|(x, y)| screen.drawer_hit(x as i32, y as i32));
            screen.hover_drawer(screen.drawer_click.map(|hit| hit.index));
            let index = position.and_then(|(x, y)| {
                screen
                    .rail
                    .as_ref()?
                    .hit(x.floor() as i32, y.floor() as i32)
            });
            screen.hover_rail(index);

            if screen.keep_preview_on_rail(index) {
                return;
            }

            screen.tip_hovered(index);

            let workspace = index
                .zip(screen.rail.as_ref())
                .and_then(|(index, rail)| rail.workspace_at(index));

            if screen.drawer.is_some()
                || screen.app_menu.is_some()
                || matches!(screen.detail, Some(Detail::Calendar | Detail::Live))
            {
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

fn activate_drawer(screen: &mut crate::Screen, pointer: Option<(i32, i32)>) {
    use crate::drawer::View;
    use crate::widgets::Kind;

    if pointer.is_some()
        && let Some(hit) = screen.drawer_click
    {
        screen.activate_control(hit.index, Some(hit.zone));

        return;
    }

    let Some(rail) = &screen.rail else { return };

    // A rail rebuild can clear hover without moving the pointer.
    let index = match pointer {
        Some((x, y)) => rail.hit(x, y),
        None => rail.focus.current(),
    };

    let Some(index) = index else { return };

    let view = match rail.widgets[index].kind {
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
            if let Some(control) = Control::from_icon(indicator.icon) {
                screen.open_from_rail(control);
            }

            return;
        }
        Kind::Status(_) => View::Dashboard,
        Kind::Layout(_) => {
            screen
                .rail_actions
                .push(crate::rail_actions::RailAction::NextLayout);
            return;
        }
        Kind::Cell(_) | Kind::Dock(_) => {
            screen
                .rail_actions
                .extend(crate::rail_actions::primary(rail, index));
            return;
        }
        _ => return,
    };

    if screen.drawer == Some(view) {
        screen.close_drawer();
    } else {
        screen.set_drawer(Some(view));
    }
}
