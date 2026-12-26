//! Which applications run, for the list of the sound card.
//!
//! Windows, tray items and media players are what the panel knows anyway. They are put
//! together only while the list shows.

use crate::{Content, State, session::desktop::Desktop, status::services::Services};
use panel_media::Running;
use stilra_desktop::AppGroups;

impl State {
    /// Consume the desktop change only on the first pass, before painting.
    pub(crate) fn sync_desktop_sound_apps(&mut self, content: &mut Content) {
        self.sound_apps_stale |= self.desktop.changed;
        self.sync_sound_apps(content);
    }

    /// Opens, refreshes or closes the application list to match what the screens show.
    pub(crate) fn sync_sound_apps(&mut self, content: &mut Content) {
        let open = self
            .screens
            .iter()
            .any(|(_, screen)| screen.options.lists_applications());
        let held = self
            .screens
            .iter()
            .any(|(_, screen)| screen.drawer_input.card_drag.is_some());
        let media = &mut content.services.media;
        if !held {
            media.send_app_levels();
        }
        let opened = open && !media.apps().open();
        media.show_apps(open);

        if !needs_refresh(open, opened, &mut self.sound_apps_stale) {
            return;
        }

        let running = running(&self.desktop, &content.services, &mut content.dock);

        if content.services.media.set_running(running) {
            for (_, screen) in self.screens.iter_mut() {
                screen.options.refresh_rows = true;
            }
        }
    }
}

/// Everything with a window, a media player or a tray item, one entry per application.
fn running(desktop: &Desktop, services: &Services, dock: &mut AppGroups) -> Vec<Running> {
    let mut list = List(vec![]);

    for id in desktop.app_ids() {
        let app = list.app(dock, id);
        app.pids.extend(desktop.window_icons.processes(id));
    }

    for player in services.media.players().all() {
        let id = player.app_id();
        if !id.is_empty() {
            list.app(dock, id.trim_end_matches(".desktop")).plays = true;
        }
    }

    for item in services.tray.iter().flat_map(stilra_tray::Tray::items) {
        // Some items carry a number or a theme icon instead of their app.
        let id = [&item.id, &item.icon.name]
            .into_iter()
            .find(|id| dock.is_installed(id));
        if let Some(id) = id {
            list.app(dock, id);
        }
    }

    list.0
}

struct List(Vec<Running>);

impl List {
    /// The entry of the app that `id` resolves to.
    fn app(&mut self, dock: &mut AppGroups, id: &str) -> &mut Running {
        let details = dock.details(id);
        let place = self.0.iter().position(|app| app.key == details.key);
        let place = place.unwrap_or_else(|| {
            let names = [Some(details.name.clone()), details.class, details.program];
            self.0.push(Running {
                names: names
                    .into_iter()
                    .flatten()
                    .chain([details.key.clone()])
                    .collect(),
                key: details.key,
                label: details.name,
                pids: vec![],
                plays: details.plays_sound,
                hosts: details.terminal,
            });
            self.0.len() - 1
        });
        let app = &mut self.0[place];

        if !app.names.iter().any(|name| name == id) {
            app.names.push(id.to_owned());
        }

        app
    }
}

#[cfg(test)]
mod tests;

fn needs_refresh(open: bool, opened: bool, stale: &mut bool) -> bool {
    let changed = std::mem::take(stale);
    open && (opened || changed)
}

#[test]
fn one_refresh_over_two_passes_for_one_desktop_change() {
    let mut stale = true;
    let updates = (0..2)
        .filter(|_| needs_refresh(true, false, &mut stale))
        .count();
    assert_eq!(updates, 1);
    assert!(needs_refresh(true, true, &mut stale));
    stale = true;
    assert!(!needs_refresh(false, false, &mut stale));
    assert!(!stale);
}
