use std::sync::Arc;

use files_ops::apps::Choices;
use stilra_app::ui::widgets::MenuAction;

use super::{super::App, Command, MenuKind, PopupMenu, commands::Choice};

impl App {
    pub(in crate::app) fn show_submenu(&mut self, command: Option<Command>, action: MenuAction) {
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
            Some(Command::Editors(path)) => {
                // The editors take the application list's place, without a chooser row.
                let editors = parent.data.choices.as_ref().map(|choices| {
                    Arc::new(Choices {
                        mime: choices.mime.clone(),
                        default: None,
                        handlers: choices.editors.clone(),
                        all: Vec::new(),
                        editors: Vec::new(),
                    })
                });

                (MenuKind::Editors, Some(path), editors)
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

    pub(in crate::app) fn child_menu_action(&mut self, action: MenuAction) {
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
                    MenuKind::Editors => {
                        if let (Some(path), Some(choices), Some(Choice::Application(id))) = (
                            child.data.target.as_ref(),
                            child.data.choices.as_ref(),
                            child.data.choice(action, self.settings.hidden),
                        ) && let Some(app) = choices.handlers.iter().find(|app| app.id == id)
                        {
                            self.hide_menu();
                            self.launch_file(app, path);
                        }
                    }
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
}
