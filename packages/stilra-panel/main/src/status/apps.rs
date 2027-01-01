//! Which applications run, for the list of the sound card.

use crate::{Content, State};
use panel_session::apps::{needs_refresh, running};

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
