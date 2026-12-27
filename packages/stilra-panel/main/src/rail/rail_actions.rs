//! What rail clicks do: queued by input, run with the desktop and the dock model.

use crate::{Content, State, rail::app_menu::MenuAction, rail::pin::Edit, rail::widgets::Kind};
use std::path::{Path, PathBuf};
use stilra_desktop::{AppGroups, Launch};
use stilra_sys::event::Signals;
use stilra_wlclient::panel_protocol::panel::wm_panel_v1::EVT_LAUNCH_STARTED_SINCE;
use wayland_client::Proxy;

pub enum RailAction {
    /// Go to workspace 1..=10.
    Workspace(usize),
    /// Start the installed app with this desktop file ID.
    Launch(String),
    /// Focus an app's window (the next one when it already has focus).
    Activate(Vec<String>, Option<u64>),
    /// Focus the next (`true`) or previous window of an app, wrapping.
    Cycle(Vec<String>, bool),
    /// Go to the next (`true`) or previous shown workspace.
    StepWorkspace(bool),
    NextLayout,
    /// Open the context menu of the app tile at this widget index.
    OpenMenu {
        index: usize,
        serial: u32,
    },
    Menu(MenuAction),
    TraySettings {
        index: usize,
        serial: u32,
        keyboard: bool,
    },
}

/// The action of a primary click (or Enter) on rail widget `index`; `None` for controls
/// without one.
pub fn primary(
    rail: &crate::rail::widgets::Rail,
    index: usize,
    origin: Option<u64>,
) -> Option<RailAction> {
    match rail.widgets[index].kind {
        Kind::Cell(_) => rail.workspace_at(index).map(RailAction::Workspace),
        Kind::Dock(windows) => {
            let app = rail.app_at(index)?;

            if windows.count > 0 {
                Some(RailAction::Activate(app.ids.clone(), origin))
            } else {
                app.installed.then(|| RailAction::Launch(app.key.clone()))
            }
        }
        _ => None,
    }
}

/// The action of a middle click on widget `index`: another window of the app.
pub fn middle(rail: &crate::rail::widgets::Rail, index: usize) -> Option<RailAction> {
    let app = rail.app_at(index)?;

    app.installed.then(|| RailAction::Launch(app.key.clone()))
}

impl State {
    /// Runs the queued rail actions of every screen. `config` is the config file that
    /// pinning rewrites.
    pub fn apply_rail_actions(
        &mut self,
        content: &mut Content,
        config: Option<&Path>,
        signals: &Signals,
    ) {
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
                    self.launch_dock(&content.dock, &key, signals);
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
                RailAction::Menu(action) => {
                    self.run_menu_action(output, action, content, config, signals)
                }
            }
        }
    }

    fn run_menu_action(
        &mut self,
        output: u32,
        action: MenuAction,
        content: &mut Content,
        config: Option<&Path>,
        signals: &Signals,
    ) {
        match action {
            MenuAction::NewWindow(key) | MenuAction::Launch(key) => {
                self.launch_dock(&content.dock, &key, signals);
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

    fn launch_dock(&self, dock: &AppGroups, key: &str, signals: &Signals) {
        let Some(mut launch) = dock.launch(key) else {
            return;
        };

        signals.restore_in_child(launch.command_mut());

        // The dock queues launches on release. Activation must name the initiating press.
        let serial = self.seat.press_serial();
        let app_image = launch.app_image().map(Path::to_owned);

        if let (Some(activation), Some(seat)) = (&self.activation, self.seat.wl_seat())
            && serial != 0
        {
            let app_id = launch.id().to_owned();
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
                move |_, token| start(launch.activation_token(token), feedback),
            );
        } else {
            start(launch, self.dock_launch_feedback(true, app_image));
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
            if let Some(mailbox) = mailbox {
                let _ = mailbox.send((app_id.to_owned(), first_window, app_image));
            }
        }
    }
}

fn start(launch: Launch, started: impl FnOnce(&str) + Send + 'static) {
    if let Err(error) = launch.spawn_independent_background(started) {
        stilra_log::warn!("app", "panel: launch: {error}");
    }
}
