//! Pathbar and filter text-bar key handling.

use files_app_nav::prelude::*;
use files_app_state::{App, Host};
use files_menu::bindings;
use stilra_app::{text_field, wl::KeyEvent};

use super::{PathKeyAction, path_key_action};

pub trait KeysTextImpl {
    fn path_key(&mut self, event: KeyEvent) -> bool;
    fn filter_key(&mut self, event: KeyEvent) -> bool;
    fn query_changed(&mut self);
    fn path_text_changed(&mut self, editing_path: bool);
}

impl<D: Host> KeysTextImpl for App<D> {
    fn path_key(&mut self, event: KeyEvent) -> bool {
        let Some(edit) = self.pathbar.edit.as_mut() else {
            return false;
        };

        match path_key_action(edit, event) {
            PathKeyAction::Submit => self.path_submit(false),
            PathKeyAction::Edited => self.pathbar.invalidate_completion(),
            PathKeyAction::Pass => return false,
        }

        self.damage.add(self.layout.path);

        true
    }

    fn filter_key(&mut self, event: KeyEvent) -> bool {
        let Some(query) = self.filter.query.as_mut() else {
            return false;
        };

        if !text_field::key(query, event) {
            return false;
        }

        match event.sym {
            bindings::HOME | bindings::END | bindings::LEFT | bindings::RIGHT => {
                self.damage.add(self.layout.path);
            }
            _ => self.query_changed(),
        }

        true
    }

    fn query_changed(&mut self) {
        if self.filter.query.is_some() && !self.filter.text_changed() {
            self.damage.add(self.layout.path);
            return;
        }
        let start = stilra_sys::time::monotonic_ns();
        if self.picker.is_none() && !self.ops.picking_folder() {
            if self.filter.query.is_some() {
                self.clear_sidebar_focus();
            }

            self.start_path_search(false);
            if !self.search.active() {
                self.apply_filter();
            }
        } else if self.filter.query.is_some() {
            self.clear_sidebar_focus();
            self.apply_filter_preserving(Default::default());
            self.list.scroll = 0;
            self.list.cursor = (!self.list.entries.visible().is_empty()).then_some(0);
        } else {
            self.apply_filter_preserving(self.filter.original_focus);
            self.list.scroll = self
                .list
                .cursor
                .map_or(0, |row| self.layout.list.reveal(row, 0));
        }
        self.damage.add(self.layout.path);
        self.list_changed();
        self.trace.emit(format_args!(
            "files-filter n={} ns={}",
            self.list.entries.visible().len(),
            stilra_sys::time::monotonic_ns() - start
        ));
    }

    fn path_text_changed(&mut self, editing_path: bool) {
        if editing_path {
            self.pathbar.invalidate_completion();
            self.damage.add(self.layout.path);
        } else {
            self.query_changed();
        }
    }
}
