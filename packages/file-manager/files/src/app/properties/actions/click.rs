use std::sync::atomic::Ordering;

use super::super::{
    pages::{Page, details::ALGORITHMS, footer_button, permissions::permission_bit},
    picker::{AccountPicker, Kind},
};

use super::{Action, State, TABS};
use stilra_app::ui::widgets::{DialogFrame, Tabs};

impl State {
    pub(super) fn click(&mut self, frame: DialogFrame, x: i32, y: i32) -> Option<Action> {
        if frame.close().contains(x, y) {
            return Some(Action::Close);
        }

        if let Some(tab) = Tabs::new(frame.tabs(), TABS, self.tab).hit(x, y) {
            self.tab = tab;
            self.picker = None;
            self.account_picker = None;
            return self.commit_name();
        }

        if self.work.editing {
            return None;
        }

        let page = Page(frame.content());

        if self.can_edit_name() && page.name().contains(x, y) {
            self.focus_name();
            return None;
        }

        if let Some(action) = self.commit_name() {
            return Some(action);
        }

        if let Some(picker) = &self.picker {
            let edit = picker.click(self, page, x, y)?;
            self.picker = None;
            return edit.map(Action::Edit);
        }

        if let (Some(picker), Some(data)) = (&self.account_picker, &self.data) {
            let (inside, account) = picker.click(data, page, x, y);

            if let Some(account) = account {
                let edit = picker.edit(self, account);
                self.account_picker = None;
                return Some(Action::Edit(edit));
            }

            if !inside {
                self.account_picker = None;
            }

            return None;
        }

        if self.tab == 1 && footer_button(frame).contains(x, y) {
            return self.apply();
        }

        match self.tab {
            0 => self.click_general(page, x, y),
            1 => {
                self.click_permissions(page, x, y);
                None
            }
            2 => self.click_details(page, x, y),
            _ => {
                if let Some(data) = self.data.as_ref()
                    && data.storage.len() > 1
                    && page.form(0, 40).action().contains(x, y)
                {
                    self.storage_index = (self.storage_index + 1) % data.storage.len();
                }

                None
            }
        }
    }

    fn click_general(&mut self, page: Page, x: i32, y: i32) -> Option<Action> {
        let location = self.paths[0].parent();

        if page.group(0, 2).button(0).contains(x, y)
            && self.paths.iter().all(|path| path.parent() == location)
        {
            return location.map(|path| Action::Containing(path.to_owned()));
        }

        if page.group(0, 2).button(1).contains(x, y)
            && self
                .data
                .as_ref()
                .is_some_and(|data| data.choices.is_some())
        {
            self.open_picker();
        }

        if self.work.scanning && page.group(128, 3).button(2).contains(x, y) {
            self.stop.store(true, Ordering::Relaxed);
        }

        None
    }

    fn click_permissions(&mut self, page: Page, x: i32, y: i32) {
        let Some(data) = &self.data else { return };

        for (group, kind) in [(false, Kind::Owner), (true, Kind::Group)] {
            if page.owner(group).contains(x, y) && kind.len(data) > 1 {
                self.account_picker = Some(AccountPicker::new(kind, data));
                return;
            }
        }

        if data.entries.iter().all(|entry| entry.link.is_some()) {
            return;
        }

        if page.row(336, 54).contains(x, y) {
            if data.entries.iter().any(|entry| entry.directory) {
                self.recursive = !self.recursive;
            } else if data.entries.iter().all(|entry| entry.regular) {
                self.toggle(0o100);
            }

            return;
        }

        for class in 0..3 {
            for right in 0..3 {
                if page.permission(class, right).contains(x, y) {
                    self.toggle(permission_bit(class, right));
                    return;
                }
            }
        }
    }

    fn click_details(&self, page: Page, x: i32, y: i32) -> Option<Action> {
        let group = self.checksum_group(page)?;
        (0..ALGORITHMS.len()).find_map(|index| {
            group.button(index).contains(x, y).then(|| {
                if self.checksums[index].is_some() {
                    Action::Copy(index)
                } else {
                    Action::Calculate(index)
                }
            })
        })
    }
}
