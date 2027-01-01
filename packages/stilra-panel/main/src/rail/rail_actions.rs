//! What rail clicks do: queued by input, run with the desktop and the dock model.

use crate::{Content, State, rail::app_menu::MenuAction, rail::pin::Edit};
use panel_rail_tray::pin_watch::{report_off_loop, start_app};
pub use panel_rail_tray::rail_actions::{RailAction, primary};
use std::path::{Path, PathBuf};
use stilra_desktop::AppGroups;
use stilra_wlclient::panel_protocol::panel::wm_panel_v1::EVT_LAUNCH_STARTED_SINCE;
use wayland_client::Proxy;

impl State {
    /// Runs the queued rail actions of every screen. `config` is the config file that
    /// pinning rewrites.
    pub fn apply_rail_actions(&mut self, content: &mut Content, config: Option<&Path>) {
        let queued: Vec<(u32, RailAction)> = self
            .screens
            .iter_mut()
            .flat_map(|(output, screen)| {
                screen
                    .rail_actions
                    .drain(..)
                    .map(move |action| (output, action))
            })
            .collect();

        for (output, action) in queued {
            match action {
                RailAction::Workspace(number) => self.desktop.switch_workspace(number, output),
                RailAction::Launch(key) => {
                    self.launch_dock(output, &content.dock, &key, config.is_some());
                }
                RailAction::Activate(ids, origin) => {
                    self.desktop.cycle_app(&ids, true, origin);
                }
                RailAction::Cycle(ids, forward) => {
                    self.desktop.cycle_app(&ids, forward, None);
                }
                RailAction::StepWorkspace(forward) => {
                    self.desktop.step_workspace(forward, output);
                }
                RailAction::NextLayout => {
                    if let Some(panel) = &self.panel
                        && self.desktop.layout.is_some()
                    {
                        panel.next_keyboard_layout();
                    }
                }
                RailAction::OpenMenu { index, serial } => {
                    self.open_app_menu(output, index, serial, config.is_some())
                }
                RailAction::TraySettings {
                    index,
                    serial,
                    keyboard,
                } => {
                    if config.is_some() && content.config.tray {
                        self.open_tray_settings(output, index, serial, keyboard, content);
                    }
                }
                RailAction::Menu(action) => self.run_menu_action(output, action, content, config),
            }
        }
    }

    fn run_menu_action(
        &mut self,
        output: u32,
        action: MenuAction,
        content: &mut Content,
        config: Option<&Path>,
    ) {
        match action {
            MenuAction::NewWindow(key) | MenuAction::Launch(key) => {
                self.launch_dock(output, &content.dock, &key, config.is_some());
            }
            MenuAction::Window(handle) => self.desktop.activate_window(&handle),
            MenuAction::Minimize(handle) => handle.set_minimized(),
            MenuAction::PinImage(path, app_id) if config.is_some() => {
                self.prepare_menu_pin(output, path, app_id);
            }
            MenuAction::Pin(key) => {
                self.edit_pin(content, config, output, Edit::Insert { key, before: None });
            }
            MenuAction::Unpin(key) => {
                self.edit_pin(content, config, output, Edit::Remove(key));
            }
            MenuAction::PinImage(..) => {}
            MenuAction::CloseWindow(ids) => self.desktop.close_focused(&ids),
            MenuAction::QuitAll(ids) => self.desktop.close_app(&ids),
            MenuAction::Tray(_) => {}
            MenuAction::TrayEdit(edit) => self.edit_tray(content, config, edit),
            MenuAction::TrayPage(page) => {
                if let Some(screen) = self.screens.get_mut(output) {
                    screen.tray_settings_page(content, page);
                }
            }
        }
    }

    fn launch_dock(&mut self, output: u32, dock: &AppGroups, key: &str, writable: bool) {
        // A pin that cannot start opens its menu: why, and Unpin.
        if let Some(index) = self.screens.get_mut(output).and_then(|screen| {
            let rail = screen.rail.as_ref()?;
            let row = rail
                .plan
                .apps
                .iter()
                .position(|app| app.key == key && app.missing.is_some())?;
            Some(rail.dock_start() + row)
        }) {
            self.open_app_menu(output, index, self.seat.press_serial(), writable);
            return;
        }

        let Some(entry) = dock.entry(key) else {
            report_off_loop(key.to_owned(), "it is not installed");
            return;
        };

        // The dock queues launches on release. Activation must name the initiating press.
        let serial = self.seat.press_serial();
        let app_image = entry
            .launch(&[])
            .and_then(|launch| launch.app_image().map(Path::to_owned))
            .or_else(|| dock.app_image(key).map(Path::to_owned));

        if let (Some(activation), Some(seat)) = (&self.activation, self.seat.wl_seat())
            && serial != 0
        {
            let app_id = entry.id.clone();
            let local = self
                .panel
                .as_ref()
                .is_none_or(|panel| panel.version() < EVT_LAUNCH_STARTED_SINCE);
            let feedback = self.dock_launch_feedback(local, app_image.clone());
            activation.request_with_app_image(
                seat,
                serial,
                None,
                (&app_id, app_image.as_deref()),
                move |_, token| start_app(entry, Some(token.to_owned()), feedback),
            );
        } else {
            start_app(entry, None, self.dock_launch_feedback(true, app_image));
        }
    }

    fn dock_launch_feedback(
        &self,
        local: bool,
        app_image: Option<PathBuf>,
    ) -> impl FnOnce(&str) + Send + 'static {
        let mailbox = local.then(|| self.dock_launches.clone());
        let first_window = self.desktop.next_window_sequence();

        move |app_id| {
            if let Some(mailbox) = mailbox
                && let Err(error) = mailbox.send((app_id.to_owned(), first_window, app_image))
            {
                stilra_log::warn!("app", "panel: dock launch feedback: {error}");
            }
        }
    }
}
