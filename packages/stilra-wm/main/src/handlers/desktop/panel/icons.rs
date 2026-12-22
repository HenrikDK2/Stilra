use super::{State, WmPanelV1};
use crate::handlers::toplevel_icon::ToplevelIcon;
use std::{fs::File, io::Write, os::fd::AsFd, sync::Arc};
use wayland_server::{DisplayHandle, Resource};

pub(super) struct WindowIcon {
    generation: u64,
    app_id: String,
    pid: u32,
    icon: Option<Arc<ToplevelIcon>>,
    pixels: Option<(u32, File)>,
}

impl WindowIcon {
    fn send(&self, client: &WmPanelV1, window: u32) {
        let name = self.icon.as_ref().and_then(|icon| icon.name.clone());
        client.window_icon(
            window,
            self.app_id.clone(),
            self.pid,
            name.unwrap_or_default(),
        );

        if let Some((side, pixels)) = &self.pixels {
            client.window_icon_pixels(window, *side, pixels.as_fd());
        }
    }
}

fn pixel_file(icon: &ToplevelIcon) -> Option<(u32, File)> {
    let image = icon
        .images
        .iter()
        .min_by_key(|image| (image.size.abs_diff(64), image.scale.abs_diff(2)))?;
    let mut file = stilra_sys::memory::anonymous_file().ok()?;
    let bytes: Vec<_> = image
        .pixels
        .iter()
        .flat_map(|pixel| pixel.to_ne_bytes())
        .collect();
    file.write_all(&bytes).ok()?;
    stilra_sys::memory::seal(&file).ok()?;

    Some((image.size as u32, file))
}

impl State {
    pub(super) fn send_panel_icons(&self, client: &WmPanelV1) {
        if client.version() >= 8 {
            for (&window, icon) in &self.panel.icons {
                icon.send(client, window);
            }
        }
    }

    pub(crate) fn flush_panel_icons(&mut self, display: &DisplayHandle, windows_changed: bool) {
        let changed = std::mem::take(&mut self.panel.icons_dirty) || windows_changed;

        if !changed
            || !self
                .panel
                .clients
                .iter()
                .any(|client| client.version() >= 8)
        {
            return;
        }

        let clients = || {
            self.panel
                .clients
                .iter()
                .filter(|client| client.version() >= 8)
        };

        let eligible = |surface: &&crate::state::Surface| {
            surface.mapped
                && !surface.x.override_redirect
                && (surface.window.toplevel.is_some() || surface.x.window.is_some())
        };

        let icons = &mut self.panel.icons;

        icons.retain(|&window, _| {
            if self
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

        for surface in self.surfaces.iter().filter(eligible) {
            let app_id = surface.window.app_id.as_deref().unwrap_or_default();
            let icon = self.shell.icons.get(surface.id);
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
}
