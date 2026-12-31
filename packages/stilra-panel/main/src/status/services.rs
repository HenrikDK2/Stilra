use crate::dashboard::drawer::Command;

pub use panel_session::services::{Color, MEDIA, Services, TRAY};

mod events;
pub use events::ServiceEvents;

impl crate::State {
    pub(crate) fn apply_commands(&mut self, services: &mut Services) {
        self.apply_tray_commands(services);
        let mut changed = false;

        for (_, screen) in self.screens.iter_mut() {
            let mut focused_player = false;

            for command in screen.commands.drain(..) {
                if matches!(command, Command::FocusPlayer) {
                    if let Some(player) = services.media.players().active() {
                        focused_player |= self.desktop.focus_player(player.app_id(), &player.title);
                    }

                    continue;
                }

                let operation = command.operation();

                match services.command(self.panel.as_ref(), command) {
                    Ok(update) => changed |= update,
                    Err(error) => stilra_log::warn!(
                        "action",
                        operation = operation,
                        errno = error.raw_os_error(),
                        "panel control failed: {error}"
                    ),
                }
            }

            if focused_player {
                screen.close_drawer();
            }
        }

        if changed {
            self.update_status(services);
        }
    }
}
