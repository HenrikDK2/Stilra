use std::{path::PathBuf, sync::Arc};

use files_ops::{
    apps::Choices,
    lanes::Priority,
    loader::{ApplicationIntent, FileAction, Task},
};

use stilra_app::{
    ui::{
        TextEdit,
        widgets::{Menu, MenuAction, MenuItem, PopupItem},
    },
    wl::KeyEvent,
};

use stilra_desktop::{DesktopEntry, Launch};

use super::{
    App,
    menu::{MenuKind, PopupMenu, commands::ExtractAction},
};

#[derive(Default)]
pub(super) struct OpenWith {
    choices: Option<Arc<Choices>>,
    query: TextEdit,
    matches: Vec<usize>,
    make_default: bool,
}

impl OpenWith {
    pub fn filter(&mut self) {
        self.matches.clear();
        let needle = self.query.value().to_lowercase();

        if let Some(choices) = &self.choices {
            self.matches.extend(
                choices
                    .all
                    .iter()
                    .enumerate()
                    // perf-ok: Unicode to_lowercase (final-sigma rule) has no allocation-free equivalent.
                    .filter(|(_, app)| app.name.to_lowercase().contains(&needle))
                    .map(|(index, _)| index),
            );
        }
    }

    pub fn edit(&mut self, event: KeyEvent) -> bool {
        if !stilra_app::text_field::key(&mut self.query, event) {
            return false;
        }

        self.filter();

        true
    }

    pub fn active_edit(&mut self) -> Option<&mut TextEdit> {
        self.choices.as_ref().map(|_| &mut self.query)
    }

    pub fn row_is_action(&self, index: usize) -> bool {
        self.choices.is_some() && (1..self.matches.len() + 2).contains(&index)
    }

    pub fn items(&self, focused: bool) -> Vec<MenuItem<'_>> {
        let Some(choices) = &self.choices else {
            return vec![MenuItem::Label("Loading…")];
        };

        let mut rows = vec![
            MenuItem::Field(&self.query, "Search", focused),
            MenuItem::Toggle("Set as default", self.make_default),
        ];
        rows.extend(self.matches.iter().map(|&index| {
            let app = &choices.all[index];
            MenuItem::Action(PopupItem::new(&app.name).application(&app.id))
        }));

        if self.matches.is_empty() {
            rows.push(MenuItem::Label("No matching applications"));
        }

        rows
    }

    fn choose(&mut self, action: MenuAction) -> Option<(DesktopEntry, Option<String>)> {
        let choices = self.choices.as_ref()?;

        match action {
            MenuAction::Toggle(1, value) => self.make_default = value,
            MenuAction::Activate(index) => {
                let app = self.matches.get(index.checked_sub(2)?)?;
                return Some((
                    choices.all[*app].clone(),
                    self.make_default.then(|| choices.mime.clone()),
                ));
            }
            _ => {}
        }

        None
    }
}

impl App {
    pub(super) fn paint_menus(&mut self) -> Result<(), stilra_app::wl::Error> {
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
    pub(super) fn menu_deadline(&mut self, now: u64) -> Option<u64> {
        let icons = (self.menu.is_some() && self.menu_icons.has_pending()).then_some(now);

        icons.into_iter().chain(self.submenu_deadline(now)).min()
    }

    pub(super) fn open_with_default(&mut self, path: PathBuf, action: FileAction) {
        let intent = match action {
            FileAction::Launcher(entry) => return self.open_launcher(entry),
            FileAction::Run { .. } => return self.confirm_run(path),
            FileAction::Extract(stamp) => ApplicationIntent::OpenArchive(stamp),
            FileAction::OpenWith => ApplicationIntent::Open,
            FileAction::ArchiveOnly(_) => return,
        };
        self.load_choices(self.navigation.generation, path, intent);
    }

    pub(super) fn load_choices(
        &mut self,
        token: u64,
        path: PathBuf,
        intent: ApplicationIntent,
    ) -> bool {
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

    pub(super) fn choices_loaded(
        &mut self,
        token: u64,
        path: PathBuf,
        intent: ApplicationIntent,
        choices: Choices,
    ) {
        if !matches!(intent, ApplicationIntent::Menu) {
            if token != self.navigation.generation {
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
        } else if self
            .pending_menu
            .as_ref()
            .is_some_and(|request| request.token == token)
        {
            let request = self.pending_menu.take().expect("matching request");

            if request.generation == self.navigation.generation {
                if let Some(app) = &choices.default {
                    self.trace
                        .emit(format_args!("files-menu-default app={}", app.id));
                }

                self.menu_serial = Some(request.serial);
                self.menu = Some(PopupMenu::new(
                    self,
                    request.kind,
                    request.at,
                    Some(path),
                    Some(Arc::new(choices)),
                ));
            }
        }
    }

    pub(super) fn show_application_chooser(&mut self, path: PathBuf, choices: Arc<Choices>) {
        self.hide_menu();
        let mut popup = PopupMenu::new(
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

    pub(super) fn choose_application(&mut self, action: MenuAction) -> bool {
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

    pub(super) fn launch_file(&mut self, app: &DesktopEntry, path: &std::path::Path) {
        let Some(argv) = app.file_command(path) else {
            self.report("The application has no launch command".to_owned());
            return;
        };

        self.launch_application(&app.id, app.terminal, argv, None);
    }

    pub(super) fn launch_application(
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
