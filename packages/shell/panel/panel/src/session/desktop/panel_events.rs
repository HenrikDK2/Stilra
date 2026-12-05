//! `wm_panel_v1` events: layout sketches, urgency, the show request and capture state.

use super::*;

impl Dispatch<WmPanelV1, ()> for State {
    fn event(
        state: &mut Self,
        object: &WmPanelV1,
        event: panel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            panel::Event::NotificationHold { held } => state.notifications_held = held != 0,
            panel::Event::SessionActions { lock, power } => {
                state.session_actions = crate::drawer::Header {
                    lock: lock != 0,
                    power: power != 0,
                };
            }
            panel::Event::Brightness { percent } => {
                state.color.brightness = u8::try_from(percent).ok();
            }
            panel::Event::NightLight { on, .. } => state.color.night_light = Some(on != 0),
            panel::Event::NightLightSchedule { scheduled } => {
                state.color.scheduled = scheduled != 0;
            }
            panel::Event::KeyboardLayoutSwitchable { switchable } => {
                state.desktop.layout_switchable = switchable != 0;
            }
            panel::Event::KeyboardLayout { name, .. } => {
                let desktop = &mut state.desktop;
                let next = name
                    .as_deref()
                    .filter(|_| desktop.layout_switchable)
                    .map(crate::widgets::status::LayoutLabel::new);

                if desktop.layout != next {
                    desktop.layout = next;
                    desktop.layout_changed = true;
                }
            }
            panel::Event::Show {
                origin: wayland_client::WEnum::Value(origin),
            } => {
                let output = state
                    .seat
                    .keyboard_focus()
                    .or(state.seat.pointer_focus())
                    .map(|key| key.output)
                    .or_else(|| state.screens.iter().next().map(|(id, _)| id));
                if let Some(screen) = output.and_then(|id| state.screens.get_mut(id)) {
                    screen.show(origin);
                }
            }
            panel::Event::Workspace { workspace, mode } if (1..=10).contains(&workspace) => {
                let index = workspace as usize - 1;
                state.desktop.pending_workspace = index;
                state.desktop.pending_sketch[index].clear();
                state.desktop.pending_urgent[index].clear();
                state.desktop.changed_sketch[index] = true;
                state.desktop.pending_modes[workspace as usize - 1] =
                    mode == wayland_client::WEnum::Value(panel::Mode::Floating)
            }
            panel::Event::Window {
                x,
                y,
                width,
                height,
                app_id,
                ..
            } => {
                state.desktop.last_app = app_id;
                state.desktop.pending_sketch[state.desktop.pending_workspace].push(
                    stilra_ui::Rect::new(x as i32, y as i32, width as i32, height as i32),
                );
            }
            panel::Event::Urgent => {
                let desktop = &mut state.desktop;
                let app = std::mem::take(&mut desktop.last_app);

                desktop.pending_urgent[desktop.pending_workspace].push(app);
            }
            panel::Event::Done => {
                let desktop = &mut state.desktop;

                for (i, changed) in desktop.changed_sketch.iter_mut().enumerate() {
                    if !std::mem::take(changed) {
                        continue;
                    }

                    std::mem::swap(&mut desktop.pending_sketch[i], &mut desktop.sketch[i]);
                    std::mem::swap(&mut desktop.pending_urgent[i], &mut desktop.urgent[i]);

                    for (_, screen) in state.screens.iter_mut() {
                        if let Some(popup) = &mut screen.popup
                            && popup.detail == crate::popup::Detail::Workspace(i + 1)
                        {
                            popup.dirty = true;
                        }
                    }
                }

                state.desktop.modes = state.desktop.pending_modes;
                state.desktop.changed = true;
            }
            event => state.live.handle(object, event),
        }
    }
}
