use crate::{State, dashboard::popup::Detail};
use rail::activate_rail;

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
        self.copy_property(key.output);
        if !matches!(event, PointerEvent::Leave) {
            self.update_pointer_cursor(key);
        }
    }

    fn key_event(&mut self, key: SurfaceKey, event: KeyEvent) {
        if self.zerotier_key(key, event) || self.field_clipboard_key(key, event) {
            return;
        }

        if let Some(screen) = self.screens.get_mut(key.output)
            && screen.detail == Some(Detail::Live)
            && self.live.key(event)
        {
            if let Some(popup) = &mut screen.popup {
                popup.dirty = true;
            }

            return;
        }

        if let Some(screen) = self.screens.get_mut(key.output)
            && !screen.preview_key(event.key, &self.desktop)
        {
            keyboard::press(screen, event, self.seat.serial());
            self.copy_property(key.output);
        }
    }

    fn keyboard_leave(&mut self, key: SurfaceKey) {
        if key.popup
            && let Some(screen) = self.screens.get_mut(key.output)
            && let Some(command) = screen.zerotier.view.finish_rename(true)
        {
            self.zerotier.send(command);
        }
        if let Some(screen) = self.screens.get_mut(key.output) {
            if let Some((_, edit)) = &mut screen.options.reply {
                edit.stop_caret();
            }

            if std::mem::take(&mut screen.options.reply_focused) {
                screen.damage_detail();
            }

            if !key.popup
                && screen
                    .app_menu
                    .as_ref()
                    .is_some_and(|menu| menu.is_tray_settings() && menu.restore_focus)
            {
                screen.close_app_menu();
            }

            screen.lose_keyboard();
        }
    }
}

impl State {
    fn clear_pointer(&mut self, key: SurfaceKey) {
        if let Some(screen) = self.screens.get_mut(key.output) {
            screen.end_slider_drag();
            screen.cancel_tray_press();
            screen.hover_rail(None);
            screen.hover_drawer(None);
            screen.hover_card(None);
        }
    }

    fn dispatch_pointer(&mut self, key: SurfaceKey, event: PointerEvent) {
        let origin = self.dock_origin(key, event);
        if self.zerotier_pointer(key, event) {
            return;
        }
        if matches!(event, PointerEvent::Leave) {
            self.clear_pointer(key);
        }

        if key.popup
            && let Some(screen) = self.screens.get_mut(key.output)
            && screen.preview_pointer(event, &self.desktop)
        {
            return;
        }

        let slider_grab = self.screens.get_mut(key.output).is_some_and(|screen| {
            screen.playback.drag.is_some()
                || screen.drawer_input.slider_drag.is_some()
                || screen.drawer_input.card_drag.is_some()
        });

        if !slider_grab && self.field_pointer(key, event) {
            return;
        }

        if self.rail_pointer(key, event) {
            return;
        }

        let rail_action = match event {
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed,
                x,
                y,
            } if !key.popup => self
                .screens
                .get_mut(key.output)
                .and_then(|screen| screen.rail_button(x.floor() as i32, y.floor() as i32, pressed)),
            _ => None,
        };

        if !key.popup && self.dock_press(key.output, event, rail_action, origin) {
            return;
        }

        if let Some(index) = rail_action
            && let Some(screen) = self.screens.get_mut(key.output)
        {
            screen.focus_rail(None);
            activate_rail(screen, Some(index), origin);
            return;
        }

        match event {
            PointerEvent::Enter { x, y } | PointerEvent::Move { x, y } => self.hover(Some((x, y))),
            PointerEvent::Leave => self.hover(None),
            PointerEvent::Button {
                button: BUTTON_MIDDLE,
                pressed: true,
                ..
            } if !key.popup => {
                if let Some(screen) = self.screens.get_mut(key.output) {
                    middle_click(screen);
                }
            }
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed,
                x,
                y,
            } => {
                let Some(screen) = self.screens.get_mut(key.output) else {
                    return;
                };

                if key.popup {
                    screen.popup_button(&mut self.live, x, y, pressed);
                    return;
                }

                let ended = !pressed
                    && (screen.release_media(x as i32, y as i32) || screen.end_slider_drag());
                self.hover(Some((x, y)));

                if !ended && let Some(screen) = self.screens.get_mut(key.output) {
                    screen.drawer_button(pressed);
                }
            }
            PointerEvent::Button {
                button: BUTTON_RIGHT,
                pressed: true,
                ..
            } => self.secondary_click(key),
            PointerEvent::Scroll { .. } => self.scroll(key, event),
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
                let hit = screen
                    .calendar
                    .hit(popup.bounds(), popup.revealed_position(position));
                popup.dirty |= screen
                    .calendar
                    .pointer
                    .track(hit.action(), stilra_wlclient::monotonic_ns());

                return;
            }

            if popup && let Some(popup) = screen.popup.as_mut().filter(|p| p.detail == Detail::Live)
            {
                let body = popup.bounds();
                let at = position.and_then(|(x, y)| {
                    let (x, y) = (x as i32, y as i32);
                    popup
                        .visible_bounds()
                        .contains(x, y)
                        .then_some((x - body.x, y - body.y))
                });

                if self.live.point(at) {
                    popup.dirty = true;
                }

                return;
            }

            if popup {
                return;
            }

            if position.is_some_and(|(x, _)| screen.drag_media(x as i32)) {
                return;
            }

            if let (Some((index, last)), Some((x, _))) = (screen.drawer_input.slider_drag, position)
            {
                let track = screen.drawer_layout().slider_track(index);
                let percent = Slider::percent_at(track, x as i32);

                if percent != last {
                    screen.drawer_input.slider_drag = Some((index, percent));
                    screen
                        .commands
                        .push(crate::dashboard::drawer::Command::Level(
                            crate::dashboard::drawer::CONTROLS[index],
                            percent,
                        ));
                }

                return;
            }

            if position.is_some_and(|(x, _)| screen.drag_card(x as i32)) {
                return;
            }

            if screen.hover_card(position) {
                screen.hover_drawer(None);
                screen.hover_rail(None);
                return;
            }

            let hit = position.and_then(|(x, y)| screen.drawer_hit(x as i32, y as i32));
            screen.hover_drawer(hit);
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
                || matches!(
                    screen.detail,
                    Some(Detail::Calendar | Detail::Live | Detail::ZeroTier)
                )
            {
                return;
            }

            if workspace.is_some()
                || matches!(
                    screen.detail,
                    Some(crate::dashboard::popup::Detail::Workspace(_))
                )
            {
                screen.detail = workspace.map(crate::dashboard::popup::Detail::Workspace);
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
        .extend(crate::rail::rail_actions::middle(rail, index));
}
