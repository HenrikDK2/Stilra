use std::path::PathBuf;

use files_core::EntryId;
use stilra_app::{
    ui::TextEdit,
    wl::{BUTTON_LEFT, KeyEvent, PointerEvent},
};

use super::{
    super::super::{
        bindings::{self, Action, Binding},
        menu::MenuKind,
        navigation::Direction,
    },
    Anchor, App, Edit, MenuAction, Row, add_button,
};

pub(super) struct Drag {
    start: (i32, i32),
    source: Source,
    moved: bool,
}

enum Source {
    Folder(usize, EntryId, u64),
    Bookmark(PathBuf, Option<u32>),
}

impl App {
    pub(in crate::app) fn clear_sidebar_focus(&mut self) {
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

    fn bookmark_press(&mut self, at: (i32, i32)) -> bool {
        if self.menu.is_some() || self.ops.overlays_list() {
            return false;
        }

        let area = self.layout.sidebar;

        if self.sidebar.edits.rename.take().is_some() {
            self.damage.add(area);
        }

        let row = area
            .contains(at.0, at.1)
            .then(|| {
                self.sidebar
                    .rows(area)
                    .enumerate()
                    .find(|(_, (rect, _))| rect.contains(at.0, at.1))
            })
            .flatten();

        let source = match row {
            Some((_, (rect, Row::Section(1, _)))) if add_button(rect).contains(at.0, at.1) => {
                self.queue_bookmark(Edit::Add(self.current().to_owned(), None));
                return true;
            }
            Some((index, (_, Row::Bookmark(place)))) => {
                self.damage.add(area);
                self.input.sidebar_focused = true;
                self.input.sidebar_cursor = index;

                Source::Bookmark(
                    place.path.clone(),
                    (!place.available).then(|| self.seat.serial()),
                )
            }
            _ => {
                let Some(row) = self.list.hit(self.layout, at.0, at.1) else {
                    return false;
                };

                let entries = &self.list.entries;
                let id = entries.visible()[row];

                if !entries.kind(id).is_some_and(|kind| kind.is_directory()) {
                    return false;
                }

                Source::Folder(row, id, self.navigation.generation)
            }
        };

        self.sidebar.edits.drag = Some(Drag {
            start: at,
            source,
            moved: false,
        });

        true
    }

    fn bookmark_motion(&mut self, at: (i32, i32)) {
        let Some(drag) = &mut self.sidebar.edits.drag else {
            return;
        };

        drag.moved |= drag.start.0.abs_diff(at.0).max(drag.start.1.abs_diff(at.1)) >= 5;

        if drag.moved {
            let reorder = matches!(drag.source, Source::Bookmark(..));
            let drop = self.sidebar.insertion(self.layout.sidebar, at, reorder);
            self.bookmark_drop_line(drop);
        }
    }

    fn bookmark_drop_line(&mut self, drop: Option<(usize, stilra_app::ui::Rect)>) {
        if drop != self.sidebar.edits.drop {
            let previous = std::mem::replace(&mut self.sidebar.edits.drop, drop);

            for (_, line) in [previous, drop].into_iter().flatten() {
                self.damage.add(line);
            }
        }
    }

    fn cancel_bookmark_drag(&mut self) -> bool {
        self.bookmark_drop_line(None);
        self.sidebar.edits.drag.take().is_some()
    }

    fn bookmark_release(&mut self, at: (i32, i32)) -> bool {
        self.bookmark_motion(at);
        let Some(drag) = self.sidebar.edits.drag.take() else {
            return false;
        };

        let drop = self.sidebar.edits.drop;
        self.bookmark_drop_line(None);

        let folder = match drag.source {
            Source::Folder(row, id, generation) if generation == self.navigation.generation => {
                Some((row, id))
            }
            _ => None,
        };

        if !drag.moved {
            let row = folder.and_then(|(row, id)| {
                (self.list.entries.visible().get(row) == Some(&id)).then_some(row)
            });

            if let Source::Bookmark(path, press) = drag.source {
                if press.is_some() {
                    self.show_menu(MenuKind::Bookmark(false, press), at, Some(path));
                } else {
                    self.navigate(path, Direction::Visit);
                }
            } else if row.is_some() {
                self.primary_click(drag.start, row);
            }
        } else if let Some((index, _)) = drop {
            let anchor = self.sidebar.anchor(index);

            match drag.source {
                Source::Folder(..) => {
                    if let Some(name) = folder.and_then(|(_, id)| self.list.entries.name(id)) {
                        self.queue_bookmark(Edit::Add(self.current().join(name), anchor));
                    }
                }
                Source::Bookmark(path, _) => {
                    if let Some(anchor) = anchor {
                        self.queue_bookmark(Edit::Move(path, anchor));
                    }
                }
            }
        }

        true
    }

    pub(in crate::app) fn bookmark_context(&mut self, at: (i32, i32)) -> bool {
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
        self.show_menu(MenuKind::Bookmark(available, None), at, Some(path));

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
        if event.sym == bindings::ESC && self.cancel_bookmark_drag() {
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
            bindings::BACKSPACE => edit.backspace(),
            bindings::LEFT => edit.left(),
            bindings::RIGHT => edit.right(),
            bindings::HOME => edit.home(),
            bindings::END => edit.end(),
            65 | 97 if event.mods.ctrl() => edit.select_all(),
            _ if !event.mods.ctrl() && !event.mods.alt() && !event.mods.logo() => {
                if let Some(character) = event.text.filter(|character| !character.is_control()) {
                    edit.insert(character);
                }
            }
            _ => {}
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
