#[cfg(test)]
pub use panel_session::desktop::WindowInfo;
pub use panel_session::desktop::{Desktop, show_output, wire};

use crate::State;
use stilra_wlclient::panel_protocol::panel::wm_panel_v1::{self as panel, WmPanelV1};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wire::{Group, Manager, Space, Window, WindowManager, group, manager, space, window};

impl Dispatch<WindowManager, ()> for State {
    wayland_client::event_created_child!(State, WindowManager, [0 => (Window, ())]);

    fn event(
        _: &mut Self,
        _: &WindowManager,
        _: <WindowManager as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<Window, ()> for State {
    fn event(
        state: &mut Self,
        handle: &Window,
        event: window::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let has_title_readers = state.screens.iter().any(|(_, screen)| {
            screen.previews.is_some()
                || screen
                    .app_menu
                    .as_ref()
                    .is_some_and(|menu| menu.key.is_some())
        });
        state
            .desktop
            .handle_window_event(handle, event, has_title_readers);
    }
}

impl Dispatch<Group, ()> for State {
    fn event(
        state: &mut Self,
        handle: &Group,
        event: group::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.desktop.handle_group_event(handle, event);
    }
}

impl Dispatch<Manager, ()> for State {
    wayland_client::event_created_child!(State, Manager, [0 => (Group, ()), 1 => (Space, ())]);

    fn event(
        state: &mut Self,
        _: &Manager,
        event: manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.desktop.handle_manager_event(event);
    }
}

impl Dispatch<Space, ()> for State {
    fn event(
        state: &mut Self,
        handle: &Space,
        event: space::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.desktop.handle_space_event(handle, event);
    }
}

impl State {
    fn finish_sketch(&mut self) {
        let screens = &mut self.screens;
        self.desktop.finish_sketch(|workspace| {
            for (_, screen) in screens.iter_mut() {
                if let Some(popup) = &mut screen.popup
                    && popup.detail == crate::dashboard::popup::Detail::Workspace(workspace)
                {
                    popup.dirty = true;
                }
            }
        });
    }

    fn show_panel(&mut self, origin: panel::Origin) {
        let focused = self
            .screens
            .outputs()
            .iter()
            .find(|output| !self.focused_output.is_empty() && output.name() == self.focused_output)
            .map(|output| output.id());
        let output = show_output(
            [
                focused,
                self.seat.keyboard_focus().map(|key| key.output),
                self.seat.pointer_focus().map(|key| key.output),
            ],
            || self.screens.iter().map(|(id, _)| id),
        );

        if let Some(screen) = output.and_then(|id| self.screens.get_mut(id)) {
            screen.show(origin);
        }
    }
}

impl Dispatch<WmPanelV1, ()> for State {
    fn event(
        state: &mut Self,
        object: &WmPanelV1,
        event: panel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        stilra_app::profiling::wire_milestone("panel-event", || {
            let category = match event {
                panel::Event::Workspace { .. } => 1,
                panel::Event::Window { .. } => 2,
                panel::Event::Urgent => 3,
                panel::Event::Done => 4,
                panel::Event::NotificationHold { .. } => 5,
                _ => 6,
            };
            [category, 0, 0, 0]
        });
        match state.desktop.handle_panel_event(event) {
            None => {}
            Some(panel::Event::FocusedOutput { name }) => state.focused_output = name,
            Some(panel::Event::PrimaryOutput { name }) => state.primary = name,
            Some(panel::Event::SessionActions { lock, power }) => {
                state.session_actions = crate::dashboard::drawer::Header {
                    lock: lock != 0,
                    power: power != 0,
                };
            }
            Some(panel::Event::Brightness { percent }) => {
                state.desktop.updates.brightness = true;
                state.color.brightness = u8::try_from(percent).ok();
            }
            Some(panel::Event::NightLight { on, .. }) => state.color.night_light = Some(on != 0),
            Some(panel::Event::NightLightSchedule { scheduled }) => {
                state.color.scheduled = scheduled != 0;
            }
            Some(panel::Event::Show {
                origin: wayland_client::WEnum::Value(origin),
            }) => state.show_panel(origin),
            Some(panel::Event::Done) => state.finish_sketch(),
            Some(event) => state.live.handle(object, event),
        }
    }
}

pub fn bind(
    state: &mut State,
    registry: &wayland_client::protocol::wl_registry::WlRegistry,
    name: u32,
    interface: &str,
    version: u32,
    queue: &QueueHandle<State>,
) {
    match interface {
        "ext_workspace_manager_v1" => {
            state
                .desktop
                .set_manager(registry.bind::<Manager, _, _>(name, 1, queue, ()));
        }
        "zwlr_foreign_toplevel_manager_v1" => {
            registry.bind::<WindowManager, _, _>(name, version.min(3), queue, ());
        }
        "wm_panel_v1" => {
            state.panel = Some(registry.bind::<WmPanelV1, _, _>(
                name,
                version.min(WmPanelV1::interface().version),
                queue,
                (),
            ));
        }
        _ => {}
    }
}

#[cfg(test)]
mod panel_tests;
