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
    menu::{
        Command, MenuKind, PopupMenu,
        commands::{Choice, ExtractDestination},
    },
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

    pub(super) fn menu_deadline(&self, now: u64) -> Option<u64> {
        (self.menu.is_some() && self.menu_icons.has_pending()).then_some(now)
    }

    pub(super) fn open_with_default(&mut self, path: PathBuf, action: FileAction) {
        let intent = if matches!(action, FileAction::Extract) {
            ApplicationIntent::OpenArchive
        } else {
            ApplicationIntent::Open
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
            Task::Applications(path, intent),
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
            } else if matches!(intent, ApplicationIntent::OpenArchive) {
                self.begin_extract(path, ExtractDestination::Here);
            } else if !matches!(intent, ApplicationIntent::Open)
                || !choices.handlers.iter().any(|app| app.id == "image-viewer")
                || !self.show_viewer(&path)
            {
                self.show_application_chooser(path, Arc::new(choices));
            }
        } else if self
            .pending_menu
            .as_ref()
            .is_some_and(|request| request.token == token)
        {
            let request = self.pending_menu.take().unwrap();

            if request.generation == self.navigation.generation {
                if let Some(app) = &choices.default {
                    self.trace
                        .emit(format_args!("files-menu-default app={}", app.id));
                }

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

    fn show_application_chooser(&mut self, path: PathBuf, choices: Arc<Choices>) {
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
        popup.model = Menu::default();
        self.menu = Some(popup);
    }

    pub(super) fn show_submenu(&mut self, command: Option<Command>, action: MenuAction) {
        let Some(parent) = self.menu.as_ref() else {
            return;
        };

        let top = parent.submenu_top(action, self.settings.hidden);

        let (kind, path, choices) = match command {
            Some(Command::OpenWith(path)) => {
                let choices = parent.data.choices.clone();

                if let Some(choices) = &choices {
                    self.trace.emit(format_args!(
                        "files-open-with mime={} handlers={}",
                        choices.mime,
                        choices.handlers.len()
                    ));
                }

                (MenuKind::Applications, Some(path), choices)
            }
            Some(Command::SortMenu) => (MenuKind::Sort, None, None),
            _ => return,
        };

        if let Some(parent) = self.menu.as_mut() {
            parent.child = None;
        }

        let child = PopupMenu::new(self, kind, (0, top), path, choices);

        if let Some(parent) = self.menu.as_mut() {
            parent.child = Some(Box::new(child));
        }
    }

    pub(super) fn child_menu_action(&mut self, action: MenuAction) {
        let Some(parent) = self.menu.as_mut() else {
            return;
        };

        match action {
            MenuAction::Close => parent.child = None,
            MenuAction::Activate(_) => {
                let Some(child) = parent.child.take() else {
                    return;
                };

                match child.data.kind {
                    MenuKind::Applications => {
                        let choice = child.data.choice(action, self.settings.hidden);

                        if let (Some(path), Some(choices)) =
                            (child.data.target.as_ref(), child.data.choices.as_ref())
                        {
                            if choice == Some(Choice::OtherApplication) {
                                self.show_application_chooser(path.clone(), choices.clone());
                            } else if let Some(Choice::Application(id)) = choice
                                && let Some(app) = choices.handlers.iter().find(|app| app.id == id)
                            {
                                self.hide_menu();
                                self.launch_file(app, path);
                            }
                        }
                    }
                    MenuKind::Sort => {
                        if let Some(Command::Sort(column)) =
                            child.data.command(action, self.settings.hidden)
                        {
                            self.hide_menu();
                            self.sort_by(column);
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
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

        if app.terminal {
            let Some(mut launch) = Launch::from_argv(&self.settings.terminal) else {
                self.report("No terminal is configured".to_owned());
                return;
            };

            launch = launch.arg("-e").args(argv);
            self.launch(launch.app_id(&app.id));
        } else if let Some(launch) = Launch::from_argv(&argv) {
            self.launch(launch.app_id(&app.id));
        }
    }
}
