use std::{path::PathBuf, sync::Arc};

use files_app_state::{App, Host};
use files_ops::{
    apps::Choices,
    lanes::Priority,
    loader::{ApplicationIntent, FileAction, Task},
};
use stilra_app::ui::widgets::{Menu, MenuAction};
use stilra_desktop_entries::{DesktopEntry, Launch};

use super::{
    menu::{MenuKind, commands::ExtractAction, new_popup_menu, submenu::MenuSubmenuImpl},
    ops_ui::{dialog::confirm::DialogConfirmImpl, extract::ExtractImpl},
    viewer::ViewerImpl,
};

pub trait OpenWithImpl {
    fn paint_menus(&mut self) -> Result<(), stilra_app::wl::Error>;
    fn menu_deadline(&mut self, now: u64) -> Option<u64>;
    fn open_with_default(&mut self, path: PathBuf, action: FileAction);
    fn load_choices(&mut self, token: u64, path: PathBuf, intent: ApplicationIntent) -> bool;
    fn choices_loaded(
        &mut self,
        token: u64,
        path: PathBuf,
        intent: ApplicationIntent,
        choices: Choices,
    );
    fn show_application_chooser(&mut self, path: PathBuf, choices: Arc<Choices>);
    fn choose_application(&mut self, action: MenuAction) -> bool;
    fn launch_file(&mut self, app: &DesktopEntry, path: &std::path::Path);
    fn launch_application(
        &mut self,
        id: &str,
        terminal: bool,
        argv: Vec<std::ffi::OsString>,
        directory: Option<PathBuf>,
    );
}

impl<D: Host> OpenWithImpl for App<D> {
    fn paint_menus(&mut self) -> Result<(), stilra_app::wl::Error> {
        if let Some(menu) = self.menu.as_mut() {
            if self.menu_icons.has_pending() && self.menu_icons.load_next().is_some() {
                menu.damage_menu();
            }

            menu.paint(
                &self.window,
                &mut self.text,
                &self.settings,
                &mut self.menu_icons,
            )?;
        }

        Ok(())
    }

    /// Next menu wake-up: pending icons, or a due submenu hover decision.
    fn menu_deadline(&mut self, now: u64) -> Option<u64> {
        let icons = (self.menu.is_some() && self.menu_icons.has_pending()).then_some(now);

        icons.into_iter().chain(self.submenu_deadline(now)).min()
    }

    fn open_with_default(&mut self, path: PathBuf, action: FileAction) {
        let intent = match action {
            FileAction::Launcher(entry) => return self.open_launcher(entry),
            FileAction::Run { .. } => return self.confirm_run(path),
            FileAction::Extract(stamp) => ApplicationIntent::OpenArchive(stamp),
            FileAction::OpenWith => ApplicationIntent::Open,
            FileAction::Document(launch) => return self.launch(*launch),
            FileAction::Refused(reason) => return self.report(reason),
            FileAction::ArchiveOnly(_) => return,
        };

        self.load_choices(self.row_generation(), path, intent);
    }

    fn load_choices(&mut self, token: u64, path: PathBuf, intent: ApplicationIntent) -> bool {
        let queued = self.lanes.load(
            token,
            None,
            Priority::Visible,
            Task::Applications(path, intent, self.settings.editor.clone()),
        );

        if !queued {
            self.report("Application lookup queue is full".to_owned());
        }

        queued
    }

    fn choices_loaded(
        &mut self,
        token: u64,
        path: PathBuf,
        intent: ApplicationIntent,
        choices: Choices,
    ) {
        if !matches!(intent, ApplicationIntent::Menu) {
            if token != self.row_generation() {
                return;
            }

            if let Some(app) = &choices.default {
                self.launch_file(app, &path);
            } else if let ApplicationIntent::OpenArchive(stamp) = intent {
                self.begin_extract(path, ExtractAction::Here(stamp));
            } else if !matches!(intent, ApplicationIntent::Open)
                || !choices.handlers.iter().any(|app| app.id == "image-viewer")
                || !self.show_viewer(&path)
            {
                if let Some(app) = &choices.fallback {
                    self.launch_file(app, &path);
                } else {
                    self.show_application_chooser(path, Arc::new(choices));
                }
            }
        } else if let Some(request) = self.pending_menu.take_if(|request| request.token == token)
            && request.generation == self.navigation.generation
        {
            if let Some(app) = &choices.default {
                self.trace
                    .emit(format_args!("files-menu-default app={}", app.id));
            }

            self.menu_serial = Some(request.serial);
            self.menu = Some(new_popup_menu(
                self,
                request.kind,
                request.at,
                Some(path),
                Some(Arc::new(choices)),
            ));
        }
    }

    fn show_application_chooser(&mut self, path: PathBuf, choices: Arc<Choices>) {
        self.hide_menu();
        let mut popup = new_popup_menu(
            self,
            MenuKind::OpenWith,
            self.input.position(),
            Some(path),
            Some(choices.clone()),
        );
        popup.open_with.choices = Some(choices);
        popup.open_with.filter();
        *popup.stack.view() = Menu::default().frosted();
        self.menu = Some(popup);
    }

    fn choose_application(&mut self, action: MenuAction) -> bool {
        let Some(popup) = self
            .menu
            .as_mut()
            .filter(|popup| matches!(popup.data.kind, MenuKind::OpenWith))
        else {
            return false;
        };

        if action == MenuAction::Close {
            self.menu = None;
            return true;
        }

        let choice = popup.open_with.choose(action);

        if let Some((app, default)) = choice
            && let Some(path) = popup.data.target.take()
        {
            self.menu = None;

            if let Some(mime) = default
                && !self.lanes.set_default(mime, app.clone())
            {
                self.report("Default application queue is full".to_owned());
            }

            self.launch_file(&app, &path);
        }

        true
    }

    fn launch_file(&mut self, app: &DesktopEntry, path: &std::path::Path) {
        let Some(argv) = app.file_command(path) else {
            self.report("The application has no launch command".to_owned());
            return;
        };

        self.launch_application(&app.id, app.terminal, argv, None);
    }

    fn launch_application(
        &mut self,
        id: &str,
        terminal: bool,
        argv: Vec<std::ffi::OsString>,
        directory: Option<PathBuf>,
    ) {
        let mut launch = if terminal {
            let Some(launch) = Launch::from_argv(&self.settings.terminal) else {
                self.report("No terminal is configured".to_owned());
                return;
            };

            launch.arg("-e").args(argv)
        } else if let Some(launch) = Launch::from_argv(&argv) {
            launch
        } else {
            return;
        };
        if let Some(dir) = directory {
            launch.command_mut().env("PWD", &dir).current_dir(dir);
        }
        self.launch(launch.app_id(id));
    }
}
