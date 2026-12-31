use std::path::{Path, PathBuf};

use files_ops::{lanes::Priority, loader::BookmarkResult, places::Place};
use files_sidebar::bookmarks::{Anchor, EDIT_TOKEN, Edit, MenuAction, gap::Slot};
use stilra_app::{ui::TextEdit, wl::KeyEvent};

use files_app_state::{App, Host};
use files_menu::{
    MenuKind,
    bindings::{self, Action, Binding},
};
use files_view::theme::Animations;

use super::{SidebarImpl, bookmarks_drag::BookmarksDragImpl};

pub trait BookmarksGlueImpl {
    fn set_bookmark_gap(&mut self, open: Option<(Slot, &str)>);
    fn land_bookmark_gap(&mut self);
    fn close_bookmark_gap(&mut self);
    fn bookmarks_replaced(&mut self);
    fn replace_places(
        &mut self,
        places: Vec<Place>,
        bookmarks: Vec<Place>,
        saved: Vec<files_ops::network::Entry>,
    );
    fn queue_bookmark(&mut self, edit: Edit);
    fn bookmark_edited(&mut self, result: BookmarkResult);
    fn write_bookmark(&mut self);
    fn finish_bookmarks_on_close(&mut self, now: u64) -> Option<u64>;
    fn clear_sidebar_focus(&mut self);
    fn bookmark_pin_at(&self, folder: &Path, at: (i32, i32)) -> Option<usize>;
    fn pin_bookmark(&mut self, folder: PathBuf, index: usize);
    fn bookmark_context(&mut self, at: (i32, i32)) -> bool;
    fn bookmark_current(&mut self);
    fn bookmark_menu(&mut self, action: MenuAction, path: PathBuf);
    fn bookmark_edit_key(&mut self, event: KeyEvent) -> bool;
    fn bookmark_action(&mut self, action: Action, binding: Binding) -> bool;
}

impl<D: Host> BookmarksGlueImpl for App<D> {
    fn set_bookmark_gap(&mut self, open: Option<(Slot, &str)>) {
        let animate = self.settings.animations == Animations::On;
        if self.sidebar.set_bookmark_gap(open, animate) {
            self.damage.add(self.layout.sidebar);
        }
    }

    fn land_bookmark_gap(&mut self) {
        self.sidebar.land_bookmark_gap();
    }

    fn close_bookmark_gap(&mut self) {
        let animate = self.settings.animations == Animations::On;
        self.sidebar.close_bookmark_gap(animate);
        self.damage.add(self.layout.sidebar);
    }

    fn bookmarks_replaced(&mut self) {
        if self.sidebar.bookmarks_replaced() {
            self.damage.add(self.layout.sidebar);
        }
    }

    fn replace_places(
        &mut self,
        places: Vec<Place>,
        bookmarks: Vec<Place>,
        saved: Vec<files_ops::network::Entry>,
    ) {
        let destination = self.sidebar_destination();
        self.sidebar.saved_shares = saved;
        self.sidebar.places = places;
        self.sidebar.bookmarks = bookmarks;
        self.sidebar.refresh_saved_shares();
        self.bookmarks_replaced();
        self.restore_sidebar_destination(destination);

        if let Some(trash) = self
            .sidebar
            .places
            .iter()
            .find(|place| place.trash_count.is_some())
        {
            self.trace
                .emit(format_args!("files-trash label={}", trash.name));
        }

        if !self.sidebar.can_empty_trash()
            && self
                .menu
                .as_ref()
                .is_some_and(|menu| matches!(menu.data.kind, MenuKind::Place { empty_trash: true }))
        {
            self.hide_menu();
        }

        self.trace.emit(format_args!(
            "files-bookmarks n={}",
            self.sidebar.bookmarks.len()
        ));
    }

    fn queue_bookmark(&mut self, edit: Edit) {
        let Some(file) = self.settings.bookmarks.clone() else {
            self.report("Bookmarks file unavailable".into());
            self.close_bookmark_gap();
            return;
        };

        if self.sidebar.edits.pending.len() >= 16 {
            self.report("Bookmark edit queue is full".into());
            self.close_bookmark_gap();
            return;
        }

        self.sidebar.edits.pending.push_back((file, edit));
        self.write_bookmark();
    }

    fn bookmark_edited(&mut self, result: BookmarkResult) {
        if let Some((file, restoring)) = self.sidebar.edits.writing.take() {
            match result {
                Ok(removed) => {
                    if restoring {
                        self.sidebar.edits.undo = None;
                    }

                    if let Some((index, item)) = removed {
                        self.sidebar.edits.undo = Some((file, index, item));
                    }

                    self.trace.emit(format_args!("files-bookmark-saved"));
                }
                Err(error) => {
                    self.report(format!("Could not edit bookmarks: {error}"));
                    self.close_bookmark_gap();
                }
            }
        }

        self.queue_places();
        self.write_bookmark();
    }

    fn write_bookmark(&mut self) {
        if !self
            .sidebar
            .edits
            .submit(|task| self.lanes.load(EDIT_TOKEN, None, Priority::Visible, task))
            && self.status != "Bookmark loader is busy"
        {
            self.report("Bookmark loader is busy".into());
            self.close_bookmark_gap();
        }
    }

    fn finish_bookmarks_on_close(&mut self, now: u64) -> Option<u64> {
        self.write_bookmark();
        match self.sidebar.edits.close_deadline(now) {
            Ok(due) => due,
            Err(count) => {
                self.report(format!(
                    "Could not save {count} bookmark edits before closing: loader stayed busy"
                ));
                None
            }
        }
    }

    fn clear_sidebar_focus(&mut self) {
        if self.input.leave_sidebar() {
            self.damage.add(self.layout.sidebar);
        }
    }

    fn bookmark_pin_at(&self, folder: &Path, at: (i32, i32)) -> Option<usize> {
        if self
            .sidebar
            .bookmarks
            .iter()
            .any(|place| place.path == folder)
        {
            return None;
        }

        self.sidebar.insertion(self.layout.sidebar, at, false)
    }

    fn pin_bookmark(&mut self, folder: PathBuf, index: usize) {
        let anchor = self.sidebar.anchor(index);
        self.land_bookmark_gap();
        self.queue_bookmark(Edit::Add(folder, anchor));
    }

    fn bookmark_context(&mut self, at: (i32, i32)) -> bool {
        let Some((index, path, available)) = self.sidebar.bookmark_row_at(self.layout.sidebar, at)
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

    fn bookmark_current(&mut self) {
        self.queue_bookmark(Edit::Add(self.current().to_owned(), None));
    }

    fn bookmark_menu(&mut self, action: MenuAction, path: PathBuf) {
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

    fn bookmark_edit_key(&mut self, event: KeyEvent) -> bool {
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

    fn bookmark_action(&mut self, action: Action, binding: Binding) -> bool {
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
