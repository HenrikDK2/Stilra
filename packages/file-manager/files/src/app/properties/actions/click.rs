use std::sync::atomic::Ordering;

use super::super::{
    pages::{Page, permissions::permission_bit},
    picker::{AccountPicker, Kind},
};

use super::{Action, State, Target};
use stilra_app::ui::{interact::PointerHit, widgets::DialogFrame};

impl State {
    pub(super) fn click(&mut self, frame: DialogFrame, x: i32, y: i32) -> Option<Action> {
        let hit = self.hit(frame, x, y);
        self.copy.focus = None;

        if let PointerHit::Action(Target::Close) = hit {
            return Some(Action::Close);
        }

        if let PointerHit::Action(Target::Tab(tab)) = hit {
            self.copy = Default::default();
            self.tab = tab;
            self.picker = None;
            self.account_picker = None;
            return self.commit_name();
        }

        if self.work.editing {
            return None;
        }

        let page = Page(frame.content());

        if matches!(hit, PointerHit::Text) && self.can_edit_name() {
            self.focus_name();
            return None;
        }

        if let Some(action) = self.commit_name() {
            return Some(action);
        }

        match hit.action() {
            Some(Target::Back) => self.picker = None,
            Some(Target::Application(index)) => {
                let picker = self.picker.take()?;
                return picker.choose(self.data.as_ref()?, index).map(Action::Edit);
            }
            Some(Target::Account(account)) => {
                let picker = self.account_picker.take()?;
                return Some(Action::Edit(picker.edit(self, account)));
            }
            Some(Target::Containing) => {
                return self.paths[0]
                    .parent()
                    .map(|path| Action::Containing(path.to_owned()));
            }
            Some(Target::DefaultApp) => self.open_picker(),
            Some(Target::StopScan) => self.stop.store(true, Ordering::Relaxed),
            Some(Target::Apply) => return self.apply(),
            Some(Target::Owner(group)) => {
                let kind = if group { Kind::Group } else { Kind::Owner };
                self.account_picker = Some(AccountPicker::new(kind, self.data.as_ref()?));
            }
            Some(Target::Scope) => {
                let data = self.data.as_ref()?;

                if data.entries.iter().any(|entry| entry.directory) {
                    self.recursive = !self.recursive;
                } else {
                    self.toggle(0o100);
                }
            }
            Some(Target::Permission(class, right)) => self.toggle(permission_bit(class, right)),
            Some(Target::Copy(index)) => return Some(Action::Copy(index)),
            Some(Target::Calculate(index)) => return Some(Action::Calculate(index)),
            Some(Target::Storage) => {
                self.copy = Default::default();
                self.storage_index = (self.storage_index + 1) % self.data.as_ref()?.storage.len();
            }
            None if let Some(picker) = &self.account_picker
                && !picker.contains(page, x, y) =>
            {
                self.account_picker = None;
            }

            None if frame.title_bar().contains(x, y) => return Some(Action::Move),
            Some(Target::Tab(_) | Target::Close) | None => {}
        }

        None
    }
}
