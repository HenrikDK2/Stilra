use std::path::PathBuf;

use stilra_app::{
    ui::TextEdit,
    wl::{BUTTON_LEFT, KeyEvent, PointerEvent},
};

use super::{
    super::super::{
        bindings::{self, Action, Binding},
        menu::MenuKind,
    },
    Anchor, App, Edit, MenuAction, Row,
};

impl App {
    pub(in crate::app) fn clear_sidebar_focus(&mut self) {
        self.input.sidebar_action = false;

        if std::mem::take(&mut self.input.sidebar_focused) {
            self.damage.add(self.layout.sidebar);
        }
    }

    pub(in crate::app) fn bookmark_pointer(&mut self, event: PointerEvent) -> bool {
        match event {
            PointerEvent::Button {
                pressed,
                button: BUTTON_LEFT,
                x,
                y,
            } => {
                let at = (x as i32, y as i32);

                if pressed {
                    self.bookmark_press(at)
                } else {
                    self.bookmark_release(at)
                }
            }
            PointerEvent::Move { x, y } => {
                self.bookmark_motion((x as i32, y as i32));
                false
            }
            PointerEvent::Leave => {
                self.cancel_bookmark_drag();
                false
            }
            _ => false,
        }
    }

    pub(in crate::app) fn bookmark_context(&mut self, at: (i32, i32)) -> bool {
        if !self.layout.sidebar.contains(at.0, at.1) {
            return false;
        }
        let Some((index, (path, available))) = self
            .sidebar
            .rows(self.layout.sidebar)
            .enumerate()
            .find_map(|(index, (rect, row))| match row {
                Row::Bookmark(place) if rect.contains(at.0, at.1) => {
                    Some((index, (place.path.clone(), place.available)))
                }
                _ => None,
            })
        else {
            return false;
        };
        self.input.sidebar_focused = true;
        self.input.sidebar_cursor = index;
        self.damage.add(self.layout.sidebar);
        self.show_menu(
            MenuKind::Bookmark {
                available,
                press_serial: None,
            },
            at,
            Some(path),
        );

        true
    }

    pub(in crate::app) fn bookmark_current(&mut self) {
        self.queue_bookmark(Edit::Add(self.current().to_owned(), None));
    }

    pub(in crate::app) fn bookmark_menu(&mut self, action: MenuAction, path: PathBuf) {
        match action {
            MenuAction::Add => self.queue_bookmark(Edit::Add(path, None)),
            MenuAction::Remove => self.queue_bookmark(Edit::Remove(path)),
            MenuAction::Rename => {
                if let Some(place) = self
                    .sidebar
                    .bookmarks
                    .iter()
                    .find(|place| place.path == path)
                {
                    self.sidebar.edits.rename =
                        Some((path, TextEdit::new(place.name.clone(), place.name.len())));
                    self.damage.add(self.layout.sidebar);
                }
            }
        }
    }

    pub(in crate::app) fn bookmark_edit_key(&mut self, event: KeyEvent) -> bool {
        if event.sym == bindings::ESC && (self.cancel_bookmark_drag() || self.cancel_file_drag()) {
            return true;
        }

        let Some((_, edit)) = &mut self.sidebar.edits.rename else {
            return false;
        };

        match event.sym {
            bindings::ESC => self.sidebar.edits.rename = None,
            bindings::ENTER => {
                if let Some((path, edit)) = self.sidebar.edits.rename.take() {
                    self.queue_bookmark(Edit::Rename(path, edit.value().to_owned()));
                }
            }
            _ => {
                stilra_app::text_field::key(edit, event);
            }
        }

        self.damage.add(self.layout.sidebar);

        true
    }

    pub(in crate::app) fn bookmark_action(&mut self, action: Action, binding: Binding) -> bool {
        if action == Action::Bookmark {
            let path = (!self.input.sidebar_focused)
                .then_some(self.list.cursor)
                .flatten()
                .filter(|&row| self.list.entries.selected(self.list.entries.visible()[row]))
                .and_then(|row| self.row_path(row))
                .filter(|(_, kind)| kind.is_directory())
                .map_or_else(|| self.current().to_owned(), |(path, _)| path);
            self.queue_bookmark(Edit::Add(path, None));
            return true;
        }

        if !self.input.sidebar_focused {
            return false;
        }

        if action == Action::Undo
            && let Some((file, index, item)) = &self.sidebar.edits.undo
            && self.settings.bookmarks.as_ref() == Some(file)
        {
            self.queue_bookmark(Edit::Restore(*index, item.clone()));
            return true;
        }

        let Some(place) = self
            .sidebar
            .bookmark_at(self.layout.sidebar, self.input.sidebar_cursor)
        else {
            return false;
        };

        match action {
            Action::Rename => self.bookmark_menu(MenuAction::Rename, place.path.clone()),
            Action::Trash => self.bookmark_menu(MenuAction::Remove, place.path.clone()),
            Action::BookmarkDown | Action::BookmarkUp | Action::Parent
                if action != Action::Parent || Binding::parse("Alt+Up") == Some(binding) =>
            {
                let index = self.input.sidebar_cursor;
                let after = action == Action::BookmarkDown;

                let neighbor = if after {
                    index + 1
                } else {
                    index.saturating_sub(1)
                };

                if let Some(other) = self.sidebar.bookmark_at(self.layout.sidebar, neighbor) {
                    let anchor = Anchor {
                        path: other.path.clone(),
                        after,
                    };

                    self.queue_bookmark(Edit::Move(place.path.clone(), anchor));
                }
            }

            _ => return false,
        }

        true
    }
}
