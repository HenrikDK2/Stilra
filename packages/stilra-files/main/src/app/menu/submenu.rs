use std::sync::Arc;

use files_ops::apps::Choices;
use stilra_app::ui::{
    Rect,
    widgets::{HoverClock, MenuAction, OpenSubmenu, SubmenuIntent},
};

use super::{super::App, Command, MenuKind, PopupMenu, commands::Choice};

impl App {
    /// Open the submenu of the row `action` activated. A hover-opened submenu leaves the
    /// keyboard with the parent until the pointer enters it.
    pub(in crate::app) fn show_submenu(
        &mut self,
        command: Option<Command>,
        action: MenuAction,
        hover: bool,
    ) {
        let hidden = self.settings.hidden;
        let Some(parent) = self.menu.as_mut() else {
            return;
        };

        let top = parent.submenu_top(action, hidden);

        let row = match action {
            MenuAction::Activate(row) => row,
            _ => 0,
        };

        let keyboard = !hover && parent.stack.top().view.keyed();

        if parent.child.is_some() && parent.open == Some((row, top)) {
            if !hover {
                parent.focus_child = true;
                parent.reveal_child(keyboard, hidden);
            }

            return;
        }

        let parent = &*parent;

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
                        fallback: None,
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

        let child = PopupMenu::with_grab(self, kind, (0, top), path, choices, !hover);

        if let Some(parent) = self.menu.as_mut() {
            parent.child = Some(Box::new(child));
            parent.open = Some((row, top));
            parent.focus_child = !hover;
            parent.reveal_child(keyboard, hidden);
        }
    }

    pub(in crate::app) fn child_menu_action(&mut self, action: MenuAction) {
        let Some(parent) = self.menu.as_mut() else {
            return;
        };

        match action {
            MenuAction::Close => {
                self.trace.emit(format_args!("files-submenu-close"));
                parent.child = None;
                parent.open = None;
                parent.focus_child = false;
            }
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

impl PopupMenu {
    /// The open submenu's surface beside this menu, in this menu's coordinates.
    pub(in crate::app) fn open_submenu(&self) -> Option<OpenSubmenu> {
        let (row, top) = self.open?;
        let child = self.child.as_ref()?;
        Some(OpenSubmenu {
            row,
            area: child_area(child.position, (self.area.width, top), child.area),
        })
    }

    /// Show the focus on the submenu's first row after the keyboard opened it.
    pub(in crate::app) fn reveal_child(&mut self, keyboard: bool, hidden: bool) {
        if let Some(child) = self.child.as_mut().filter(|_| keyboard) {
            let rows = child.data.declaration(hidden).rows();
            child
                .stack
                .view()
                .focus_first(rows.len(), |index| rows.at(index).1);
            child.damage.add(child.area);
        }
    }
}

impl App {
    /// Track the pointer over the open menu for submenu hover.
    pub(in crate::app) fn track_submenu(&mut self, token: u64, at: Option<(f64, f64)>) {
        let hidden = self.settings.hidden;
        let Some(root) = self.menu.as_mut() else {
            return;
        };

        if root.token != token {
            // The pointer reached the submenu, which takes the keyboard.
            if at.is_some() {
                root.stack.view().submenu_cancel();

                if !std::mem::replace(&mut root.focus_child, true) {
                    self.trace.emit(format_args!("files-submenu-enter"));
                }
            }

            return;
        }

        if matches!(root.data.kind, MenuKind::OpenWith) {
            return;
        }

        let open = root.open_submenu();
        let rows = root.data.declaration(hidden).rows();
        let clock = HoverClock {
            now: stilra_sys::time::monotonic_ns(),
            time_scale: stilra_os::time::scale(),
        };

        let at = at.map(|(x, y)| (x as i32, y as i32));
        root.stack
            .view()
            .submenu_hover(clock, at, rows.len(), |index| rows.at(index).1, open);
    }

    /// Apply a due hover decision; returns the next deadline.
    pub(in crate::app) fn submenu_deadline(&mut self, now: u64) -> Option<u64> {
        let hidden = self.settings.hidden;
        let root = self.menu.as_mut()?;

        match root.stack.submenu_due(now).map(|(_, intent)| intent) {
            Some(SubmenuIntent::Open(row)) => {
                let action = MenuAction::Activate(row);
                let command = root.data.command(action, hidden);
                self.trace
                    .emit(format_args!("files-submenu-hover row={row}"));
                self.show_submenu(command, action, true);
            }
            Some(SubmenuIntent::Close) => {
                self.trace.emit(format_args!("files-submenu-close"));
                root.child = None;
                root.open = None;
                root.focus_child = false;
                root.damage.add(root.area);
            }
            None => {}
        }

        self.menu.as_ref()?.stack.submenu_deadline()
    }
}

fn child_area(position: Option<(i32, i32)>, fallback: (i32, i32), child: Rect) -> Rect {
    let (x, y) = position.unwrap_or(fallback);
    Rect::new(x, y, child.width, child.height)
}

#[test]
fn flipped_and_shifted_submenu_uses_configured_hit_area() {
    let child = Rect::new(0, 0, 110, 200);
    let fallback = (160, 46);
    assert_eq!(
        child_area(None, fallback, child),
        Rect::new(160, 46, 110, 200)
    );
    let actual = child_area(Some((-110, -26)), fallback, child);
    assert!(actual.contains(-5, -10));
    assert!(!actual.contains(170, 50));
}
