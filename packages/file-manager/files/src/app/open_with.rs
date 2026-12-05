use std::path::PathBuf;

use files_ops::{apps::Choices, lanes::Priority, loader::Task};
use stilra_app::{
    ui::widgets::{Menu, MenuAction, MenuItem},
    wl::KeyEvent,
};

use stilra_desktop::{DesktopEntry, Launch};

use super::{
    App, bindings,
    menu::{MenuKind, PopupMenu},
};

#[derive(Default)]
pub(super) struct OpenWith {
    choices: Option<Choices>,
    other: bool,
    query: String,
    matches: Vec<usize>,
    search: String,
    make_default: bool,
}

impl OpenWith {
    fn filter(&mut self) {
        self.search = format!("Search  {}", self.query);
        self.matches.clear();
        let needle = self.query.to_lowercase();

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
        if !self.other || event.mods.ctrl() || event.mods.alt() || event.mods.logo() {
            return false;
        }

        if event.sym == bindings::BACKSPACE {
            self.query.pop();
        } else if let Some(text) = event
            .text
            .filter(|character| !character.is_control() && *character != ' ')
        {
            self.query.push(text);
        } else if event.text == Some(' ') && !self.query.is_empty() {
            self.query.push(' ');
        } else {
            return false;
        }

        self.filter();

        true
    }

    pub fn items(&self) -> Vec<MenuItem<'_>> {
        let Some(choices) = &self.choices else {
            return vec![MenuItem::Label("Loading…")];
        };

        if self.other {
            let mut rows = vec![
                MenuItem::Label(&self.search),
                MenuItem::Toggle("Make default", self.make_default),
            ];
            rows.extend(
                self.matches
                    .iter()
                    .map(|&index| MenuItem::Row(&choices.all[index].name)),
            );

            if self.matches.is_empty() {
                rows.push(MenuItem::Label("No matching applications"));
            }

            rows
        } else {
            choices
                .handlers
                .iter()
                .map(|app| MenuItem::Row(app.name.as_str()))
                .chain([MenuItem::Row("Other application…")])
                .collect()
        }
    }

    fn choose(&mut self, action: MenuAction) -> Option<(DesktopEntry, Option<String>)> {
        let choices = self.choices.as_ref()?;

        match action {
            MenuAction::Toggle(1, value) if self.other => self.make_default = value,
            MenuAction::Activate(index) if self.other => {
                let app = self.matches.get(index.checked_sub(2)?)?;
                return Some((
                    choices.all[*app].clone(),
                    self.make_default.then(|| choices.mime.clone()),
                ));
            }
            MenuAction::Activate(index) if index == choices.handlers.len() => {
                self.other = true;
                self.filter();
            }
            MenuAction::Activate(index) => {
                return Some((choices.handlers.get(index)?.clone(), None));
            }
            _ => {}
        }

        None
    }
}

impl App {
    pub(super) fn open_with_default(&mut self, path: PathBuf) {
        self.load_choices(self.navigation.generation, path, true);
    }

    pub(super) fn show_open_with(&mut self, path: PathBuf) {
        let popup = PopupMenu::new(
            self,
            MenuKind::OpenWith,
            self.input.position(),
            Some(path.clone()),
        );
        let token = popup.token;
        self.menu = Some(popup);
        self.load_choices(token, path, false);
    }

    fn load_choices(&mut self, token: u64, path: PathBuf, open: bool) {
        if !self.lanes.load(
            token,
            None,
            Priority::Visible,
            Task::Applications(path, open),
        ) {
            self.report("Application lookup queue is full".to_owned());

            if !open {
                self.menu = None;
            }
        }
    }

    pub(super) fn choices_loaded(
        &mut self,
        token: u64,
        path: PathBuf,
        open: bool,
        choices: Choices,
    ) {
        if open {
            if token != self.navigation.generation {
                return;
            }

            if let Some(app) = &choices.default {
                self.launch_file(app, &path);
                return;
            }

            self.menu = Some(PopupMenu::new(
                self,
                MenuKind::OpenWith,
                self.input.position(),
                Some(path),
            ));
        } else if !self.menu.as_ref().is_some_and(|popup| popup.token == token) {
            return;
        }

        if let Some(popup) = &mut self.menu {
            self.trace.emit(format_args!(
                "files-open-with mime={} handlers={}",
                choices.mime,
                choices.handlers.len()
            ));
            popup.open_with.choices = Some(choices);
            popup.damage.add(popup.area);
        }
    }

    pub(super) fn choose_application(&mut self, action: MenuAction) -> bool {
        let Some(popup) = self
            .menu
            .as_mut()
            .filter(|popup| matches!(popup.kind, MenuKind::OpenWith))
        else {
            return false;
        };

        if action == MenuAction::Close {
            self.menu = None;
            return true;
        }

        let was_other = popup.open_with.other;
        let choice = popup.open_with.choose(action);

        if popup.open_with.other != was_other {
            popup.model = Menu::default();
        }

        if let Some((app, default)) = choice
            && let Some(path) = popup.target.take()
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
        let Some(path_text) = path.to_str() else {
            self.report("The application cannot open this file name".to_owned());
            return;
        };

        let Some(mut argv) = app.command(&[path_text]) else {
            self.report("The application has no launch command".to_owned());
            return;
        };

        if !app.takes_files() {
            argv.push(path_text.to_owned());
        }

        if app.terminal {
            let Some(mut launch) = Launch::from_argv(&self.settings.terminal) else {
                self.report("No terminal is configured".to_owned());
                return;
            };

            launch = launch.arg("-e").args(argv);
            self.launch(launch.app_id(&app.id).detached());
        } else if let Some(launch) = Launch::from_argv(&argv) {
            self.launch(launch.app_id(&app.id).detached());
        }
    }
}
