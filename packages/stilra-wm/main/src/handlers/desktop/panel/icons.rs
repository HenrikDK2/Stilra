use crate::state::State;
use std::sync::Arc;
use stilra_protocols::server::panel::wm_panel_v1::WmPanelV1;
use wayland_server::{DisplayHandle, Resource};
use wm_shell_model::panel::WindowIcon;
use wm_surface_model::icon::pixel_file;

pub(super) fn send_panel_icons(state: &State, client: &WmPanelV1) {
    if client.version() >= 8 {
        for (&window, icon) in &state.panel.icons {
            icon.send(client, window);
        }
    }
}

pub(crate) fn flush_panel_icons(state: &mut State, display: &DisplayHandle, windows_changed: bool) {
    let changed = std::mem::take(&mut state.panel.icons_dirty) || windows_changed;

    if !changed
        || !state
            .panel
            .clients
            .iter()
            .any(|client| client.version() >= 8)
    {
        return;
    }

    let clients = || {
        state
            .panel
            .clients
            .iter()
            .filter(|client| client.version() >= 8)
    };

    let eligible = |surface: &&crate::state::Surface| {
        surface.mapped
            && !surface.x.override_redirect
            && (surface.window.toplevel.is_some() || surface.x.window.is_some())
    };

    let icons = &mut state.panel.icons;

    icons.retain(|&window, _| {
        if state
            .surfaces
            .iter()
            .filter(eligible)
            .any(|surface| surface.id == window)
        {
            return true;
        }

        for client in clients() {
            client.window_icon_removed(window);
        }

        false
    });

    for surface in state.surfaces.iter().filter(eligible) {
        let app_id = surface.window.app_id.as_deref().unwrap_or_default();
        let icon = state.shell.icons.get(surface.id);
        let previous = icons
            .get(&surface.id)
            .filter(|entry| entry.generation == surface.map_generation);

        if previous.is_some_and(|entry| {
            entry.app_id == app_id
                && (surface.x.window.is_none() || entry.pid == surface.x.pid)
                && match (&entry.icon, icon) {
                    (Some(before), Some(now)) => Arc::ptr_eq(before, now),
                    (None, None) => true,
                    _ => false,
                }
        }) {
            continue;
        }

        let pid = if surface.x.window.is_some() {
            surface.x.pid
        } else {
            previous.map(|entry| entry.pid).unwrap_or_else(|| {
                surface
                    .window
                    .toplevel
                    .as_ref()
                    .and_then(Resource::client)
                    .and_then(|client| client.get_credentials(display).ok())
                    .and_then(|credentials| u32::try_from(credentials.pid).ok())
                    .unwrap_or_default()
            })
        };
        let entry = WindowIcon {
            generation: surface.map_generation,
            app_id: app_id.to_owned(),
            pid,
            icon: icon.cloned(),
            pixels: icon.and_then(|icon| pixel_file(icon)),
        };

        for client in clients() {
            entry.send(client, surface.id);
        }

        icons.insert(surface.id, entry);
    }
}
