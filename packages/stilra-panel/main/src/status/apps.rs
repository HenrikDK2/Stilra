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

#[cfg(test)]
#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn desktop_change_is_consumed_before_second_sync() {
    use crate::tests::wayland::{OUTPUT, Panel};
    let mut panel = Panel::new();
    let mut content = crate::Content::isolated();
    let state = &mut panel.state;
    let screen = state.screens.get_mut(OUTPUT).unwrap();
    screen.options.control = Some(crate::dashboard::popup::Control::Volume);
    screen.audio_tab(true);
    state.sync_sound_apps(&mut content);
    assert!(content.services.media.apps().open());

    let extra = vec![panel_media::Running {
        key: "player".into(),
        label: "Player".into(),
        plays: true,
        ..Default::default()
    }];
    content.services.media.set_running(extra.clone());
    assert_eq!(content.services.media.apps().rows().len(), 1);
    state.desktop.changed = true;
    state.sync_desktop_sound_apps(&mut content);
    assert!(content.services.media.apps().rows().is_empty());
    content.services.media.set_running(extra);
    state.sync_sound_apps(&mut content);
    assert_eq!(content.services.media.apps().rows().len(), 1);
}
