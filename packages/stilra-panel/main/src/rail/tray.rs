//! Tray State-level coordination (per-screen logic lives in `panel-render`).

use crate::{Content, State, config, dashboard::popup::Detail};
pub use panel_rail_tray::tray::*;
use std::path::Path;
use stilra_tray::Tray;

impl State {
    pub(crate) fn sync_tray(&mut self, content: &Content) {
        for (_, screen) in self.screens.iter_mut() {
            screen.layout_tray(content);
            screen.refresh_tray(content.services.tray.as_ref());
        }
    }

    pub(crate) fn prune_tray_menu(&self, tray: Option<&mut Tray>) {
        if let Some(tray) = tray
            && let Some(id) = tray.menu_item()
            && !self.screens.iter().any(|(_, screen)| {
                matches!(screen.detail, Some(Detail::AppMenu(_)))
                    && screen
                        .app_menu
                        .as_ref()
                        .and_then(|menu| menu.tray.as_ref())
                        .is_some_and(|(item, _)| *item == id)
            })
        {
            tray.close_menu();
        }
    }

    pub(crate) fn edit_tray(
        &mut self,
        content: &mut Content,
        path: Option<&Path>,
        edit: preferences::Edit,
    ) {
        let Some(path) = path else { return };
        if preferences::edit_tray_config(path, content.services.tray.as_ref(), edit) {
            self.apply_config(content, config::load(Some(path)));
            self.sync_tray(content);
        }
    }

    pub(crate) fn open_tray_settings(
        &mut self,
        output: u32,
        index: usize,
        serial: u32,
        keyboard: bool,
        content: &Content,
    ) {
        if !has_entries(content.services.tray.as_ref(), &content.config) {
            return;
        }

        let Some(screen) = self
            .screens
            .get_mut(output)
            .filter(|screen| screen.is_clock(index))
        else {
            return;
        };

        let grab = self.seat.wl_seat().cloned().map(|seat| (seat, serial));
        let menu = settings::build_menu(
            index,
            content.services.tray.as_ref(),
            &content.config,
            grab,
            keyboard,
        );
        screen.set_drawer(None);
        screen.tip_hovered(None);
        screen.app_menu = Some(menu);
        screen.detail = Some(Detail::AppMenu(index));
    }

    pub(crate) fn apply_tray_commands(&mut self, services: &mut crate::status::services::Services) {
        let focus = self.activation.as_ref().zip(self.seat.wl_seat());

        for (output, screen) in self.screens.iter_mut() {
            let commands = std::mem::take(&mut screen.tray.commands);
            let Some(tray) = &mut services.tray else {
                continue;
            };

            for command in commands {
                let command = match focus {
                    Some(focus) => ask_for_token(screen, tray, output, focus, command),
                    None => Some(command),
                };

                if let Some(command) = command
                    && let Err(error) = screen.tray_command(tray, self.seat.wl_seat(), command)
                {
                    stilra_log::warn!("action", "tray command failed: {error}");
                    services.tray = None;
                    screen.close_app_menu();
                    break;
                }
            }
        }
    }
}

fn ask_for_token(
    screen: &mut crate::Screen,
    tray: &Tray,
    output: u32,
    (activation, seat): (
        &stilra_wlclient::activation::Activation<State>,
        &wayland_client::protocol::wl_seat::WlSeat,
    ),
    command: Command,
) -> Option<Command> {
    if !screen.tray.needs_activation_token(tray, &command) {
        return Some(command);
    }
    let Command::Button { click, .. } = command else {
        return Some(command);
    };

    screen.tray.input.click = None;
    activation.request_focus(seat, click.serial, move |state: &mut State, token| {
        if let Some(screen) = state.screens.get_mut(output) {
            screen
                .tray
                .commands
                .push(Command::Activate(click, Some(token.to_owned())));
        }
    });
    None
}
